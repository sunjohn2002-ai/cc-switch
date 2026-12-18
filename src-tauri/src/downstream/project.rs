//! 投影与漂移指纹（DEV-PLAN §4.3）。这是本功能最大的风险点：投影写进 `providers`
//! 的行，用户可以在全页编辑器里手改，下次投影就可能覆盖他的手改。
//!
//! 三条约束决定了这里的形状：
//!
//! 1. **只投影 Direct 与 Routed**。判定为 Blocked 的组合在**写之前**就被拒
//!    （见 [`super::service`]）。`Routed`（协议不匹配、要经本地路由器改写）写出的
//!    那行描述的是**真上游**，并带一个协议标记（`meta.apiFormat`）；路由器地址属于
//!    设备本地状态，由上游那条路掌管，**不写进这一行**——所以这一行在中栏里是一张
//!    普通的卡，而不是"指向 127.0.0.1 的空壳"。
//! 2. **模板按 agent 登记，未登记就拒绝**。宁可拒绝也不要生成一个"大概能跑"的配置：
//!    错误的 `settings_config` 会让那个 agent 静默说错协议。
//! 3. **指纹覆盖"我们会覆盖的那些字段"**，不多不少。少了会漏掉真实手改，多了会在
//!    用户只是调了排序或换了当前项时误报漂移。所以不含 `sort_index` / `is_current` /
//!    `created_at`，只含内容字段。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::provider::{Provider, ProviderMeta};

use super::decide::{decide_entry, EntryKind, Outcome};
use super::model::{model_for, Assignment, PoolEntry, Wire};

/// 投影失败。每个变体都必须变成用户看得见的拒绝，不能退化成"用了默认值"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    /// 该 agent 的写入模板尚未核实
    TemplateUnsupported(String),
    /// 判定为不可指派（Blocked）：调用方在写之前就该拒掉
    Blocked(String),
    /// override 里有该 agent 不认识的键
    UnknownOverride { app_id: String, key: String },
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::TemplateUnsupported(app) => {
                write!(f, "no projection template verified for agent '{app}' yet")
            }
            ProjectError::Blocked(app) => write!(
                f,
                "agent '{app}' cannot take this entry at all; nothing was projected"
            ),
            ProjectError::UnknownOverride { app_id, key } => {
                write!(
                    f,
                    "override key '{key}' is not understood by agent '{app_id}'"
                )
            }
        }
    }
}

/// 投影失败向上冒泡成命令层错误。用 `InvalidInput` 而不是给 `AppError` 加变体：
/// 受控触点预算已用尽（DEV-PLAN §4.1），而为一条用户可读的拒绝去改上游
/// `error.rs` 不值当。
impl From<ProjectError> for crate::error::AppError {
    fn from(err: ProjectError) -> Self {
        crate::error::AppError::InvalidInput(err.to_string())
    }
}

/// 投影结果：待写入的 `providers` 行 + 该行内容的指纹。
#[derive(Debug, Clone)]
pub struct Projected {
    pub provider: Provider,
    pub fingerprint: String,
}

/// 漂移判定三态。第四种可能（从未投影且行不存在）由调用方用"直接写"处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drift {
    /// 指纹相符：没人手改，可以覆盖
    Safe,
    /// 指纹不符：有人手改，停止自动投影（§4.3）
    Drifted,
    /// 有既有行但没有我们的指纹：来源不明，同样不覆盖
    UnknownOrigin,
}

/// 该 agent 的 override 白名单。未列出的键会被拒绝，而不是静默忽略——
/// 用户写了 `haikuModel` 却拼错成 `haiku`，静默忽略等于把他的意图丢掉。
fn override_keys(app_id: &str) -> &'static [&'static str] {
    match app_id {
        "claude" => &["model", "haikuModel", "sonnetModel", "opusModel"],
        "codex" => &["model", "reasoningEffort"],
        "gemini" => &["model"],
        // 模板里没有模型这一格的：claude-desktop（直连只认地址与 Key）、agy（网关模型由 agy
        // 自己向上游取）、codebuddy（一个条目就是一把模型，条目 id 就是模型 id，但它的行里
        // 没有可写的模型名）。
        "claude-desktop" | "agy" | "codebuddy" => &[],
        "grokbuild" | "opencode" | "openclaw" | "hermes" | "pi" | "mcode" | "kimi" | "dsh"
        | "omp" | "copilot" | "workbuddy" | "zcode" | "qoder" => &["model"],
        _ => &[],
    }
}

fn take_str(override_json: &Value, key: &str) -> Option<String> {
    override_json
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn check_overrides(app_id: &str, override_json: &Value) -> Result<(), ProjectError> {
    if let Some(map) = override_json.as_object() {
        for key in map.keys() {
            if !override_keys(app_id).contains(&key.as_str()) {
                return Err(ProjectError::UnknownOverride {
                    app_id: app_id.to_string(),
                    key: key.clone(),
                });
            }
        }
    }
    Ok(())
}

/// 按 agent 模板生成 `providers` 行。
///
/// `outcome` 是**判定表的结果**，由调用方（[`super::service`]）先判一次再传进来：
/// 判定表只有一份，判定也只有一次（I-8）。本函数不重判，只按结果决定这一行长什么样。
///
/// - `Direct`：直连那一种。行里不带协议标记——原生协议不需要翻译。
/// - `Routed`：路由投影那一种。行里带 `meta.apiFormat`（见 [`routed_meta`]）。
/// - `Blocked`：不投影。调用方（[`super::service`]）在写之前就拒了，走到这里的
///   路径是错的。
pub fn project(
    entry: &PoolEntry,
    asn: &Assignment,
    app: &AppType,
    outcome: Outcome,
) -> Result<Projected, ProjectError> {
    let app_id = app.spec().id;
    debug_assert!(
        matches!(outcome, Outcome::Direct | Outcome::Routed),
        "project() 只能用于判定为 Direct 或 Routed 的指派；{app_id} + {}",
        entry.wire.as_str()
    );
    debug_assert_eq!(
        outcome,
        decide_entry(EntryKind::Shared, &app.spec(), entry.wire).outcome,
        "调用方给的判定结果与判定表不一致；判定只能有一份"
    );
    check_overrides(app_id, &asn.override_json)?;

    let settings_config = match app_id {
        "claude" => claude_config(entry, &asn.override_json),
        "claude-desktop" => claude_desktop_config(entry),
        "codex" => codex_config(entry, &asn.override_json)?,
        "gemini" => gemini_config(entry, &asn.override_json),
        "grokbuild" => grokbuild_config(entry, &asn.override_json)?,
        "opencode" => opencode_config(entry, &asn.override_json)?,
        "openclaw" => openclaw_config(entry, &asn.override_json)?,
        "hermes" => hermes_config(entry, &asn.override_json)?,
        "pi" => pi_config(entry, &asn.override_json)?,
        "mcode" => mcode_config(entry, &asn.override_json)?,
        "kimi" => kimi_config(entry, &asn.override_json)?,
        "dsh" => dsh_config(entry, &asn.override_json)?,
        "agy" => agy_config(entry)?,
        "omp" => omp_config(entry, &asn.override_json)?,
        "copilot" => copilot_config(entry, &asn.override_json)?,
        "workbuddy" => workbuddy_config(entry, &asn.override_json)?,
        "codebuddy" => codebuddy_config(entry)?,
        "zcode" => zcode_config(entry, &asn.override_json)?,
        "qoder" => qoder_config(entry, &asn.override_json)?,
        _ => return Err(ProjectError::TemplateUnsupported(app_id.to_string())),
    };

    // id 复用池条目 id（见 model.rs 模块注释）；category 透传，不照抄上游的
    // 硬编码 "aggregator"——那会把一个直连供应商在 UI 里标成聚合站。
    let provider = Provider {
        id: entry.id.clone(),
        name: entry.name.clone(),
        settings_config,
        website_url: entry.website_url.clone(),
        category: entry.category.clone(),
        created_at: entry.created_at,
        sort_index: asn
            .sort_index
            .map(|v| v as usize)
            .or(entry.sort_index.map(|v| v as usize)),
        notes: entry.notes.clone(),
        // meta 不透传：里面装着 agent 专属的东西（custom_endpoints、
        // claudeDesktopModelRoutes…），把池的 meta 复制给某个 agent 可能写进
        // 另一个 agent 的配置。投影行的 meta 从空开始，由该 agent 自己长——
        // **除了投影自己要带的两位**（`projected_meta`）。
        meta: projected_meta(entry, app, outcome),
        icon: entry.icon.clone(),
        icon_color: entry.icon_color.clone(),
        in_failover_queue: asn.in_failover_queue,
    };

    let fingerprint = fingerprint(&provider);
    Ok(Projected {
        provider,
        fingerprint,
    })
}

/// 投影行要带的 meta：**只有上游自己认的那两位**，别的什么都不带。
///
/// - 路由投影那一行的**协议标记**：`meta.apiFormat = entry.wire.as_str()`。
///   [`super::router`] 的登记表就是这么写的（"T-25b 写投影行时直接取 `entry.wire.as_str()`"），
///   因为上游本来就用这一个字段决定"这行的上游说的是哪种协议、路由要怎么改写"
///   （`codex_provider_uses_anthropic` 那一族），前端也用同一个字段决定这张卡要不要
///   经本地路由（`providerNeedsRouting`）。所以这一行写出去之后，**上游认得它**——
///   它和用户在原版表单里手填出来的同一对协议的那张卡是同一种东西。
///   直连那一种**不带**这个标记：原生协议不需要翻译，带上反而会让上游以为要转换。
/// - 累加式应用（Hermes）的 `liveConfigManaged = true`：上游按这一位把供应商分进
///   「已添加」分组（`ProviderList.tsx:233`）。我们投影出来就立刻同步进 live
///   （`service::apply_one` 对累加式应用把 `is_current` 当成立），所以这一位照实写。
fn projected_meta(entry: &PoolEntry, app: &AppType, outcome: Outcome) -> Option<ProviderMeta> {
    let routed = outcome == Outcome::Routed;
    let additive = app.spec().additive;
    if !routed && !additive {
        return None;
    }
    Some(ProviderMeta {
        api_format: routed.then(|| entry.wire.as_str().to_string()),
        live_config_managed: additive.then_some(true),
        ..Default::default()
    })
}

/// claude 的形状与默认值取自上游的 `to_claude_provider`
/// （[provider.rs:974-1018](../provider.rs)）。
fn claude_config(entry: &PoolEntry, o: &Value) -> Value {
    let model = model_for(entry, o, "claude", None);
    let tier = |key: &str| model_for(entry, o, "claude", Some(key));
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": entry.base_url,
            "ANTHROPIC_AUTH_TOKEN": entry.api_key,
            "ANTHROPIC_MODEL": model,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": tier("haikuModel"),
            "ANTHROPIC_DEFAULT_SONNET_MODEL": tier("sonnetModel"),
            "ANTHROPIC_DEFAULT_OPUS_MODEL": tier("opusModel"),
        }
    })
}

/// gemini 的形状与默认值取自上游的 `to_gemini_provider`
/// （[provider.rs:1085-1117](../provider.rs)）。
fn gemini_config(entry: &PoolEntry, o: &Value) -> Value {
    json!({
        "env": {
            "GOOGLE_GEMINI_BASE_URL": entry.base_url,
            "GEMINI_API_KEY": entry.api_key,
            "GEMINI_MODEL": model_for(entry, o, "gemini", None),
        }
    })
}

/// Hermes 的形状：`hermes_config.rs` 的 `custom_providers[]` 条目
/// （`{ base_url, api_key, api_mode, models }`，与设置页 `useHermesFormState.ts` 同一套字段）。
///
/// `api_mode` 取 Hermes 自己的协议枚举：`anthropic_messages` / `chat_completions` /
/// `codex_responses`。`gemini_native` 不在那个枚举里——判定表对 Hermes 已经把它判成
/// `Blocked`，走到这里是调用方的错，不编一个 mode 出来。
///
/// `models` 只在知道模型名时写（池条目的 `meta.model` 或 override 里的 `model`）：
/// Hermes 的表单默认配置本来就只有 `base_url` / `api_key` / `api_mode`，模型可以之后在
/// Hermes 里选。`model_for` 对 Hermes 没有上游默认值，空串就是不写。
fn hermes_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let api_mode = match entry.wire {
        Wire::Anthropic => "anthropic_messages",
        Wire::OpenAiChat => "chat_completions",
        Wire::OpenAiResponses => "codex_responses",
        Wire::GeminiNative => return Err(ProjectError::TemplateUnsupported("hermes".to_string())),
    };
    let model = model_for(entry, o, "hermes", None);
    // 直接落成 `hermes_config::get_providers` 读回的固定点（中栏 list / 启动时的
    // `import_hermes_providers_from_live` 会把 live 读回来的形状写回库里）：
    // - `name`：`set_provider` 写入时总是补成这条的 id；
    // - `model`：有模型时写入会补一条单数 `model:`（Hermes 运行时读它）；
    // - `_cc_source`：读回时给 `custom_providers` 列表条目打的来源标记（写回 YAML 时
    //   `sanitize_hermes_provider_keys` 会把它剥掉，所以不影响 live 文件）。
    // 缺了它们，上游读一次 live 就会让这一行的指纹对不上，收回被误判成手改（T-70 的假漂移）。
    let mut config = json!({
        "name": entry.id,
        "base_url": entry.base_url,
        "api_key": entry.api_key,
        "api_mode": api_mode,
        "_cc_source": crate::hermes_config::PROVIDER_SOURCE_CUSTOM_LIST,
    });
    if !model.is_empty() {
        config["model"] = json!(model);
        config["models"] = json!([{ "id": model }]);
    }
    Ok(config)
}

fn unsupported(app: &str) -> ProjectError {
    ProjectError::TemplateUnsupported(app.to_string())
}

/// Pi / OpenClaw / Omp 共用的 `api` 字符串（`piProviderPresets.ts` 的 `PiApiFormat`）。
fn pi_api(wire: Wire) -> Option<&'static str> {
    match wire {
        Wire::Anthropic => Some("anthropic-messages"),
        Wire::OpenAiChat => Some("openai-completions"),
        Wire::OpenAiResponses => Some("openai-responses"),
        Wire::GeminiNative => Some("google-generative-ai"),
    }
}

/// Mcode / DSH 支持的三种 `api`（不含 Gemini）。
fn tri_api(wire: Wire) -> Option<&'static str> {
    match wire {
        Wire::GeminiNative => None,
        other => pi_api(other),
    }
}

/// 模板里那个模型的兜底：override → 条目 `meta.model` → 上游默认（`model_for`），都没有时取
/// **该协议在上游的默认模型名**（claude / codex / gemini 三家构造器写进方言的那几个）。
///
/// 池条目没有 `model` 列——模型住在每个 agent 的 `override_json` 里（§4.13）。可有些方言
/// 要求至少一个模型（Mcode / DSH / Kimi / Copilot / WorkBuddy / OpenCode 的上游校验会拒掉
/// 空列表），所以拿协议对应的那份默认名占位，和 claude / codex / gemini 三个模板在没覆盖时
/// 写的是同一组字面量。用户要别的模型就在这条指派的覆盖里填，或者在 agent 自己的页面里改。
fn projected_model(entry: &PoolEntry, o: &Value, app_id: &str) -> String {
    let known = model_for(entry, o, app_id, None);
    if !known.is_empty() {
        return known;
    }
    let by_wire = match entry.wire {
        Wire::Anthropic => "claude",
        Wire::OpenAiChat | Wire::OpenAiResponses => "codex",
        Wire::GeminiNative => "gemini",
    };
    model_for(entry, o, by_wire, None)
}

/// Claude Desktop 直连行：`env.ANTHROPIC_BASE_URL` / `env.ANTHROPIC_AUTH_TOKEN`
/// （`claude_desktop_config.rs:413-456` 的 `direct_gateway_credentials`）。直连模式不要模型表。
fn claude_desktop_config(entry: &PoolEntry) -> Value {
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": entry.base_url,
            "ANTHROPIC_AUTH_TOKEN": entry.api_key,
        }
    })
}

/// Grok Build 的 `config` 是 Grok 自己的 TOML：`models.default` 指到
/// `[model."<profile>"]`（`src/utils/grokBuildConfig.ts`、`grok_config.rs:99`）。
/// 同样用 `toml::Value` 序列化而不是拼串——条目名来自用户，必须转义。
/// 默认模型是上游常量 `grok-4.7`（`model.rs` 的兜底），上下文窗口默认 500000
/// （`GROK_BUILD_DEFAULT_CONTEXT_WINDOW`）。
fn grokbuild_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    if entry.wire != Wire::OpenAiResponses {
        return Err(unsupported("grokbuild"));
    }
    let model = projected_model(entry, o, "grokbuild");
    let mut table = toml::map::Map::new();
    table.insert("model".into(), toml::Value::String(model.clone()));
    table.insert(
        "base_url".into(),
        toml::Value::String(entry.base_url.clone()),
    );
    table.insert("name".into(), toml::Value::String(entry.name.clone()));
    table.insert("api_key".into(), toml::Value::String(entry.api_key.clone()));
    table.insert(
        "api_backend".into(),
        toml::Value::String("responses".into()),
    );
    table.insert("context_window".into(), toml::Value::Integer(500_000));

    let mut models = toml::map::Map::new();
    models.insert("default".into(), toml::Value::String(model.clone()));
    let mut model_tables = toml::map::Map::new();
    model_tables.insert(model, toml::Value::Table(table));
    let mut root = toml::map::Map::new();
    root.insert("models".into(), toml::Value::Table(models));
    root.insert("model".into(), toml::Value::Table(model_tables));

    let config =
        toml::to_string(&toml::Value::Table(root)).map_err(|_| unsupported("grokbuild"))?;
    Ok(json!({
        "auth": { "OPENAI_API_KEY": entry.api_key },
        "config": config,
    }))
}

/// Antigravity 网关行：`env` 沿用 Gemini 的形状（`live/project/agy.rs:1-19`），协议在
/// `gateway.wireProtocol`（`genai` / `openai`）。模型表不写——agy 自己向网关取模型列表。
fn agy_config(entry: &PoolEntry) -> Result<Value, ProjectError> {
    let wire_protocol = match entry.wire {
        Wire::GeminiNative => "genai",
        Wire::OpenAiChat => "openai",
        _ => return Err(unsupported("agy")),
    };
    Ok(json!({
        "env": {
            "GEMINI_API_KEY": entry.api_key,
            "GOOGLE_GEMINI_BASE_URL": entry.base_url,
        },
        "gateway": { "wireProtocol": wire_protocol },
    }))
}

/// OpenCode 行：`{ npm, name, options:{baseURL, apiKey}, models }`（`types.ts` 的
/// `OpenCodeProviderConfig`）。`npm` 就是该协议的 AI SDK 包（`opencodeProviderPresets.ts:23-29`）。
fn opencode_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let npm = match entry.wire {
        Wire::Anthropic => "@ai-sdk/anthropic",
        Wire::OpenAiChat => "@ai-sdk/openai-compatible",
        Wire::OpenAiResponses => "@ai-sdk/openai",
        Wire::GeminiNative => "@ai-sdk/google",
    };
    let model = projected_model(entry, o, "opencode");
    let mut models = serde_json::Map::new();
    models.insert(model.clone(), json!({ "name": model }));
    Ok(json!({
        "npm": npm,
        "name": entry.name,
        "options": { "baseURL": entry.base_url, "apiKey": entry.api_key },
        "models": models,
    }))
}

/// OpenClaw 行：`{ baseUrl, apiKey, api, models }`（`openclaw_config.rs:89` 的
/// `OpenClawProviderConfig`）。
fn openclaw_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let api = pi_api(entry.wire).ok_or_else(|| unsupported("openclaw"))?;
    let model = projected_model(entry, o, "openclaw");
    Ok(json!({
        "baseUrl": entry.base_url,
        "apiKey": entry.api_key,
        "api": api,
        "models": [{ "id": model, "name": model }],
    }))
}

/// Pi 行：`{ name, baseUrl, api, apiKey, models }`（`piProviderPresets.ts:34-42`）。
fn pi_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let api = pi_api(entry.wire).ok_or_else(|| unsupported("pi"))?;
    let model = projected_model(entry, o, "pi");
    Ok(json!({
        "name": entry.name,
        "baseUrl": entry.base_url,
        "api": api,
        "apiKey": entry.api_key,
        "models": [{ "id": model, "name": model }],
    }))
}

/// Mcode 的行形状：`{ name, kind:"custom", enabled:true, api, options, models }`
/// （`mcodeProviderPresets.ts:19-30`）。DSH 虽然也是这条协议三兄弟，但它的读回形状
/// 另有一套，见 [`dsh_config`]。
fn tool_provider_config(entry: &PoolEntry, o: &Value, app_id: &str) -> Result<Value, ProjectError> {
    let api = tri_api(entry.wire).ok_or_else(|| unsupported(app_id))?;
    let model = projected_model(entry, o, app_id);
    let mut models = serde_json::Map::new();
    models.insert(model.clone(), json!({ "name": model }));
    Ok(json!({
        "name": entry.name,
        "kind": "custom",
        "enabled": true,
        "api": api,
        "options": { "baseURL": entry.base_url, "apiKey": entry.api_key },
        "models": models,
    }))
}

fn mcode_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    tool_provider_config(entry, o, "mcode")
}

fn dsh_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    // DSH 的 native 节点长在 `llm-pi-ai` 的 YAML 里、Key 另存 `.credentials.yaml`（引用名
    // `CC_SWITCH_DSH_<ID>`，见 `dsh_config::native_provider`）。`get_providers` 读回来的是
    // 编辑器形状：`displayName` / `baseURL` / `apiKeyEnv` + `name` / `options` / `models`，
    // 模型条目带 `id` 与 `limit`（`native_provider` 去掉 `limit`，读回时又补上）。
    // 投影直接落成读回后的那个固定点——否则中栏 list 一次就把库里的行回写成"另一份"，
    // 指纹对不上，收回会被误判成手改（T-70 的假漂移）。
    let api = tri_api(entry.wire).ok_or_else(|| unsupported("dsh"))?;
    let model = projected_model(entry, o, "dsh");
    let mut models = serde_json::Map::new();
    models.insert(
        model.clone(),
        json!({ "id": model, "name": model, "limit": {} }),
    );
    let reference = format!(
        "CC_SWITCH_DSH_{}",
        entry.id.replace('-', "_").to_ascii_uppercase()
    );
    Ok(json!({
        "name": entry.name,
        "displayName": entry.name,
        "api": api,
        "baseURL": entry.base_url,
        "apiKeyEnv": reference,
        "headers": {},
        "options": {
            "baseURL": entry.base_url,
            "apiKey": entry.api_key,
            "headers": {},
        },
        "models": models,
    }))
}

/// Kimi Code 行：`{ provider:{type, base_url, api_key}, models }`（`kimiProviderPresets.ts:44-66`
/// 的 `kimiConfigSchema`）。`models` 的键是 `<provider id>/<model>`；`max_context_size`
/// 需要一个正整数，这里写 128000 占位（模型元数据本来属于 agent 侧）。
fn kimi_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let provider_type = match entry.wire {
        Wire::Anthropic => "anthropic",
        Wire::OpenAiChat => "openai",
        Wire::OpenAiResponses => "openai_responses",
        Wire::GeminiNative => "google-genai",
    };
    let model = projected_model(entry, o, "kimi");
    let mut models = serde_json::Map::new();
    models.insert(
        format!("{}/{}", entry.id, model),
        // `provider` 要写上：Kimi 的 `get_providers` 读回时会给每条模型补上归属，
        // 缺了它，中栏列表读一次就会让这一行的指纹对不上（被误判成手改）。
        json!({
            "model": model,
            "max_context_size": 128_000,
            "provider": entry.id,
        }),
    );
    Ok(json!({
        "provider": {
            "type": provider_type,
            "base_url": entry.base_url,
            "api_key": entry.api_key,
        },
        "models": models,
    }))
}

/// Oh My Pi 行：与 Pi 同形（`ompProviderPresets.ts:15-22`、`omp_config.rs:304`）。
fn omp_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let api = pi_api(entry.wire).ok_or_else(|| unsupported("omp"))?;
    let model = projected_model(entry, o, "omp");
    Ok(json!({
        "name": entry.name,
        "baseUrl": entry.base_url,
        "api": api,
        "apiKey": entry.api_key,
        "models": [{ "id": model, "name": model }],
    }))
}

/// GitHub Copilot CLI 自带模型卡：`{ provider:{type, wireApi?, baseUrl, apiKey}, models }`
/// （`copilotProviderPresets.ts:57-68` 的 `copilotProtocol`：anthropic 只有 `type`，
/// openai 还要 `wireApi`）。
fn copilot_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let (provider_type, wire_api) = match entry.wire {
        Wire::Anthropic => ("anthropic", None),
        Wire::OpenAiChat => ("openai", Some("completions")),
        Wire::OpenAiResponses => ("openai", Some("responses")),
        Wire::GeminiNative => return Err(unsupported("copilot")),
    };
    let model = projected_model(entry, o, "copilot");
    let mut provider = json!({
        "type": provider_type,
        "baseUrl": entry.base_url,
        "apiKey": entry.api_key,
    });
    if let Some(wire_api) = wire_api {
        provider["wireApi"] = json!(wire_api);
    }
    Ok(json!({
        "provider": provider,
        "models": [{ "id": model }],
    }))
}

/// WorkBuddy / CodeBuddy 只走 OpenAI Chat Completions，写的是完整的 `/chat/completions` 地址
/// （`workbuddyProviderPresets.ts:177-183` 的 `chatCompletionsUrl`）。
fn chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

/// WorkBuddy 行：`{ vendor, url, apiKey, models }`（`workbuddyProviderPresets.ts:156-163`）。
fn workbuddy_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    if entry.wire != Wire::OpenAiChat {
        return Err(unsupported("workbuddy"));
    }
    let model = projected_model(entry, o, "workbuddy");
    Ok(json!({
        "vendor": entry.name,
        "url": chat_completions_url(&entry.base_url),
        "apiKey": entry.api_key,
        "models": [{ "id": model, "name": model }],
    }))
}

/// CodeBuddy 行：`models.json` 的一个条目（`codebuddyProviderPresets.ts:9-21` 的
/// `CodebuddyModelConfig`）。
fn codebuddy_config(entry: &PoolEntry) -> Result<Value, ProjectError> {
    if entry.wire != Wire::OpenAiChat {
        return Err(unsupported("codebuddy"));
    }
    Ok(json!({
        // `id` 必须写上：CodeBuddy 的 `models.json` 把 provider key 存在条目的 `id` 字段里
        // （`write_entry` 写入时补上），`get_providers` 读回的条目带它——中栏 list 一次
        // 就会把这一行回写成带 `id` 的形状，缺了它指纹就对不上（T-70 的假漂移）。
        "id": entry.id,
        "name": entry.name,
        "vendor": entry.name,
        "url": chat_completions_url(&entry.base_url),
        "apiKey": entry.api_key,
    }))
}

/// ZCode 行：`{ name, kind, enabled, options:{baseURL, apiKey}, models }`
/// （`zcodeProviderPresets.ts:31-48`；`kind` 的三种取值对应三种协议，
/// `zcode_config.rs:554-562`）。
///
/// 直接落成 `zcode_config::get_providers` 读回的固定点：ZCode 把这一行拆成
/// `providerConfigRules` 里的一条规则 + `modelConfigRules` 里的上限，读回来时不带
/// `source`、模型条目只有 `limit`（未设上限即 `{}`）——`name` 之类的模型附加字段
/// 存不进规则里。照读回的形状投影，中栏 list 一次才不会再改写这一行的指纹。
fn zcode_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let kind = match entry.wire {
        Wire::Anthropic => "anthropic",
        Wire::OpenAiChat => "openai-compatible",
        Wire::OpenAiResponses => "openai",
        Wire::GeminiNative => return Err(unsupported("zcode")),
    };
    let model = projected_model(entry, o, "zcode");
    let mut models = serde_json::Map::new();
    models.insert(model, json!({ "limit": {} }));
    Ok(json!({
        "name": entry.name,
        "kind": kind,
        "enabled": true,
        "options": { "baseURL": entry.base_url, "apiKey": entry.api_key },
        "models": models,
    }))
}

/// Qoder 行：`{ displayName, type, protocol, authType, baseUrl, apiKey, model, models }`
/// （`qoderProviderPresets.ts:82-104`；`protocol` 三种取值见 `qoder_models.rs:249`）。
fn qoder_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    let (protocol, auth_type) = match entry.wire {
        Wire::Anthropic => ("anthropic", "api-key"),
        Wire::OpenAiChat => ("openai", "bearer"),
        Wire::OpenAiResponses => ("openai-responses", "bearer"),
        Wire::GeminiNative => return Err(unsupported("qoder")),
    };
    let model = projected_model(entry, o, "qoder");
    Ok(json!({
        "displayName": entry.name,
        "type": "openai-compatible",
        "protocol": protocol,
        "authType": auth_type,
        "baseUrl": entry.base_url,
        "apiKey": entry.api_key,
        "model": model,
        "models": [{ "model": model, "displayName": model }],
    }))
}

/// codex 的形状取自上游的 `to_codex_provider`（[provider.rs:1021-1082](../provider.rs)），
/// 但 **TOML 用 `toml::Value` 序列化而不是 `format!` 拼串**：上游那条路径把
/// `name` / `base_url` 原样插进模板，名字里带 `"` 或换行就会写坏 `config.toml`。
/// 池的条目名来自用户，必须转义。
fn codex_config(entry: &PoolEntry, o: &Value) -> Result<Value, ProjectError> {
    // 模型名走 model_for（默认值来自上游构造器，见 model.rs）；推理档位仍是本地默认：
    // 上游把 `model_reasoning_effort` 的默认留给 codex 自己，没有可读的出处，
    // 抄一个字符串装成"上游的值"反而更危险。
    let model = model_for(entry, o, "codex", None);
    let effort = take_str(o, "reasoningEffort").unwrap_or_else(|| "high".to_string());
    let base_url = normalize_codex_base_url(&entry.base_url);

    let mut provider_table = toml::map::Map::new();
    provider_table.insert("name".into(), toml::Value::String(entry.name.clone()));
    provider_table.insert("base_url".into(), toml::Value::String(base_url));
    provider_table.insert("wire_api".into(), toml::Value::String("responses".into()));
    provider_table.insert("requires_openai_auth".into(), toml::Value::Boolean(true));

    let mut root = toml::map::Map::new();
    root.insert(
        "model_provider".into(),
        toml::Value::String("custom".into()),
    );
    root.insert("model".into(), toml::Value::String(model));
    root.insert("model_reasoning_effort".into(), toml::Value::String(effort));
    let mut providers = toml::map::Map::new();
    providers.insert("custom".into(), toml::Value::Table(provider_table));
    root.insert("model_providers".into(), toml::Value::Table(providers));

    let config = toml::to_string(&toml::Value::Table(root))
        .map_err(|_| ProjectError::TemplateUnsupported("codex".to_string()))?;

    Ok(json!({
        "auth": { "OPENAI_API_KEY": entry.api_key },
        "config": config,
    }))
}

/// base_url 归一化，规则与上游一致（[provider.rs:1034-1046](../provider.rs)）：
/// 已带 `/v1` 的原样；纯 origin 补 `/v1`；带自定义前缀的原样（不强行补版本）。
///
/// 这是**刻意复制**而不是引用上游函数：抽公共函数要改 `provider.rs`，
/// 而受控触点预算已用尽（DEV-PLAN §4.1）。同步上游时若这段规则变了，
/// 本函数的测试会先红——复制换来的是"改动必须显式经过这里"。
pub fn normalize_codex_base_url(raw: &str) -> String {
    let trimmed = raw.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        return trimmed.to_string();
    }
    let origin_only = match trimmed.split_once("://") {
        Some((_scheme, rest)) => !rest.contains('/'),
        None => !trimmed.contains('/'),
    };
    if origin_only {
        format!("{trimmed}/v1")
    } else {
        trimmed.to_string()
    }
}

/// 指纹 = sha256(规范化 JSON)。规范化是**必需**的而不是洁癖：本仓库的
/// `serde_json` 开着 `preserve_order`（[Cargo.toml:34](../Cargo.toml)），
/// 同样的内容换个插入顺序就序列化成不同字节，指纹会假性漂移。
pub fn fingerprint(provider: &Provider) -> String {
    let covered = json!({
        "id": provider.id,
        "name": provider.name,
        "settingsConfig": provider.settings_config,
        "websiteUrl": provider.website_url,
        "category": provider.category,
        "notes": provider.notes,
        "icon": provider.icon,
        "iconColor": provider.icon_color,
        "inFailoverQueue": provider.in_failover_queue,
        // 不含 sort_index / is_current / created_at：见模块文档第 3 条
    });
    let mut hasher = Sha256::new();
    hasher.update(canonical_json(&covered));
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 递归按 key 排序的 JSON 序列化。数组保持原序（数组的顺序本身是内容）。
pub fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| format!("{}:{}", quote(k), canonical_json(&map[*k])))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(items) => {
            format!(
                "[{}]",
                items
                    .iter()
                    .map(canonical_json)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::String(s) => quote(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
    }
}

fn quote(s: &str) -> String {
    // 走 serde_json 的转义，避免自己实现一遍字符串转义（最容易错的地方）
    serde_json::Value::String(s.to_string()).to_string()
}

/// 既有的 `providers` 行与将要写入的行比对，产出漂移三态。
///
/// `existing_meta_hash` 是 `provider_assignment.projected_hash`；`existing` 是那行本身。
pub fn check_drift(stored_hash: Option<&str>, current: &Provider) -> Drift {
    match stored_hash {
        None => Drift::UnknownOrigin,
        Some(stored) => {
            if stored == fingerprint(current) {
                Drift::Safe
            } else {
                Drift::Drifted
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downstream::model::Wire;
    use serde_json::json;

    const FAKE_KEY: &str = "sk-****fake-not-a-real-key";

    fn entry(wire: Wire) -> PoolEntry {
        PoolEntry {
            id: "pool-demo".to_string(),
            name: "Demo Vendor".to_string(),
            base_url: "https://192.0.2.10".to_string(),
            api_key: FAKE_KEY.to_string(),
            wire,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: Some("https://example.com".to_string()),
            meta: json!({}),
            sort_index: None,
            created_at: Some(1700000000),
        }
    }

    fn asn(app_id: &str, override_json: Value) -> Assignment {
        Assignment {
            pool_id: "pool-demo".to_string(),
            app_id: app_id.to_string(),
            enabled: true,
            is_current: false,
            sort_index: None,
            in_failover_queue: false,
            override_json,
            projected_hash: None,
        }
    }

    /// claude 行的键集必须与上游一致——多一个少一个都会让 Claude Code 读不到。
    #[test]
    fn claude_template_matches_upstream_shape() {
        let p = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .expect("claude projects");
        let env = &p.provider.settings_config["env"];
        let mut keys: Vec<&str> = env
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_BASE_URL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_MODEL"
            ]
        );
        assert_eq!(env["ANTHROPIC_BASE_URL"], "https://192.0.2.10");
        assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], FAKE_KEY);
        assert_eq!(env["ANTHROPIC_MODEL"], "claude-sonnet-4-20250514");
        // 三个档位默认跟随主模型（上游同规则）
        assert_eq!(env["ANTHROPIC_DEFAULT_OPUS_MODEL"], env["ANTHROPIC_MODEL"]);
        assert_eq!(p.provider.id, "pool-demo", "投影行复用池条目 id");
        assert!(p.provider.meta.is_none(), "meta 不得透传");
    }

    #[test]
    fn claude_tier_overrides_apply() {
        let p = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"model":"m-main","opusModel":"m-opus"})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .unwrap();
        let env = &p.provider.settings_config["env"];
        assert_eq!(env["ANTHROPIC_MODEL"], "m-main");
        assert_eq!(env["ANTHROPIC_DEFAULT_OPUS_MODEL"], "m-opus");
        assert_eq!(env["ANTHROPIC_DEFAULT_SONNET_MODEL"], "m-main");
    }

    /// 上游的 codex TOML 用 format! 拼串，名字里的引号会写坏文件。这里必须转义。
    #[test]
    fn codex_toml_escapes_hostile_names() {
        let mut e = entry(Wire::OpenAiResponses);
        e.name = "bad\"name\n= injection".to_string();
        let p = project(
            &e,
            &asn("codex", json!({})),
            &AppType::Codex,
            Outcome::Direct,
        )
        .expect("projects");
        let config = p.provider.settings_config["config"].as_str().unwrap();

        let parsed: toml::Value = toml::from_str(config)
            .unwrap_or_else(|err| panic!("generated TOML must parse back: {err}\n{config}"));
        assert_eq!(
            parsed["model_providers"]["custom"]["name"]
                .as_str()
                .unwrap(),
            "bad\"name\n= injection"
        );
        assert_eq!(
            parsed["model_providers"]["custom"]["base_url"]
                .as_str()
                .unwrap(),
            "https://192.0.2.10/v1"
        );
        assert_eq!(
            p.provider.settings_config["auth"]["OPENAI_API_KEY"],
            FAKE_KEY
        );
    }

    #[test]
    fn gemini_template_shape() {
        let p = project(
            &entry(Wire::GeminiNative),
            &asn("gemini", json!({"model":"gemini-2.5-flash"})),
            &AppType::Gemini,
            Outcome::Direct,
        )
        .unwrap();
        let env = &p.provider.settings_config["env"];
        assert_eq!(env["GOOGLE_GEMINI_BASE_URL"], "https://192.0.2.10");
        assert_eq!(env["GEMINI_API_KEY"], FAKE_KEY);
        assert_eq!(env["GEMINI_MODEL"], "gemini-2.5-flash");
    }

    /// Hermes 的投影形状：一个 `custom_providers[]` 条目，`api_mode` 由 wire 决定；
    /// 不知道模型时不写 `models`（Hermes 表单的默认配置本来就没有那一格）。
    #[test]
    fn hermes_template_shape_follows_api_mode() {
        for (wire, api_mode) in [
            (Wire::Anthropic, "anthropic_messages"),
            (Wire::OpenAiChat, "chat_completions"),
            (Wire::OpenAiResponses, "codex_responses"),
        ] {
            let p = project(
                &entry(wire),
                &asn("hermes", json!({"model": "hermes-model"})),
                &AppType::Hermes,
                Outcome::Direct,
            )
            .unwrap();
            let cfg = &p.provider.settings_config;
            // 形状是 `hermes_config::get_providers` 读回的固定点（D-22）：`name` 与
            // `_cc_source` 是上游写入/读回时补的字段，`model` 是有模型时的单数别名。
            assert_eq!(cfg["name"], p.provider.id);
            assert_eq!(cfg["base_url"], "https://192.0.2.10");
            assert_eq!(cfg["api_key"], FAKE_KEY);
            assert_eq!(cfg["api_mode"], api_mode, "wire={wire:?}");
            assert_eq!(cfg["model"], "hermes-model");
            assert_eq!(cfg["models"], json!([{ "id": "hermes-model" }]));
            assert_eq!(cfg["_cc_source"], "custom_providers");
            assert_eq!(cfg.as_object().unwrap().len(), 7);
            // 累加式应用要带 liveConfigManaged，否则上游把它分进「可添加」而不是「已添加」
            assert_eq!(
                p.provider.meta.as_ref().and_then(|m| m.live_config_managed),
                Some(true)
            );
            assert!(
                p.provider
                    .meta
                    .as_ref()
                    .is_none_or(|m| m.api_format.is_none()),
                "直连不带 apiFormat"
            );
        }

        let p = project(
            &entry(Wire::Anthropic),
            &asn("hermes", json!({})),
            &AppType::Hermes,
            Outcome::Direct,
        )
        .unwrap();
        assert!(p.provider.settings_config.get("models").is_none());
        assert!(p.provider.settings_config.get("model").is_none());
        assert_eq!(p.provider.settings_config.as_object().unwrap().len(), 5);
    }

    /// 投影出来的行要经得起上游自己的校验器——不是"看着像"，是每个 agent 的校验函数点头。
    /// 这是 D-20 扩面（19 家全部登记）的准入条件：模板的形状由上游定，我们只负责照做。
    fn assert_upstream_accepts(app: &AppType, p: &Projected) {
        let cfg = &p.provider.settings_config;
        match app {
            AppType::Claude => assert!(cfg["env"].is_object()),
            AppType::ClaudeDesktop => {
                crate::claude_desktop_config::validate_provider(&p.provider).unwrap()
            }
            AppType::Codex => {
                crate::codex_config::validate_config_toml(cfg["config"].as_str().unwrap()).unwrap()
            }
            AppType::Gemini => crate::gemini_config::validate_gemini_settings(cfg).unwrap(),
            AppType::GrokBuild => {
                crate::grok_config::validate_config_toml(cfg["config"].as_str().unwrap()).unwrap()
            }
            AppType::Agy => {
                crate::gemini_config::validate_gemini_settings(cfg).unwrap();
                crate::services::provider::agy_direct::validate_gateway_options(
                    cfg.get("gateway"),
                    true,
                )
                .unwrap();
            }
            AppType::OpenCode => {
                let (fragment, format) =
                    crate::opencode_config::provider_fragment(&p.provider.id, cfg, None).unwrap();
                if format == crate::provider::OpenCodeConfigFormat::V2 {
                    crate::opencode_config::validate_native_provider(&p.provider.id, fragment)
                        .unwrap();
                }
                assert!(cfg["npm"].as_str().is_some_and(|s| !s.is_empty()));
                assert!(cfg["models"].as_object().is_some_and(|m| !m.is_empty()));
            }
            AppType::OpenClaw => {
                serde_json::from_value::<crate::openclaw_config::OpenClawProviderConfig>(
                    cfg.clone(),
                )
                .unwrap();
            }
            AppType::Hermes => assert!(cfg.is_object()),
            AppType::Pi => crate::pi_config::validate_provider_node(&p.provider.id, cfg).unwrap(),
            AppType::Mcode => crate::mcode_config::validate_provider(&p.provider.id, cfg).unwrap(),
            AppType::Kimi => crate::kimi_config::validate_provider(&p.provider.id, cfg).unwrap(),
            AppType::Dsh => crate::dsh_config::validate_provider(&p.provider.id, cfg).unwrap(),
            AppType::Omp => crate::omp_config::validate_provider(&p.provider.id, cfg).unwrap(),
            AppType::Copilot => {
                crate::copilot_config::validate_provider(&p.provider.id, cfg).unwrap()
            }
            AppType::WorkBuddy => crate::workbuddy_config::validate_provider(cfg).unwrap(),
            AppType::Codebuddy => {
                crate::codebuddy_config::validate_provider(&p.provider.id, cfg).unwrap()
            }
            AppType::ZCode => {
                let _: crate::provider::ZCodeProviderConfig =
                    serde_json::from_value(cfg.clone()).unwrap();
                assert!(cfg["kind"].as_str().is_some());
            }
            AppType::Qoder => crate::qoder_models::validate_provider(&p.provider.id, cfg).unwrap(),
        }
    }

    /// 19 家 × 各自登记的协议：每一格都投影得出来、过得去上游校验、同输入两次逐字节相同，
    /// 名字里的引号 / 换行不会写坏任何一门方言（grokbuild 的 TOML 同样走 `toml::Value`）。
    #[test]
    fn every_registered_agent_projects_an_upstream_valid_row() {
        use crate::downstream::decide::native_wires;
        for app in AppType::ALL {
            let app_id = app.spec().id;
            let wires = native_wires(app_id).unwrap_or_else(|| panic!("{app_id} 未登记"));
            for wire in wires {
                let mut e = entry(*wire);
                e.name = "带\"引号\"和\n换行 = 注入".to_string();
                let assignment = asn(app_id, json!({}));
                let first = project(&e, &assignment, &app, Outcome::Direct)
                    .unwrap_or_else(|err| panic!("{app_id} + {wire:?}: {err}"));
                assert_upstream_accepts(&app, &first);
                let second = project(&e, &assignment, &app, Outcome::Direct).unwrap();
                assert_eq!(first.fingerprint, second.fingerprint, "{app_id} + {wire:?}");
                assert_eq!(
                    serde_json::to_string(&first.provider.settings_config).unwrap(),
                    serde_json::to_string(&second.provider.settings_config).unwrap()
                );
                // 投影行必须能原样读回成上游的 Provider（写库与列表走的是同一条 serde）。
                let round: crate::provider::Provider =
                    serde_json::from_str(&serde_json::to_string(&first.provider).unwrap()).unwrap();
                assert_eq!(round.id, "pool-demo");
                // 累加式应用带 liveConfigManaged（上游按它分「已添加」）；切换式不带。
                assert_eq!(
                    first
                        .provider
                        .meta
                        .as_ref()
                        .and_then(|m| m.live_config_managed),
                    app.spec().additive.then_some(true),
                    "{app_id} 的 liveConfigManaged 位"
                );
            }
        }
    }

    /// 覆盖（`model`）对所有能写模型的模板都生效；协议对应的默认名只在没覆盖时出现。
    #[test]
    fn model_override_reaches_every_model_carrying_template() {
        for (app, wire) in [
            (AppType::GrokBuild, Wire::OpenAiResponses),
            (AppType::OpenCode, Wire::Anthropic),
            (AppType::OpenClaw, Wire::Anthropic),
            (AppType::Pi, Wire::Anthropic),
            (AppType::Mcode, Wire::Anthropic),
            (AppType::Kimi, Wire::Anthropic),
            (AppType::Dsh, Wire::Anthropic),
            (AppType::Omp, Wire::Anthropic),
            (AppType::Copilot, Wire::Anthropic),
            (AppType::WorkBuddy, Wire::OpenAiChat),
            (AppType::ZCode, Wire::Anthropic),
            (AppType::Qoder, Wire::Anthropic),
        ] {
            let app_id = app.spec().id;
            let p = project(
                &entry(wire),
                &asn(app_id, json!({ "model": "my-model" })),
                &app,
                Outcome::Direct,
            )
            .unwrap_or_else(|err| panic!("{app_id}: {err}"));
            let text = p.provider.settings_config.to_string();
            assert!(
                text.contains("my-model"),
                "{app_id} 没带上覆盖的模型：{text}"
            );
        }
    }

    #[test]
    fn codex_base_url_rules() {
        assert_eq!(
            normalize_codex_base_url("https://192.0.2.10"),
            "https://192.0.2.10/v1"
        );
        assert_eq!(
            normalize_codex_base_url("https://192.0.2.10/"),
            "https://192.0.2.10/v1"
        );
        assert_eq!(
            normalize_codex_base_url("https://192.0.2.10/v1"),
            "https://192.0.2.10/v1"
        );
        // 自定义前缀不强行补版本
        assert_eq!(
            normalize_codex_base_url("https://192.0.2.10/claude-eu"),
            "https://192.0.2.10/claude-eu"
        );
    }

    /// 上游把 `[model_providers.<id>]` 整段生成出来（`base_url` 必须在表里面，不能掉到
    /// TOML 顶层）。用户在 Codex 卡片上自己加的 `[model_providers.x]` 段则靠**指纹变化**
    /// 保命：它让这一行判定成 `Drifted`，于是池根本不写这一行。
    /// 也就是说"手改不被抹掉"靠的是不写，不是"投影会合并手改"——
    /// 后者我们没有实现，也不打算实现（合并两套 TOML 是另一件事，见 PLAN §4.3 的两出口）。
    #[test]
    fn codex_custom_section_is_protected_by_drift_not_by_merging() {
        let mut e = entry(Wire::OpenAiResponses);
        e.name = "池条目".to_string(); // 非 ASCII，顺带覆盖 name 的 TOML 转义
        let first = project(
            &e,
            &asn("codex", json!({})),
            &AppType::Codex,
            Outcome::Direct,
        )
        .unwrap();
        let config = first.provider.settings_config["config"].as_str().unwrap();
        let parsed: toml::Value = toml::from_str(config).expect("生成的 TOML 必须能解析");
        let provider = parsed
            .get("model_providers")
            .and_then(|m| m.get("custom"))
            .expect("必须生成 [model_providers.custom]");
        assert_eq!(
            provider.get("base_url").and_then(|v| v.as_str()),
            Some("https://192.0.2.10/v1"),
            "base_url 必须落在 provider 表里，不能掉到 TOML 顶层"
        );
        assert_eq!(
            provider.get("wire_api").and_then(|v| v.as_str()),
            Some("responses"),
            "与上游写死的一致（provider.rs 的 codex 模板也是 model_providers.custom）"
        );
        assert!(
            config.contains("\"池条目\""),
            "name 要带引号写出来：{config}"
        );

        let custom = "\n[model_providers.mytier]\nname = \"My Tier\"\nwire_api = \"responses\"\n";
        let mut edited = first.provider.clone();
        edited.settings_config["config"] = json!(config.to_string() + custom);
        assert_eq!(
            check_drift(Some(&first.fingerprint), &edited),
            Drift::Drifted,
            "用户自己加的 model_provider 段必须让这一行受保护"
        );
    }

    /// 判定结果与判定表对不上时，开发构建里立刻炸出来。
    ///
    /// gemini 原生说的是 gemini_native，登记表说它**转不动** anthropic 上游
    /// （`ROUTER_CANNOT_CONVERT`），所以这一对是 Blocked：调用方根本不该走到投影。
    /// 传一个 `Direct` 进来就是调用方在撒谎——这条断言就是不让它溜过去。
    /// 只在 debug 构建里成立（`cargo test` 默认就是），release 下断言被编译掉。
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "调用方给的判定结果与判定表不一致")]
    fn an_outcome_that_contradicts_the_table_is_caught_in_debug_builds() {
        let _ = project(
            &entry(Wire::Anthropic),
            &asn("gemini", json!({})),
            &AppType::Gemini,
            Outcome::Direct,
        );
    }

    /// 路由投影（T-25b）：codex 收 anthropic 上游时，那一行要带上协议标记——
    /// **标记就是上游协议串本身**。上游靠它决定路由怎么改写协议
    /// （`codex_provider_uses_anthropic`），前端靠它决定这张卡要不要经本地路由
    /// （`providerNeedsRouting`）。没有这个标记，这张卡在中栏里会像一张直连卡，
    /// 点了才发现根本不通。
    #[test]
    fn a_routed_projection_carries_the_wire_marker() {
        let p = project(
            &entry(Wire::Anthropic),
            &asn("codex", json!({})),
            &AppType::Codex,
            Outcome::Routed,
        )
        .expect("路由投影该成功");
        assert_eq!(
            p.provider
                .meta
                .as_ref()
                .and_then(|m| m.api_format.as_deref()),
            Some("anthropic"),
            "路由投影那一行必须带 meta.apiFormat = 上游协议串"
        );
        // 配置形状仍是 codex 的（TOML + auth），地址是真上游而不是路由器
        let config = p.provider.settings_config["config"].as_str().unwrap();
        assert!(config.contains("https://192.0.2.10/v1"), "{config}");
        assert!(!config.contains("127.0.0.1"), "行里不该有路由器地址");
    }

    /// 直连那一种**不带**标记：原生协议不需要翻译，带上反而会让上游以为要转换。
    #[test]
    fn a_direct_projection_has_no_wire_marker() {
        let p = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .expect("claude projects");
        assert!(p.provider.meta.is_none(), "直连那一种不带 meta.apiFormat");
    }

    /// I-2：同输入投影两次必须逐字节相同。property 化的最小版本：
    /// 换个 override 键的写入顺序也得same指纹（规范化的意义）。
    #[test]
    fn projection_is_byte_identical_and_order_insensitive() {
        let a = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"model":"m","opusModel":"o"})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .unwrap();
        let b = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"opusModel":"o","model":"m"})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .unwrap();
        assert_eq!(
            a.fingerprint, b.fingerprint,
            "key order must not change the hash"
        );
        assert_eq!(
            serde_json::to_vec(&a.provider.settings_config).unwrap(),
            serde_json::to_vec(&b.provider.settings_config).unwrap()
        );
    }

    #[test]
    fn canonical_json_sorts_object_keys_but_keeps_array_order() {
        assert_eq!(
            canonical_json(&json!({"b":1,"a":{"z":1,"y":2}})),
            r#"{"a":{"y":2,"z":1},"b":1}"#
        );
        assert_eq!(
            canonical_json(&json!([3, {"b":1,"a":2}])),
            r#"[3,{"a":2,"b":1}]"#
        );
        assert_ne!(
            canonical_json(&json!(["a", "b"])),
            canonical_json(&json!(["b", "a"])),
            "array order is content and must not be sorted"
        );
    }

    #[test]
    fn fingerprint_tracks_content_not_ordering() {
        let base = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .unwrap();

        // 只是换了排序号/当前项：指纹不变
        let mut reordered = base.provider.clone();
        reordered.sort_index = Some(9);
        assert_eq!(fingerprint(&reordered), base.fingerprint);

        // 用户手改了 key：指纹必须变，否则漂移检测形同虚设
        let mut hand_edited = base.provider.clone();
        hand_edited.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-****other-fake");
        assert_ne!(fingerprint(&hand_edited), base.fingerprint);
    }

    #[test]
    fn drift_states() {
        let p = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .unwrap();
        assert_eq!(check_drift(Some(&p.fingerprint), &p.provider), Drift::Safe);

        let mut edited = p.provider.clone();
        edited.name = "renamed by hand".into();
        assert_eq!(check_drift(Some(&p.fingerprint), &edited), Drift::Drifted);

        // 没有指纹的既有行 = 来源不明，同样不覆盖
        assert_eq!(check_drift(None, &p.provider), Drift::UnknownOrigin);
    }

    #[test]
    fn unknown_override_keys_are_rejected_not_ignored() {
        let err = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"haiku":"typo"})),
            &AppType::Claude,
            Outcome::Direct,
        )
        .expect_err("typo must fail loudly");
        assert_eq!(
            err,
            ProjectError::UnknownOverride {
                app_id: "claude".to_string(),
                key: "haiku".to_string()
            }
        );
    }

    /// 指纹要稳定到可以写进数据库当漂移判据：同一进程内多次计算一致。
    #[test]
    fn fingerprint_is_stable_across_calls() {
        let p = project(
            &entry(Wire::GeminiNative),
            &asn("gemini", json!({})),
            &AppType::Gemini,
            Outcome::Direct,
        )
        .unwrap();
        assert_eq!(
            fingerprint(&p.provider),
            fingerprint(&p.provider),
            "and it should be a sha256 hex digest"
        );
        assert_eq!(p.fingerprint.len(), 64);
    }

    /// **I-2 的属性测试**：把输入空间扫一遍（三个直连配对 × 覆盖项形状 × 名字与地址里的
    /// 危险字符 × 三种地址形状），每条输入都断五件事：
    ///
    /// ① 同输入必同输出——`project()` 是纯函数，没有隐藏状态（I-2 的原文）；
    /// ② 返回的指纹就是 `fingerprint(自己的输出)`——否则下一次扇出会把我们刚写的行
    ///    判成"有人手改过"，`⌁` 永远变成 `⚠`；
    /// ③ 拿这份结果再判一次漂移是 `Safe`——幂等，重复保存不会自我否定；
    /// ④ 名字原样进投影行，引号 / 换行 / `][` 一个不丢；
    /// ⑤ 产出物能被读回：JSON 序列化再反序列化不炸，codex 那段 TOML 也能重新解析。
    ///    上游 codex 那条 `format!` 拼接正是栽在 ⑤（用户给的名字能把配置写坏），
    ///    我们改走 `toml::Value`，就用 ⑤ 把这条钉住。
    ///
    /// 没上 proptest/quickcheck：为一条属性测试加依赖要动 `Cargo.toml`（上游文件），
    /// 而 NFR-1 的 5 个受控触点已经用尽。这里用固定输入集穷举——覆盖面不如随机生成，
    /// 但不引入新的合并面；要扩空间就在下面三个数组里加一行。
    #[test]
    fn projecting_is_pure_idempotent_and_survives_hazardous_input() {
        let wires = [
            (AppType::Claude, Wire::Anthropic, "claude"),
            (AppType::Codex, Wire::OpenAiResponses, "codex"),
            (AppType::Gemini, Wire::GeminiNative, "gemini"),
        ];
        let names = [
            "Demo Vendor",
            "带\"引号\"和\n换行的名字",
            "]= 注入尝试 [model_providers.custom]",
        ];
        let urls = [
            "https://192.0.2.10",
            "https://198.51.100.7/v1/",
            "https://203.0.113.9:8443/base?a=1&b=2",
        ];
        let shared_overrides = [json!({}), json!({ "model": "m-one" })];

        for (app, wire, app_id) in wires {
            // 每个 agent 再带上它自己那一份独占覆盖项（别的 agent 给了会被 check_overrides 拒）
            let mut per_agent = shared_overrides.to_vec();
            match app_id {
                "claude" => per_agent.push(json!({"model": "m-one", "haikuModel": "m-small"})),
                "codex" => per_agent.push(json!({"model": "m-one", "reasoningEffort": "low"})),
                _ => {}
            }

            for name in names {
                for url in urls {
                    for overrides in &per_agent {
                        let mut entry = entry(wire);
                        entry.name = name.to_string();
                        entry.base_url = url.to_string();
                        let asn = asn(app_id, overrides.clone());

                        let first = project(&entry, &asn, &app, Outcome::Direct)
                            .unwrap_or_else(|err| panic!("{app_id} / {name:?}: {err}"));
                        let second = project(&entry, &asn, &app, Outcome::Direct)
                            .unwrap_or_else(|err| panic!("第二次投影失败（第一次却成功）：{err}"));

                        // ① 纯函数
                        assert_eq!(
                            first.fingerprint, second.fingerprint,
                            "{app_id} 同输入两次投影指纹不同 = 有隐藏状态"
                        );
                        assert_eq!(
                            serde_json::to_string(&first.provider.settings_config).unwrap(),
                            serde_json::to_string(&second.provider.settings_config).unwrap(),
                            "{app_id} 同输入两次投影内容不同"
                        );
                        // ② 指纹指的就是自己这份输出
                        assert_eq!(
                            first.fingerprint,
                            fingerprint(&first.provider),
                            "{app_id} 返回的指纹与产物不一致：漂移判据会失灵"
                        );
                        // ③ 幂等：自己的产物不会被判成手改过
                        assert_eq!(
                            check_drift(Some(&first.fingerprint), &first.provider),
                            Drift::Safe,
                            "{app_id} 把自己写的行判成漂移——下一次扇出永远不敢写"
                        );
                        // ④ 名字原样活着
                        assert_eq!(first.provider.name, name, "{app_id} 改了条目名字");

                        // ⑤ JSON 往返
                        let json_text = serde_json::to_string(&first.provider.settings_config)
                            .expect("settings_config 可序列化");
                        let round: Value =
                            serde_json::from_str(&json_text).expect("settings_config 可读回");
                        assert!(round.is_object(), "{app_id} 的 settings_config 不是对象");

                        match app_id {
                            "claude" => assert_eq!(
                                round["env"]["ANTHROPIC_BASE_URL"].as_str(),
                                Some(url),
                                "claude 的地址没落到 env 里"
                            ),
                            "gemini" => assert_eq!(
                                round["env"]["GOOGLE_GEMINI_BASE_URL"].as_str(),
                                Some(url),
                                "gemini 的地址没落到 env 里"
                            ),
                            "codex" => {
                                let toml_text = round["config"].as_str().expect("codex 段是字符串");
                                let parsed: toml::Value = toml::from_str(toml_text).unwrap_or_else(
                                    |err| panic!("{name:?} 这个名字把 codex 的 TOML 写坏了：{err}\n{toml_text}"),
                                );
                                let custom = &parsed["model_providers"]["custom"];
                                assert_eq!(
                                    custom["base_url"].as_str(),
                                    Some(normalize_codex_base_url(url).as_str()),
                                    "codex 的地址没落到 model_providers.custom 里"
                                );
                                assert_eq!(
                                    custom["name"].as_str(),
                                    Some(name),
                                    "codex 的 TOML 里名字被改写了"
                                );
                            }
                            _ => unreachable!("扫描表里只放直连配对"),
                        }
                    }
                }
            }
        }
    }
}
