//! 路由器**到底**能不能替某个 agent 说某种上游协议（T-25 的登记表）。
//!
//! 与 [`super::decide`] 的分工是有意分开的两问：
//!
//! - `decide` 只回答"这个 agent 有没有本地路由器"——读 `AppSpec.route_mode`，
//!   I-8 不许我们新增能力位；
//! - 这一层回答"这一对协议，路由器今天转不转"。
//!
//! 分开是因为合在一起会**过度许诺**：claude / codex / gemini 三个 agent 的
//! `route_mode` 都是 `true`（[app_config.rs:372-399](../../app_config.rs)），
//! 只看那一位就会把"gemini 客户端接 anthropic 上游"报成 `Routed`——可 Gemini 适配器
//! 压根没有转换器（见下表第三行）。那不是"要等路由器"，那是**永远等不到**。
//!
//! ## 登记表与其证据
//!
//! | agent | 原生 | 路由器还能接 | 证据 |
//! | --- | --- | --- | --- |
//! | `claude` | anthropic | openai_chat · openai_responses · gemini_native | 上游按 `meta.apiFormat` 选转换器（[providers/claude.rs:36](../../proxy/providers/claude.rs) `get_claude_api_format`），认得的四个串写死在 [upstream_stream_mode.rs:71-79](../../proxy/upstream_stream_mode.rs#L71-L79) |
//! | `codex` | openai_responses | anthropic · openai_chat | 上游格式枚举只有三个值、没有 Gemini（[forwarder.rs:77-81](../../proxy/forwarder.rs#L77-L81) `CodexUpstreamFormat`）；anthropic 那条由 `meta.apiFormat` 触发（[providers/codex.rs:168](../../proxy/providers/codex.rs#L168) `codex_provider_uses_anthropic`、[:198](../../proxy/providers/codex.rs#L198)） |
//! | `gemini` | gemini_native | —— | `GeminiAdapter` 没实现 `transform_request`，用的是 trait 里的恒等默认值（[providers/adapter.rs:48-50](../../proxy/providers/adapter.rs#L48-L50)、[providers/gemini.rs:127](../../proxy/providers/gemini.rs#L127)）：只透传 |
//!
//! **这里刻意不复制上游的判断**。上面每一行的"能接"都是上游实现里已经存在的分支——
//! 本模块只登记"我们要不要向用户许诺这一对"，真正的选择仍由上游那几个函数决定
//! （[`tests::upstream_own_predicate_agrees_on_the_codex_anthropic_pair`] 就拿上游的
//! 谓词复核我们登记的那一条，而不是只信这段注释）。上游改了判断，那条测试会红。
//!
//! ## 投影行要写的格式标记
//!
//! 就是 [`Wire::as_str`] 本身：`anthropic` / `openai_chat` / `openai_responses` /
//! `gemini_native`。这一层不另起名字，也不留一个"将来才用得上"的包装函数——CI 的
//! clippy 是 `-D warnings`，没人调的 `pub fn` 当场就红。四个串是否还是上游认的那四个，
//! 由 [`tests::the_api_format_vocabulary_is_what_upstream_accepts`] 拿上游自己的解析
//! 函数复核，改名不会悄悄溜走。
//!
//! 注意 `meta.apiFormat` 在 [provider.rs:644](../../provider.rs#L644) 的注释写着
//! "仅 Claude 供应商使用"，但 `codex_provider_uses_anthropic` 确实也读它（还额外读
//! `settings_config.apiFormat` 与 `config` 里的 `wire_api`）。以代码为准，注释是旧的。
//! T-25b 写投影行时直接取 `entry.wire.as_str()`。
//!
//! ## 这一层今天还不落地
//!
//! 判定与登记表就位了，但**没有**任何写路径调用它：真正"接管"一个 agent 要动的是
//! 模式状态（`live-state.json`），不是 `providers` 表——详见 DEV-PLAN §13.12。
//! 在那之前，`Routed` 依旧映射成 `needsRouter`，一行不写。

use super::model::Wire;

/// 某个 agent 经本地路由器**额外**能接的上游协议（不含它原生那一种——
/// 原生那一协议走直连，不需要路由器）。
///
/// `None` = 这个 agent 我们没登记（与 `decide::native_wires` 同一套"先拒后补"规矩）。
/// 空数组 = 登记过了，而且核实过"路由器不替它转任何协议"（`gemini` 就是这一格）。
pub fn routable_wires(app_id: &str) -> Option<&'static [Wire]> {
    match app_id {
        // 证据：get_claude_api_format 认这四个串，anthropic 是原生（透传）不是转换。
        "claude" => Some(&[Wire::OpenAiChat, Wire::OpenAiResponses, Wire::GeminiNative]),
        // 证据：CodexUpstreamFormat 只有 NativeResponses / ChatCompletions / Anthropic。
        "codex" => Some(&[Wire::Anthropic, Wire::OpenAiChat]),
        // 证据：GeminiAdapter 用 trait 的恒等默认 transform_request，只透传。
        "gemini" => Some(&[]),
        _ => None,
    }
}

/// 路由器能不能替 `app_id` 说 `entry_wire` 那种上游协议。
///
/// 未登记的 agent、原生协议本身、登记表里没有的一对，全部返回 `false`——
/// 调用方不许因为"`route_mode` 是 true"就自行判断成可以。
pub fn is_routable(app_id: &str, entry_wire: Wire) -> bool {
    routable_wires(app_id).is_some_and(|wires| wires.contains(&entry_wire))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use crate::proxy::providers;
    use crate::proxy::upstream_stream_mode::UpstreamWire;
    use serde_json::json;

    /// 登记表形状本身。改这一格必须同时改上面那张表的证据列。
    #[test]
    fn registry_matches_the_evidence_table() {
        assert_eq!(
            routable_wires("claude"),
            Some(&[Wire::OpenAiChat, Wire::OpenAiResponses, Wire::GeminiNative][..])
        );
        assert_eq!(
            routable_wires("codex"),
            Some(&[Wire::Anthropic, Wire::OpenAiChat][..])
        );
        // 登记了、但确实不转任何协议：空数组，不是 None。
        assert_eq!(routable_wires("gemini"), Some(&[][..]));
        assert_eq!(routable_wires("kimi"), None);
    }

    #[test]
    fn native_wires_are_never_listed_as_routable() {
        // 原生协议是直连的活；登记成"可路由"会让判定表出现第二条路径。
        for (app, native) in [
            ("claude", Wire::Anthropic),
            ("codex", Wire::OpenAiResponses),
            ("gemini", Wire::GeminiNative),
        ] {
            assert!(
                !is_routable(app, native),
                "{app} 的原生协议 {native:?} 不该出现在路由表里"
            );
        }
    }

    /// codex 客户端接 gemini 上游：路由器没有这条路（枚举里就没有那个值），
    /// 所以不许许诺。
    #[test]
    fn codex_cannot_be_served_from_a_gemini_upstream() {
        assert!(!is_routable("codex", Wire::GeminiNative));
        assert!(is_routable("codex", Wire::Anthropic));
    }

    /// gemini 客户端接任何非原生上游都不行——这正是 `route_mode == true`
    /// 单独不足以判成 Routed 的地方。
    #[test]
    fn gemini_promises_nothing() {
        for wire in [Wire::Anthropic, Wire::OpenAiChat, Wire::OpenAiResponses] {
            assert!(
                !is_routable("gemini", wire),
                "gemini 接 {wire:?} 是没有转换器的那种'要路由器'"
            );
        }
    }

    /// 我们的四个协议串必须还是上游认得的 `apiFormat` 串——用上游自己的解析函数复核。
    #[test]
    fn the_api_format_vocabulary_is_what_upstream_accepts() {
        for wire in [
            Wire::Anthropic,
            Wire::OpenAiChat,
            Wire::OpenAiResponses,
            Wire::GeminiNative,
        ] {
            assert!(
                UpstreamWire::from_claude_api_format(wire.as_str()).is_some(),
                "上游不再认 {:?}，投影行要写的格式串得跟着改",
                wire.as_str()
            );
        }
    }

    fn row_with_api_format(format: &str) -> Provider {
        Provider::with_id(
            "pool-row".into(),
            "Pool Row".into(),
            json!({
                "config": "model_provider = \"custom\"\n\n[model_providers.custom]\nwire_api = \"responses\"\n",
                // 上游也读 settings_config 上的这个键（providers/codex.rs:169-184）
                "apiFormat": format,
            }),
            None,
        )
    }

    /// 不复制上游的判断：我们登记的那一条（codex ← anthropic）拿上游**自己的谓词**复核。
    /// 上游哪天改了触发条件，这条会红，而不是留下一段过期的注释。
    #[test]
    fn upstream_own_predicate_agrees_on_the_codex_anthropic_pair() {
        let row = row_with_api_format(Wire::Anthropic.as_str());
        assert!(
            providers::should_convert_codex_responses_to_anthropic(&row, "/v1/responses"),
            "上游已经不认为 apiFormat=anthropic 的 codex 行要走 Anthropic 转换"
        );
        // 反例：登记成"可路由"的 gemini 上游，上游自己也不会替 codex 客户端转。
        let gemini_row = row_with_api_format(Wire::GeminiNative.as_str());
        assert!(
            !providers::should_convert_codex_responses_to_anthropic(&gemini_row, "/v1/responses"),
            "上游的触发条件比我们登记的更宽，登记表要补齐"
        );
    }
}
