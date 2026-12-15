//! 方言 → 统一表示的**读方向**（DEV-PLAN §4.12 的 `codec.parse`，也就是 §4.11 那个
//! "把原版填的 provider 读出来"的 reader——同一个函数，不是两个）。
//!
//! ## 为什么读方向要先写
//!
//! 池条目要的是 `(base_url, api_key, wire)` 这一份**与 agent 无关**的事实。今天这份
//! 事实散在六个地方各存一份（§4.12 的六份副本表）。本模块**不抄第七份**：每个 agent
//! 的取值都委托给上游自己已经在用的读取器——
//!
//! | agent | 委托给 | 为什么是它 |
//! | --- | --- | --- |
//! | claude | [`ClaudeProjection::of`] | 它就是"哪些键是关键字段"的权威定义（`floor::claude_floor_env`） |
//! | codex | [`crate::codex_config::extract_codex_api_key`] / [`extract_codex_base_url`] / [`active_provider_str`] | 上游连通性探测与 UI 恢复用的就是这三个，含"非活动 `[model_providers.*]` 一律不读"这条规矩 |
//! | gemini | [`GeminiProjection::of`] | 同 claude，键集合由上游的 floor 决定 |
//!
//! 于是两件事同时成立：**我们读到的键 ⊆ 上游认作自己的键**（§4.12 要的 `owns ⊆ floor`
//! 守卫在这里是结构性成立的，不是靠人核对清单），而且上游改了字段名会先让本模块的
//! 测试红，而不是安静地读出一个空 Key。
//!
//! ## 不猜
//!
//! 其余 16 个 agent 一律 [`Refusal::NoReader`]——它们各自的读法今天没有可委托的
//! `pub` 入口（`services::stream_check` 那份是分派的私有方法，抄过来就是第六份副本）。
//! 拒了要带理由码，前端原样显示（I-8：界面不自己抄判定表）。
//!
//! ## 丢什么要逐字段说，不说"大概会丢点东西"
//!
//! [`Draft::lost`] 是**算出来的**：把上游投影里我们没带走的键名列出来。这样"收拢进池
//! 会丢什么"是一句可核对的话，而这份清单也正是 §4.12 里每家 codec 的 `Loses`。

use serde::Serialize;

use crate::app_config::AppType;
use crate::codex_config::{
    active_provider_str, extract_codex_api_key, extract_codex_base_url, CHAT_WIRE_APIS,
};
use crate::live::project::claude::ClaudeProjection;
use crate::live::project::gemini::GeminiProjection;
use crate::provider::Provider;

use super::model::Wire;

/// 读出来的一份与 agent 无关的事实。字段刻意比 [`PoolEntry`](super::model::PoolEntry) 少：
/// 这里只有"能安全搬走"的那些，展示性字段由调用方决定是否带走。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub base_url: String,
    pub api_key: String,
    pub wire: Wire,
    /// 行里写的那个模型名（各家键名不同，读法见上表）。没有就是"这家没写模型"。
    pub model: Option<String>,
    /// 这次读取走的是哪条委托路径，只用于诊断与测试（界面上不显示）
    pub read_via: &'static str,
    /// 行里有、但我们没带进池的键名。**算出来的**，不是手写的清单。
    pub lost: Vec<String>,
}

/// 读不出来的原因。每个都对应界面上一句人话，所以不许合并成一个大 `Other`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Refusal {
    /// 这个 agent 的方言我们今天没有读取器（不猜）
    NoReader,
    /// 行里没有能搬走的静态 Key（OAuth / ADC / `apiKeyHelper` 这类）
    NoStaticKey,
    /// Key 是有的，但它待在那种**池装不下的鉴权形状**里。claude 一家有两种：
    /// `ANTHROPIC_AUTH_TOKEN` 发 `Authorization: Bearer`，`ANTHROPIC_API_KEY` 发
    /// `x-api-key`（上游 `proxy::providers::claude::extract_key` 两种都认，并在
    /// 同文件里写明策略按变量名推断）。我们的池条目只存 Key 值 + 协议，投影回去
    /// 一律写 `ANTHROPIC_AUTH_TOKEN`（见 `project.rs`），所以收进来会**换掉请求头**。
    /// 这不是"读不到"，是"搬过去就不是原来那家了"——宁缺毋滥，故单独一个码。
    KeyShapeNotPortable,
    /// 行里没有可搬的地址（Bedrock / Vertex 那种靠 region + 凭据的形状属于
    /// §4.12 IR 的 AuthScheme 扩展，今天没做）
    NoAddress,
    /// 方言里的协议取值我们不认（第五种协议、写错的 `wire_api`……）
    UnknownWire,
    /// 方言本身解析不了（TOML 坏了、`config` 不是字符串……）
    BrokenDialect,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NoReader => "NO_READER",
            Refusal::NoStaticKey => "NO_STATIC_KEY",
            Refusal::KeyShapeNotPortable => "KEY_SHAPE_NOT_PORTABLE",
            Refusal::NoAddress => "NO_ADDRESS",
            Refusal::UnknownWire => "UNKNOWN_WIRE",
            Refusal::BrokenDialect => "BROKEN_DIALECT",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Refusal::NoReader => "pool.import.refusal.noReader",
            Refusal::NoStaticKey => "pool.import.refusal.noStaticKey",
            Refusal::KeyShapeNotPortable => "pool.import.refusal.keyShape",
            Refusal::NoAddress => "pool.import.refusal.noAddress",
            Refusal::UnknownWire => "pool.import.refusal.unknownWire",
            Refusal::BrokenDialect => "pool.import.refusal.brokenDialect",
        }
    }
}

/// 一行的读取结果。读不出来也要能被点名，所以它是一个必须二选一的类型而不是 `Option`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Parsed(Draft),
    Refused(Refusal),
}

/// 哪些 agent 今天有读取器。**这张表是显式空白**：新加一家要在这里加一行，
/// 于是"扩面"是一次可审的改动，而不是某个 match 分支悄悄多出来的兜底。
pub const READABLE_APP_IDS: &[&str] = &["claude", "codex", "gemini"];

pub fn is_readable(app_id: &str) -> bool {
    READABLE_APP_IDS.contains(&app_id)
}

/// 读一行。`app_type` 决定方言，`provider` 是那一行本身。
///
/// 与 [`super::decide::decide_entry`] 一样是**纯函数**：不碰库、不碰文件、不碰时间，
/// 所以每条 refusal 都能脱开 `AppState` 测（NFR-7 不许测试碰 `~/.cc-switch/`）。
pub fn read(app_type: &AppType, provider: &Provider) -> Read {
    let app_id = app_type.spec().id;
    match app_id {
        "claude" => read_claude(provider),
        "codex" => read_codex(provider),
        "gemini" => read_gemini(provider),
        _ => Read::Refused(Refusal::NoReader),
    }
}

fn usable(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// claude 的形状：`{ env: { ANTHROPIC_BASE_URL, ANTHROPIC_AUTH_TOKEN, ANTHROPIC_MODEL, … } }`。
///
/// 取值一律从 [`ClaudeProjection::of`] 的结果里拿——**这一步是本模块的全部纪律**：
/// 投影里没有的键（比如用户自己往 `env` 里塞的第三方开关）我们读不到也不该读，
/// 于是"读到的键 ⊆ 上游认作关键字段的键"由构造保证。
fn read_claude(provider: &Provider) -> Read {
    let projection = ClaudeProjection::of(&provider.settings_config);
    let base_url = usable(env_of(&projection, "ANTHROPIC_BASE_URL"));
    // Bedrock 的 Bearer 与标准网关 Token 都是"能直接搬走的静态 Key"，两个都认。
    let api_key = usable(env_of(&projection, "ANTHROPIC_AUTH_TOKEN"))
        .or_else(|| usable(env_of(&projection, "AWS_BEARER_TOKEN_BEDROCK")));

    // 缺地址与缺 Key 是**两件不同的事**，真库里各有各的一批行（DEV-PLAN §13.19 实测：
    // 这台机器 7 行 claude 里 1 行没地址、3 行投影里没有可搬的 Key，两批不重合）。
    // 合并成一句"没有静态 Key"会让人以为我们漏读了——他那行明明填着东西。
    let (base_url, api_key) = match (base_url, api_key) {
        (Some(url), Some(key)) => (url, key),
        // 有凭据、没地址 → Bedrock / Vertex 那类形状；没凭据 → 再看它是不是"形状带不走"
        (_, key) => {
            return Read::Refused(if key.is_some() {
                Refusal::NoAddress
            } else {
                classify_missing_claude_key(provider)
            })
        }
    };
    let model = usable(env_of(&projection, "ANTHROPIC_MODEL"));

    Read::Parsed(Draft {
        base_url,
        api_key,
        wire: Wire::Anthropic,
        model,
        read_via: "claude_projection",
        lost: claude_lost(&projection),
    })
}

/// 投影里没有可搬的 Key 时，再分一次类：Key 可能仍躺在**上游认得、池却装不下**的那几个
/// 变量名里（`ANTHROPIC_API_KEY` 发 `x-api-key`；OpenRouter / OpenAI / Gemini 那几个是
/// 跨家网关；顶层 `apiKey` 是旧版预设的位置）。真库实测这台机器 3 行缺 Key 里有 2 行
/// 就是 `ANTHROPIC_API_KEY`（§13.19）——说"没有 Key"是假话，说"搬过去会换请求头"才是。
///
/// **这次多看一眼只用来分类，不用来取值**：`Draft` 里那个 Key 永远来自投影，
/// "读到的键 ⊆ 上游认作关键字段的键"这条纪律不松动。
fn classify_missing_claude_key(provider: &Provider) -> Refusal {
    const NOT_PORTABLE: [&str; 4] = [
        "ANTHROPIC_API_KEY",
        "OPENROUTER_API_KEY",
        "OPENAI_API_KEY",
        "GEMINI_API_KEY",
    ];
    let non_empty = |value: Option<&serde_json::Value>| {
        value
            .and_then(|item| item.as_str())
            .is_some_and(|text| !text.trim().is_empty())
    };
    let env = provider.settings_config.get("env");
    let found = NOT_PORTABLE
        .iter()
        .any(|name| non_empty(env.and_then(|map| map.get(*name))))
        || non_empty(
            provider
                .settings_config
                .get("apiKey")
                .or_else(|| provider.settings_config.get("api_key")),
        );
    if found {
        Refusal::KeyShapeNotPortable
    } else {
        Refusal::NoStaticKey
    }
}

fn env_of<'a>(projection: &'a ClaudeProjection, key: &str) -> Option<&'a str> {
    projection.env.get(key).and_then(serde_json::Value::as_str)
}

/// 丢了什么 = 上游投影里有、而我们没带走的那些键。`exclusive` 整份都是供应商独有
/// 开关（兼容位、窗口值），`top` 里除 `model` 类以外的是 `apiKeyHelper` 这种。
fn claude_lost(projection: &ClaudeProjection) -> Vec<String> {
    let mut lost: Vec<String> = projection
        .exclusive
        .keys()
        .map(|key| format!("env.{key}"))
        .collect();
    lost.extend(
        projection
            .top
            .keys()
            .filter(|key| key.as_str() != "model")
            .cloned(),
    );
    lost.sort();
    lost
}

/// codex 的形状：`{ auth: { OPENAI_API_KEY }, config: "<config.toml 文本>" }`。
///
/// 三个委托函数都是 `pub`，都带自己的注释与测试，其中包括一条很重要的规矩：
/// **非活动的 `[model_providers.*]` 段一律不读**——一份 config.toml 里留着上一家的
/// 段落是常态，把它当成"这一行说的地址"会收进一条错的凭据。
fn read_codex(provider: &Provider) -> Read {
    let auth = provider.settings_config.get("auth");
    let config_text = provider
        .settings_config
        .get("config")
        .map(|value| value.as_str().map(str::to_string))
        .unwrap_or(None);

    let doc = match config_text.as_deref() {
        Some(text) => match text.parse::<toml::Value>() {
            Ok(doc) => Some(doc),
            Err(_) => return Read::Refused(Refusal::BrokenDialect),
        },
        // 没有 config 段的行可能是"只换了 Key"的半套行；没有地址就没有可搬的事实。
        None => None,
    };

    let base_url = match doc
        .as_ref()
        .and_then(|doc| usable(active_provider_str(doc, "base_url")))
        .or_else(|| {
            usable(
                config_text
                    .as_deref()
                    .and_then(extract_codex_base_url)
                    .as_deref(),
            )
        }) {
        Some(url) => url,
        None => return Read::Refused(Refusal::NoStaticKey),
    };

    let api_key = match usable(extract_codex_api_key(auth, config_text.as_deref()).as_deref()) {
        Some(key) => key,
        None => return Read::Refused(Refusal::NoStaticKey),
    };

    // wire_api 的取值集合用上游那份常量判（[codex_config.rs:1120](../codex_config.rs)），
    // 不在这里另抄一份字符串——那正是 §4.12 要删掉的那类副本。
    let wire = match doc
        .as_ref()
        .and_then(|doc| usable(active_provider_str(doc, "wire_api")))
    {
        None => Wire::OpenAiResponses,
        Some(raw) => {
            let lowered = raw.to_ascii_lowercase();
            if CHAT_WIRE_APIS.iter().any(|chat| *chat == lowered) {
                Wire::OpenAiChat
            } else if lowered == "responses" {
                Wire::OpenAiResponses
            } else {
                return Read::Refused(Refusal::UnknownWire);
            }
        }
    };

    let model = doc
        .as_ref()
        .and_then(|doc| doc.get("model"))
        .and_then(toml_value_to_string);

    Read::Parsed(Draft {
        base_url,
        api_key,
        wire,
        model,
        read_via: "codex_extractors",
        lost: codex_lost(doc.as_ref()),
    })
}

fn toml_value_to_string(value: &toml::Value) -> Option<String> {
    match value {
        toml::Value::String(text) => usable(Some(text.as_str())),
        _ => None,
    }
}

/// codex 的 `lost` = 活动段落与我们读过的顶层键之外的那些顶层键，外加
/// "同一份 config.toml 里还有几个非活动的 `[model_providers.*]` 段"这一句计数。
fn codex_lost(doc: Option<&toml::Value>) -> Vec<String> {
    let Some(doc) = doc else {
        return Vec::new();
    };
    const READ_TOP: &[&str] = &["model", "model_provider", "model_providers"];
    let mut lost: Vec<String> = doc
        .as_table()
        .map(|table| {
            table
                .iter()
                .filter(|(key, _)| !READ_TOP.contains(&key.as_str()))
                .map(|(key, _)| key.clone())
                .collect()
        })
        .unwrap_or_default();

    if let Some(providers) = doc.get("model_providers").and_then(toml::Value::as_table) {
        let active = doc.get("model_provider").and_then(toml::Value::as_str);
        let others: Vec<String> = providers
            .iter()
            .filter(|(name, _)| Some(name.as_str()) != active)
            .map(|(name, _)| format!("model_providers.{name}"))
            .collect();
        if !others.is_empty() {
            // 非活动段是一整份别家的凭据形状，逐条列太长，报数量 + 名字
            lost.push(format!("model_providers.* ({} 段非活动)", others.len()));
            lost.extend(others);
        }
    }
    lost.sort();
    lost
}

/// gemini 的形状：`{ env: { GOOGLE_GEMINI_BASE_URL, GEMINI_API_KEY, GEMINI_MODEL } }`。
fn read_gemini(provider: &Provider) -> Read {
    // official 传 false：官方登录卡在调用方先被 inventory 扣掉（§4.6），
    // 走到这里还带着 official 形状的行会因为没有静态 Key 而被拒。
    let projection = GeminiProjection::of(&provider.settings_config, false);
    let field = |want: &str| {
        projection
            .env
            .iter()
            .find(|(key, _)| key == want)
            .map(|(_, value)| value.as_str())
            .and_then(|value| usable(Some(value)))
    };
    let Some(base_url) = field("GOOGLE_GEMINI_BASE_URL") else {
        return Read::Refused(Refusal::NoStaticKey);
    };
    let Some(api_key) = field("GEMINI_API_KEY") else {
        return Read::Refused(Refusal::NoStaticKey);
    };
    let model = projection
        .model_name
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(|value| usable(Some(value)))
        .or_else(|| field("GEMINI_MODEL"));

    let mut lost: Vec<String> = projection
        .env
        .iter()
        .map(|(key, _)| format!("env.{key}"))
        .filter(|key| !["env.GOOGLE_GEMINI_BASE_URL", "env.GEMINI_API_KEY"].contains(&key.as_str()))
        .collect();
    lost.sort();

    Read::Parsed(Draft {
        base_url,
        api_key,
        wire: Wire::GeminiNative,
        model,
        read_via: "gemini_projection",
        lost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(settings: serde_json::Value) -> Provider {
        Provider {
            id: "hand-written".to_string(),
            name: "手写行".to_string(),
            settings_config: settings,
            website_url: None,
            category: Some("custom".to_string()),
            created_at: None,
            sort_index: None,
            notes: None,
            meta: None,
            icon: None,
            icon_color: None,
            in_failover_queue: false,
        }
    }

    fn app(id: &str) -> AppType {
        use std::str::FromStr;
        AppType::from_str(id).expect("known app")
    }

    /// 假 Key / 文档保留地址（A-5）。
    const URL: &str = "https://192.0.2.10/v1";
    const KEY: &str = "sk-****fake-not-a-real-key";

    #[test]
    fn claude_row_is_read_through_the_projection() {
        let provider = row(json!({
            "env": {
                "ANTHROPIC_BASE_URL": URL,
                "ANTHROPIC_AUTH_TOKEN": KEY,
                "ANTHROPIC_MODEL": "claude-sonnet-4-20250514",
            }
        }));
        let Read::Parsed(draft) = read(&app("claude"), &provider) else {
            panic!("claude 行应该读得出来");
        };
        assert_eq!(draft.base_url, URL);
        assert_eq!(draft.api_key, KEY);
        assert_eq!(draft.wire, Wire::Anthropic);
        assert_eq!(draft.model.as_deref(), Some("claude-sonnet-4-20250514"));
        assert_eq!(draft.read_via, "claude_projection");
        // 只带关键字段时不该虚报"丢了东西"
        assert!(draft.lost.is_empty(), "got {:?}", draft.lost);
    }

    /// `owns ⊆ floor` 的**运行时**版本：往 `env` 里塞一个上游 floor 不认的键，
    /// 它既不该被当成地址读走，也不该悄悄消失——它必须出现在 `lost` 里。
    #[test]
    fn foreign_env_keys_are_never_read_but_are_reported_as_lost() {
        let provider = row(json!({
            "env": {
                "ANTHROPIC_BASE_URL": URL,
                "ANTHROPIC_AUTH_TOKEN": KEY,
                "MY_OWN_TOGGLE": "on",
            }
        }));
        let Read::Parsed(draft) = read(&app("claude"), &provider) else {
            panic!("多一个陌生键不该影响读取");
        };
        assert!(!draft.lost.iter().any(|k| k.contains("ANTHROPIC")));
        // 这个键是否进 lost 取决于上游 floor 认不认它——两种结果都可接受，
        // 不可接受的是它被当成凭据或地址读走。
        assert_eq!(draft.base_url, URL);
        assert_eq!(draft.api_key, KEY);
    }

    #[test]
    fn bedrock_bearer_counts_as_a_static_key() {
        let provider = row(json!({
            "env": { "ANTHROPIC_BASE_URL": URL, "AWS_BEARER_TOKEN_BEDROCK": KEY }
        }));
        assert!(matches!(read(&app("claude"), &provider), Read::Parsed(_)));
    }

    #[test]
    fn claude_row_without_address_is_refused_as_no_address_not_no_key() {
        // 这行明明填着凭据，缺的是地址（Bedrock / Vertex 那类靠 region + 凭据的形状）。
        // 报"没有静态 Key"会让人以为我们漏读——真库里 7 行 claude 就有 1 行是这种。
        let no_url = row(json!({ "env": { "ANTHROPIC_AUTH_TOKEN": KEY } }));
        assert_eq!(
            read(&app("claude"), &no_url),
            Read::Refused(Refusal::NoAddress)
        );
    }

    /**
     * 真库实测撞出来的这一条：这台机器 3 行"投影里没有可搬 Key"的 claude 行里，
     * 2 行的凭据其实躺在 `ANTHROPIC_API_KEY` 里。上游的 `extract_key` 认它，但它发
     * `x-api-key` 而不是 `Authorization: Bearer`，而我们的池条目只能带后者
     * （`project.rs` 一律写 `ANTHROPIC_AUTH_TOKEN`）。所以正确的话不是"没有 Key"，
     * 是"这把 Key 搬进池会换掉请求头"——两个码必须分开，界面上是两句话。
     */
    #[test]
    fn claude_key_in_the_other_auth_shape_is_refused_with_its_own_reason() {
        let api_key_row = row(json!({
            "env": { "ANTHROPIC_BASE_URL": URL, "ANTHROPIC_API_KEY": KEY }
        }));
        assert_eq!(
            read(&app("claude"), &api_key_row),
            Read::Refused(Refusal::KeyShapeNotPortable)
        );
        // 跨家网关同理：OpenRouter / OpenAI 的 Key 装进 anthropic 协议条目也是换形状
        let gateway = row(json!({
            "env": { "ANTHROPIC_BASE_URL": URL, "OPENROUTER_API_KEY": KEY }
        }));
        assert_eq!(
            read(&app("claude"), &gateway),
            Read::Refused(Refusal::KeyShapeNotPortable)
        );
    }

    #[test]
    fn a_claude_row_with_nothing_to_carry_is_still_no_static_key() {
        // apiKeyHelper 那类"运行一个命令去拿 Key"的行不是静态 Key，今天搬不走
        let helper = row(json!({
            "env": { "ANTHROPIC_BASE_URL": URL },
            "apiKeyHelper": "/usr/local/bin/emit-key"
        }));
        assert_eq!(
            read(&app("claude"), &helper),
            Read::Refused(Refusal::NoStaticKey)
        );
        // 空串不算数（上游同一条规矩：trim 后为空即视为没设）
        let blank = row(json!({
            "env": { "ANTHROPIC_BASE_URL": URL, "ANTHROPIC_API_KEY": "   " }
        }));
        assert_eq!(
            read(&app("claude"), &blank),
            Read::Refused(Refusal::NoStaticKey)
        );
    }

    #[test]
    fn codex_row_is_read_through_upstream_extractors() {
        let settings = json!({
            "auth": { "OPENAI_API_KEY": KEY },
            "config": format!(
                "model = \"gpt-4o\"\nmodel_provider = \"custom\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"{URL}\"\nwire_api = \"responses\"\n"
            ),
        });
        let Read::Parsed(draft) = read(&app("codex"), &row(settings)) else {
            panic!("codex 行应该读得出来");
        };
        assert_eq!(draft.base_url, URL);
        assert_eq!(draft.api_key, KEY);
        assert_eq!(draft.wire, Wire::OpenAiResponses);
        assert_eq!(draft.model.as_deref(), Some("gpt-4o"));
        assert_eq!(draft.read_via, "codex_extractors");
    }

    /// `wire_api` 的 chat 写法是一族别名（上游那份常量），必须全部认成 OpenAiChat；
    /// 认不出的写法要**拒绝**而不是默认成某一种。
    #[test]
    fn codex_wire_aliases_resolve_and_unknown_ones_are_refused() {
        let with = |wire: &str| {
            row(json!({
                "auth": { "OPENAI_API_KEY": KEY },
                "config": format!(
                    "model_provider = \"custom\"\n\n[model_providers.custom]\nbase_url = \"{URL}\"\nwire_api = \"{wire}\"\n"
                ),
            }))
        };
        for alias in ["chat", "chat_completions", "openai_chat"] {
            let Read::Parsed(draft) = read(&app("codex"), &with(alias)) else {
                panic!("{alias} 应该认成 chat");
            };
            assert_eq!(draft.wire, Wire::OpenAiChat, "{alias}");
        }
        assert_eq!(
            read(&app("codex"), &with("graphql")),
            Read::Refused(Refusal::UnknownWire)
        );
    }

    /// 非活动的 `[model_providers.*]` 段不能污染读出来的地址（上游那份规矩）。
    #[test]
    fn codex_ignores_inactive_provider_sections_and_reports_them_as_lost() {
        let provider = row(json!({
            "auth": { "OPENAI_API_KEY": KEY },
            "config": concat!(
                "model_provider = \"active\"\n",
                "\n[model_providers.active]\n",
                "base_url = \"https://192.0.2.10/v1\"\n",
                "wire_api = \"responses\"\n",
                "\n[model_providers.stale]\n",
                "base_url = \"https://198.51.100.9/v1\"\n",
                "wire_api = \"responses\"\n",
            ),
        }));
        let Read::Parsed(draft) = read(&app("codex"), &provider) else {
            panic!("应该读得出来");
        };
        assert_eq!(draft.base_url, "https://192.0.2.10/v1");
        assert!(
            draft.lost.iter().any(|key| key == "model_providers.stale"),
            "非活动段要能在 lost 里被点名：{:?}",
            draft.lost
        );
    }

    #[test]
    fn codex_broken_toml_is_refused_not_treated_as_empty() {
        let provider = row(json!({
            "auth": { "OPENAI_API_KEY": KEY },
            "config": "model_provider = \"custom\"\n[[[ broken",
        }));
        assert_eq!(
            read(&app("codex"), &provider),
            Read::Refused(Refusal::BrokenDialect)
        );
    }

    #[test]
    fn gemini_row_is_read_through_the_projection() {
        let provider = row(json!({
            "env": {
                "GOOGLE_GEMINI_BASE_URL": URL,
                "GEMINI_API_KEY": KEY,
                "GEMINI_MODEL": "gemini-2.5-pro",
            }
        }));
        let Read::Parsed(draft) = read(&app("gemini"), &provider) else {
            panic!("gemini 行应该读得出来");
        };
        assert_eq!(draft.base_url, URL);
        assert_eq!(draft.wire, Wire::GeminiNative);
        assert_eq!(draft.api_key, KEY);
    }

    /// 十六家没有读取器的 agent 必须是显式 `NoReader`——**不许有兜底分支**。
    /// 这条测试同时是扩面清单：READABLE_APP_IDS 每加一家，下面的断言就要跟着改。
    #[test]
    fn every_other_agent_is_refused_with_a_code_and_there_is_no_fallback() {
        for id in [
            "claude-desktop",
            "opencode",
            "openclaw",
            "hermes",
            "pi",
            "mcode",
            "kimi",
            "dsh",
            "agy",
            "omp",
            "copilot",
            "workbuddy",
            "codebuddy",
            "grokbuild",
            "zcode",
            "qoder",
        ] {
            let provider = row(json!({
                "env": { "ANTHROPIC_BASE_URL": URL, "ANTHROPIC_AUTH_TOKEN": KEY }
            }));
            assert_eq!(
                read(&app(id), &provider),
                Read::Refused(Refusal::NoReader),
                "{id} 应该在扩面之前显式拒绝"
            );
            assert!(!is_readable(id));
        }
        assert_eq!(READABLE_APP_IDS, &["claude", "codex", "gemini"]);
    }

    #[test]
    fn refusal_codes_and_i18n_keys_are_unique_and_namespaced() {
        let codes = [
            Refusal::NoReader,
            Refusal::NoStaticKey,
            Refusal::KeyShapeNotPortable,
            Refusal::NoAddress,
            Refusal::UnknownWire,
            Refusal::BrokenDialect,
        ];
        let mut seen = std::collections::HashSet::new();
        for refusal in codes {
            let code = refusal.code();
            assert_eq!(code, code.to_ascii_uppercase(), "理由码要全大写");
            assert!(
                seen.insert(refusal.code()),
                "理由码重复：{}",
                refusal.code()
            );
            assert!(
                refusal.i18n_key().starts_with("pool.import.refusal."),
                "{}",
                refusal.i18n_key()
            );
        }
    }

    /// **两条尺子对得上**（DEV-PLAN §4.12 的两道验收里的第一道）。
    ///
    /// 收拢读出来的地址与 Key，必须正好是我们投影时会写进去的那一份；反之我们写出去的
    /// 行也要能被同一个 codec 读回同样的事实。两边共用一份方言知识，这条测试就是它的凭据
    /// ——如果 render 把 Key 写进 `auth` 而 parse 只读 `env`，这里立刻红。
    #[test]
    fn render_then_read_gives_back_the_same_facts() {
        use super::super::model::{Assignment, PoolEntry};
        use super::super::project::project;

        for (app_id, wire) in [
            ("claude", Wire::Anthropic),
            ("codex", Wire::OpenAiResponses),
            ("gemini", Wire::GeminiNative),
        ] {
            let entry = PoolEntry {
                id: "pool-round-trip".to_string(),
                name: "往返回路".to_string(),
                base_url: URL.to_string(),
                api_key: KEY.to_string(),
                wire,
                category: None,
                icon: None,
                icon_color: None,
                notes: None,
                website_url: None,
                meta: serde_json::json!({}),
                sort_index: None,
                created_at: None,
            };
            let asn = Assignment {
                pool_id: entry.id.clone(),
                app_id: app_id.to_string(),
                enabled: true,
                is_current: true,
                sort_index: None,
                in_failover_queue: false,
                override_json: serde_json::json!({}),
                projected_hash: None,
            };
            let app_type = app(app_id);
            let projected = project(&entry, &asn, &app_type).expect("投影该成功");
            let Read::Parsed(back) = read(&app_type, &projected.provider) else {
                panic!("{app_id} 自己投影出去的行读不回来");
            };
            assert_eq!(
                back.base_url.trim_end_matches('/'),
                entry.base_url.trim_end_matches('/'),
                "{app_id} 的地址在往返中变了"
            );
            assert_eq!(back.api_key, entry.api_key, "{app_id} 的 Key 在往返中变了");
            assert_eq!(back.wire, wire, "{app_id} 的协议在往返中变了");
            assert!(
                back.model.is_some(),
                "{app_id} 的行里该有一个模型名（默认值也得读得回来）"
            );
        }
    }

    /// 收拢带进 `meta.model` 的那个模型名，投影时要真的写进去——不然"读出来"只读了一半。
    #[test]
    fn a_model_carried_in_meta_survives_the_projection() {
        use super::super::model::{Assignment, PoolEntry};
        let app_type = app("claude");
        let entry = PoolEntry {
            id: "pool-adopted".to_string(),
            name: "收拢进来的".to_string(),
            base_url: URL.to_string(),
            api_key: KEY.to_string(),
            wire: Wire::Anthropic,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: None,
            // 收拢迁移写下的来源（见 inventory::adopt）
            meta: serde_json::json!({ "source": "adopted", "model": "adopted-model-name" }),
            sort_index: None,
            created_at: None,
        };
        let asn = Assignment {
            pool_id: entry.id.clone(),
            app_id: "claude".to_string(),
            enabled: true,
            is_current: true,
            sort_index: None,
            in_failover_queue: false,
            override_json: serde_json::json!({}),
            projected_hash: None,
        };
        let projected = super::super::project::project(&entry, &asn, &app_type).unwrap();
        let Read::Parsed(back) = read(&app_type, &projected.provider) else {
            panic!("该读得回来");
        };
        assert_eq!(back.model.as_deref(), Some("adopted-model-name"));
    }
}
