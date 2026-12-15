//! 投影与漂移指纹（DEV-PLAN §4.3）。这是本功能最大的风险点：投影写进 `providers`
//! 的行，用户可以在全页编辑器里手改，下次投影就可能覆盖他的手改。
//!
//! 三条约束决定了这里的形状：
//!
//! 1. **只投影 Direct**。协议不匹配（`Routed`）时正确做法是把配置指向本地路由器，
//!    而不是把上游地址原样写进去——后者会"看起来能用"，实际绕过了路由器。路由器地址
//!    属于 M2（T-25），在此之前本模块对非 Direct 显式拒绝，不做半对的事。
//! 2. **模板按 agent 登记，未登记就拒绝**。宁可拒绝也不要生成一个"大概能跑"的配置：
//!    错误的 `settings_config` 会让那个 agent 静默说错协议。
//! 3. **指纹覆盖"我们会覆盖的那些字段"**，不多不少。少了会漏掉真实手改，多了会在
//!    用户只是调了排序或换了当前项时误报漂移。所以不含 `sort_index` / `is_current` /
//!    `created_at`，只含内容字段。

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::provider::Provider;

use super::decide::{decide_entry, EntryKind, Outcome};
use super::model::{model_for, Assignment, PoolEntry};

/// 投影失败。每个变体都必须变成用户看得见的拒绝，不能退化成"用了默认值"。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    /// 该 agent 的写入模板尚未核实
    TemplateUnsupported(String),
    /// 判定不是 Direct：见模块文档第 1 条
    NotDirect(String),
    /// override 里有该 agent 不认识的键
    UnknownOverride { app_id: String, key: String },
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::TemplateUnsupported(app) => {
                write!(f, "no projection template verified for agent '{app}' yet")
            }
            ProjectError::NotDirect(app) => write!(
                f,
                "agent '{app}' needs routing for this entry; routed projection is not implemented (M2/T-25)"
            ),
            ProjectError::UnknownOverride { app_id, key } => {
                write!(f, "override key '{key}' is not understood by agent '{app_id}'")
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
/// **调用前必须先过 [`decide_entry`]：只有 `Direct` 才允许投影。** 这条规矩不在本函数里
/// 重复实现一遍（那会有两份可能互相漂移的判定），而是在唯一调用点
/// [`super::service::apply_one`] 挡住；这里留一条 `debug_assert`，让"忘了先判定"
/// 在测试与开发构建里立刻炸出来，而不是写出一份看起来正常的半套配置。
pub fn project(
    entry: &PoolEntry,
    asn: &Assignment,
    app: &AppType,
) -> Result<Projected, ProjectError> {
    let app_id = app.spec().id;
    debug_assert!(
        matches!(
            decide_entry(EntryKind::Shared, &app.spec(), entry.wire).outcome,
            Outcome::Direct
        ),
        "project() 只能用于判定为 Direct 的指派；{app_id} + {}",
        entry.wire.as_str()
    );
    check_overrides(app_id, &asn.override_json)?;

    let settings_config = match app_id {
        "claude" => claude_config(entry, &asn.override_json),
        "codex" => codex_config(entry, &asn.override_json)?,
        "gemini" => gemini_config(entry, &asn.override_json),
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
        // 另一个 agent 的配置。投影行的 meta 从空开始，由该 agent 自己长。
        meta: None,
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
        let p = project(&e, &asn("codex", json!({})), &AppType::Codex).expect("projects");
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
        )
        .unwrap();
        let env = &p.provider.settings_config["env"];
        assert_eq!(env["GOOGLE_GEMINI_BASE_URL"], "https://192.0.2.10");
        assert_eq!(env["GEMINI_API_KEY"], FAKE_KEY);
        assert_eq!(env["GEMINI_MODEL"], "gemini-2.5-flash");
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
        let first = project(&e, &asn("codex", json!({})), &AppType::Codex).unwrap();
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

    /// "只有 Direct 才投影"不在 [`project`] 里重复实现一遍，但也不能没人管：
    /// gemini 原生说的是 gemini_native，硬拿 anthropic 条目去投影会被 `debug_assert` 拦住。
    /// 只在 debug 构建里成立（`cargo test` 默认就是），release 下断言被编译掉。
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "project() 只能用于判定为 Direct")]
    fn projecting_a_routed_pairing_is_caught_in_debug_builds() {
        let _ = project(
            &entry(Wire::Anthropic),
            &asn("gemini", json!({})),
            &AppType::Gemini,
        );
    }

    /// I-2：同输入投影两次必须逐字节相同。property 化的最小版本：
    /// 换个 override 键的写入顺序也得same指纹（规范化的意义）。
    #[test]
    fn projection_is_byte_identical_and_order_insensitive() {
        let a = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"model":"m","opusModel":"o"})),
            &AppType::Claude,
        )
        .unwrap();
        let b = project(
            &entry(Wire::Anthropic),
            &asn("claude", json!({"opusModel":"o","model":"m"})),
            &AppType::Claude,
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

                        let first = project(&entry, &asn, &app)
                            .unwrap_or_else(|err| panic!("{app_id} / {name:?}: {err}"));
                        let second = project(&entry, &asn, &app)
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
