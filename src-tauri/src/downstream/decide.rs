//! 协议判定（DEV-PLAN §4.4）——纯函数，表驱动测试，不碰数据库也不碰文件系统。
//!
//! 判定只读 [`AppSpec`] 的四个既有能力位与池条目的 `wire_protocol`，
//! **不新增能力字段**（I-8）。需要加位时在 `AppSpec` 枚举末尾追加。
//!
//! 短路顺序是规格的一部分，不是实现细节：官方卡先看（它根本不该进判定），
//! 协议匹配其次（能直连就不要绕路由器），然后问"这个 agent 有没有路由器"，
//! 最后才问"这台路由器转不转这一对协议"（[`super::router`]）——不转就拒，不许诺。

use serde::Serialize;

use crate::app_config::AppSpec;

use super::model::Wire;

/// 不可指派 / 需路由的理由码（今天五个）。FR-4 要求：每个理由码同时有 i18n key 与测试。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Reason {
    /// 官方订阅登录卡：没有 base_url / api_key 可池化，只能留在 Auth Center
    OfficialNotPoolable,
    /// 协议不匹配，而这个 agent 没有本地路由器可以改写
    ProtocolUnsupportedNoRouter,
    /// 协议不匹配，走本地路由器改写
    ProtocolViaRouter,
    /// 这个 agent 有路由器，但路由器不转这一对协议（例如 gemini 客户端接 anthropic
    /// 上游——`GeminiAdapter` 没有转换器）。和
    /// [`Reason::ProtocolUnsupportedNoRouter`] 的区别是给界面看的：那一种是"这个 agent
    /// 没开路由"，这一种是"开了也不会好"，文案与引导动作完全不同。
    RouterCannotConvert,
    /// 该 agent 的能力未登记（新增 agent 忘了登记，或上游加了新协议）——停下，不猜
    CapabilityUnknown,
}

impl Reason {
    /// 判定表里的理由码原文，前端与测试都用它比对。
    pub fn code(self) -> &'static str {
        match self {
            Reason::OfficialNotPoolable => "OFFICIAL_NOT_POOLABLE",
            Reason::ProtocolUnsupportedNoRouter => "PROTOCOL_UNSUPPORTED_NO_ROUTER",
            Reason::ProtocolViaRouter => "PROTOCOL_VIA_ROUTER",
            Reason::RouterCannotConvert => "ROUTER_CANNOT_CONVERT",
            Reason::CapabilityUnknown => "CAPABILITY_UNKNOWN",
        }
    }

    /// 自有 i18n bundle 里的 key（T-34）。走 `pool.*` 命名空间，不塞进上游八份 locale（I-5）。
    pub fn i18n_key(self) -> &'static str {
        match self {
            Reason::OfficialNotPoolable => "pool.reason.officialNotPoolable",
            Reason::ProtocolUnsupportedNoRouter => "pool.reason.noRouter",
            Reason::ProtocolViaRouter => "pool.reason.viaRouter",
            Reason::RouterCannotConvert => "pool.reason.routerCannotConvert",
            Reason::CapabilityUnknown => "pool.reason.capabilityUnknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// 直连：把连接字段原样写进该 agent 的配置即可
    Direct,
    /// 经本地路由器：配置写路由器地址，由路由器改写协议
    Routed,
    /// 不可指派
    Blocked,
}

/// 判定结果。`Direct` 没有理由码（规格里那一行写的是 `—`），
/// 其余三种都带，UI 的 tooltip 与 `🔒` 悬浮文案直接用它。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
}

impl Decision {
    pub fn can_assign(self) -> bool {
        matches!(self.outcome, Outcome::Direct | Outcome::Routed)
    }
}

/// 池条目的种类。官方卡**不会**出现在 `provider_pool` 表里，但右栏要把它们画成
/// `🔒` 行，所以让它们走同一个判定函数——理由码只有一处产生，UI 不需要第二套分支。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Shared,
    OfficialSignIn,
}

/// 规格里的那三个参数（§4.4）。官方卡的规则在 [`decide_entry`] 上叠一层。
pub fn decide(app: &AppSpec, pool_wire: Wire, app_native: &[Wire]) -> Decision {
    if app_native.contains(&pool_wire) {
        return Decision {
            outcome: Outcome::Direct,
            reason: None,
        };
    }
    if !app.route_mode {
        return Decision {
            outcome: Outcome::Blocked,
            reason: Some(Reason::ProtocolUnsupportedNoRouter),
        };
    }
    // 有路由器 ≠ 这一对协议转得动。`route_mode` 是 agent 级的位，转换是协议对级的
    // 事实（gemini 三个 agent 里唯一一位为 true、却一个都不转的那个）。
    // 少这一问，右栏就会对 gemini 说"等路由器"，而那个路由器永远不会来。
    if !super::router::is_routable(app.id, pool_wire) {
        return Decision {
            outcome: Outcome::Blocked,
            reason: Some(Reason::RouterCannotConvert),
        };
    }
    Decision {
        outcome: Outcome::Routed,
        reason: Some(Reason::ProtocolViaRouter),
    }
}

/// 某个 agent 原生说哪些协议。
///
/// 返回 `None` 表示**未登记**——调用方必须按 [`Reason::CapabilityUnknown`] 拒绝，
/// 不能因为"多半能用"就放过。每条已登记项都给出仓库内的证据行；没有证据的一律留空。
///
/// | agent | 原生协议 | 证据 |
/// | --- | --- | --- |
/// | `claude` | anthropic | 上游写 `ANTHROPIC_BASE_URL` / `ANTHROPIC_AUTH_TOKEN`（[provider.rs:995](../provider.rs)） |
/// | `claude-desktop` | anthropic | 直连模式只接受原生 Anthropic Messages（`claude_desktop_config.rs:474`）；其他三种走 Desktop 自己的本地路由，不归池的路由表 |
/// | `codex` | openai_responses | 上游生成的 `config.toml` 写死 `wire_api = "responses"`（[provider.rs:1057](../provider.rs)） |
/// | `gemini` | gemini_native | 上游写 `GOOGLE_GEMINI_BASE_URL` / `GEMINI_API_KEY`（[provider.rs:1097](../provider.rs)） |
/// | `grokbuild` | openai_responses | 模型表只写 `api_backend = "responses"`（`src/utils/grokBuildConfig.ts:4`） |
/// | `agy` | gemini_native / openai_chat | 网关 `wireProtocol` 只有 `genai` 与 `openai`（`live/project/agy.rs:26-27`） |
/// | `opencode` | 全部四种 | `@ai-sdk/openai`（responses）/ `openai-compatible`（chat）/ `anthropic` / `google`（`opencodeProviderPresets.ts:23-29`） |
/// | `openclaw` | 全部四种 | `api` 枚举 `openai-completions` / `openai-responses` / `anthropic-messages` / `google-generative-ai`（`openclawProviderPresets.ts:132-135`） |
/// | `hermes` | anthropic / openai_chat / openai_responses | 上游 `api_mode` 枚举 `chat_completions` / `anthropic_messages` / `codex_responses`（[hermesProviderPresets.ts:57](../../../src/config/hermesProviderPresets.ts#L57)）；`bedrock_converse` 没有对应的池协议 |
/// | `pi` | 全部四种 | `api` 枚举含 `anthropic-messages` / `openai-completions` / `openai-responses` / `google-generative-ai`（`piProviderPresets.ts`） |
/// | `mcode` | anthropic / openai_chat / openai_responses | `MCODE_API_FORMATS` 只列这三种（`mcodeProviderPresets.ts:11-15`） |
/// | `kimi` | 全部四种 | `type` 枚举 `openai` / `openai_responses` / `anthropic` / `google-genai`（`kimiProviderPresets.ts:97-102`） |
/// | `dsh` | anthropic / openai_chat / openai_responses | `api` 只认这三种（`dsh_config.rs:786-789`） |
/// | `omp` | 全部四种 | `APIS` 含这四种（`omp_config.rs:304` 起） |
/// | `copilot` | anthropic / openai_chat / openai_responses | `type` `anthropic` 或 `openai` + `wireApi` `completions` / `responses`（`copilotProviderPresets.ts:57-68`） |
/// | `workbuddy` | openai_chat | 只走 OpenAI Chat Completions，`url` 是完整的 `/chat/completions` 地址（`workbuddyProviderPresets.ts:156-163`） |
/// | `codebuddy` | openai_chat | 只写 OpenAI Chat Completions 的完整 URL（`codebuddyProviderPresets.ts:9-13`） |
/// | `zcode` | anthropic / openai_chat / openai_responses | `kind` `anthropic` / `openai-compatible`（chat）/ `openai`（responses）（`zcode_config.rs:554-562`） |
/// | `qoder` | anthropic / openai_chat / openai_responses | `protocol` 枚举 `openai` / `openai-responses` / `anthropic`（`qoderProviderPresets.ts:33-37`） |
///
/// 19 家已全部登记（D-20）。**没有**路由器的那几家（`route_mode = false`）只接受上表里的协议；
/// 有路由器位但不在 `router::routable_wires` 登记表里的（claude-desktop / grokbuild / agy）
/// 非原生协议一律 `Blocked / ROUTER_CANNOT_CONVERT`——不向用户许诺一个不会来的路由器。
///
/// 新加第 20 个 agent 时仍然先拒后补：`native_wires` 返回 `None` 就会 `CAPABILITY_UNKNOWN`，
/// `tests::every_agent_is_either_declared_or_explicitly_unregistered` 逼着人来做决定。
pub fn native_wires(app_id: &str) -> Option<&'static [Wire]> {
    const ALL_FOUR: &[Wire] = &[
        Wire::Anthropic,
        Wire::OpenAiChat,
        Wire::OpenAiResponses,
        Wire::GeminiNative,
    ];
    const THREE_NO_GEMINI: &[Wire] = &[Wire::Anthropic, Wire::OpenAiChat, Wire::OpenAiResponses];
    match app_id {
        "claude" => Some(&[Wire::Anthropic]),
        "claude-desktop" => Some(&[Wire::Anthropic]),
        "codex" => Some(&[Wire::OpenAiResponses]),
        "gemini" => Some(&[Wire::GeminiNative]),
        "grokbuild" => Some(&[Wire::OpenAiResponses]),
        "agy" => Some(&[Wire::GeminiNative, Wire::OpenAiChat]),
        "opencode" | "openclaw" | "pi" | "kimi" | "omp" => Some(ALL_FOUR),
        "hermes" => Some(THREE_NO_GEMINI),
        "mcode" | "dsh" | "copilot" | "zcode" | "qoder" => Some(THREE_NO_GEMINI),
        "workbuddy" | "codebuddy" => Some(&[Wire::OpenAiChat]),
        _ => None,
    }
}

/// 完整判定：官方卡 → 未登记能力 → 协议判定。
pub fn decide_entry(kind: EntryKind, app: &AppSpec, entry_wire: Wire) -> Decision {
    if kind == EntryKind::OfficialSignIn {
        return Decision {
            outcome: Outcome::Blocked,
            reason: Some(Reason::OfficialNotPoolable),
        };
    }
    match native_wires(app.id) {
        None => Decision {
            outcome: Outcome::Blocked,
            reason: Some(Reason::CapabilityUnknown),
        },
        Some(native) => decide(app, entry_wire, native),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::AppType;

    const ANTHROPIC_ONLY: &[Wire] = &[Wire::Anthropic];
    const RESPONSES_ONLY: &[Wire] = &[Wire::OpenAiResponses];

    fn spec(app: AppType) -> AppSpec {
        app.spec()
    }

    /// 判定表逐行覆盖（表驱动，FR-3 要求）。
    #[test]
    fn decision_table_matches_spec() {
        let route_on = spec(AppType::Claude); // additive=false, route_mode=true
        let route_off = spec(AppType::ClaudeDesktop); // route_mode=true，见下表注释
        assert!(route_on.route_mode && route_off.route_mode);

        // 行 2：协议匹配 → Direct，且不带理由码
        assert_eq!(
            decide(&route_on, Wire::Anthropic, ANTHROPIC_ONLY),
            Decision {
                outcome: Outcome::Direct,
                reason: None
            }
        );

        // 行 4：协议不匹配 + 有路由器 → Routed / PROTOCOL_VIA_ROUTER
        assert_eq!(
            decide(&route_on, Wire::OpenAiChat, ANTHROPIC_ONLY),
            Decision {
                outcome: Outcome::Routed,
                reason: Some(Reason::ProtocolViaRouter)
            }
        );

        // 行 3：协议不匹配 + 无路由器 → Blocked / PROTOCOL_UNSUPPORTED_NO_ROUTER
        let no_router = AppSpec {
            id: "hypothetical",
            additive: false,
            local_proxy: false,
            route_mode: false,
            stack: false,
        };
        assert_eq!(
            decide(&no_router, Wire::OpenAiChat, ANTHROPIC_ONLY),
            Decision {
                outcome: Outcome::Blocked,
                reason: Some(Reason::ProtocolUnsupportedNoRouter)
            }
        );

        // 空 native（未登记）不能被判成 Direct
        assert_ne!(
            decide(&route_on, Wire::Anthropic, &[]).outcome,
            Outcome::Direct
        );
    }

    /// 短路顺序：协议匹配优先于"有没有路由器"。
    #[test]
    fn direct_wins_over_router_check() {
        let no_router = AppSpec {
            id: "hypothetical",
            additive: true,
            local_proxy: false,
            route_mode: false,
            stack: false,
        };
        assert_eq!(
            decide(&no_router, Wire::Anthropic, ANTHROPIC_ONLY).outcome,
            Outcome::Direct
        );
    }

    /// 有路由器 ≠ 这一对转得动。这是 T-25 查上游路由器时读出来的：三个登记 agent 的
    /// `route_mode` 都是 `true`，但 `GeminiAdapter` 没有转换器，所以 gemini 那一格
    /// 从前会被判成 `Routed`——右栏会画成"等路由器"，而那个路由器永远不来。
    #[test]
    fn a_router_that_cannot_convert_this_pair_is_blocked_not_routed() {
        let gemini = spec(AppType::Gemini);
        assert!(
            gemini.route_mode,
            "这个测试的前提：gemini 的路由模式位是 true"
        );
        for wire in [Wire::Anthropic, Wire::OpenAiChat, Wire::OpenAiResponses] {
            let d = decide_entry(EntryKind::Shared, &gemini, wire);
            assert_eq!(d.outcome, Outcome::Blocked, "gemini + {wire:?}");
            assert_eq!(d.reason, Some(Reason::RouterCannotConvert));
            assert!(!d.can_assign());
        }
        // 同一个判定函数在能转的那两格上照旧给 Routed（证明不是一刀切拒掉路由）。
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Codex), Wire::Anthropic).reason,
            Some(Reason::ProtocolViaRouter)
        );
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Claude), Wire::OpenAiChat).reason,
            Some(Reason::ProtocolViaRouter)
        );
        // codex ← gemini 上游：路由器的枚举里没有这一格。
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Codex), Wire::GeminiNative).reason,
            Some(Reason::RouterCannotConvert)
        );
    }

    #[test]
    fn official_card_is_blocked_before_any_protocol_math() {
        let d = decide_entry(
            EntryKind::OfficialSignIn,
            &spec(AppType::Claude),
            Wire::Anthropic,
        );
        assert_eq!(d.outcome, Outcome::Blocked);
        assert_eq!(d.reason, Some(Reason::OfficialNotPoolable));
        assert!(!d.can_assign());
    }

    #[test]
    fn unregistered_agent_is_refused_not_guessed() {
        // 上游明天加的第 20 个 agent 还没登记 → 必须 CAPABILITY_UNKNOWN（不猜）
        let unknown = AppSpec {
            id: "hypothetical",
            additive: true,
            local_proxy: false,
            route_mode: false,
            stack: false,
        };
        let d = decide_entry(EntryKind::Shared, &unknown, Wire::Anthropic);
        assert_eq!(d.reason, Some(Reason::CapabilityUnknown));
        assert!(!d.can_assign());
    }

    #[test]
    fn registered_agents_decide_by_protocol() {
        // claude 说 anthropic：同协议直连，openai_chat 走路由
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Claude), Wire::Anthropic).outcome,
            Outcome::Direct
        );
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Claude), Wire::OpenAiChat).outcome,
            Outcome::Routed
        );
        // codex 说 responses：anthropic 条目要经路由
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Codex), Wire::Anthropic).outcome,
            Outcome::Routed
        );
        assert_eq!(
            decide_entry(
                EntryKind::Shared,
                &spec(AppType::Codex),
                Wire::OpenAiResponses
            )
            .outcome,
            Outcome::Direct
        );
    }

    /// 完整性守卫：19 个 agent 每一个都必须是"已登记"或"显式未登记"，
    /// 上游加第 20 个时这个测试会红，逼着人来做一个决定。
    #[test]
    fn every_agent_is_either_declared_or_explicitly_unregistered() {
        // 尚未核实的 agent：留空即是"我知道它没登记"的书面记录。D-20 之后 19 家全部登记。
        const UNREGISTERED: &[&str] = &[];

        let mut declared = 0;
        for app in AppType::ALL {
            let s = app.spec();
            match native_wires(s.id) {
                Some(wires) => {
                    declared += 1;
                    assert!(!wires.is_empty(), "{} declares an empty wire set", s.id);
                    assert!(
                        !UNREGISTERED.contains(&s.id),
                        "{} is both declared and listed unregistered",
                        s.id
                    );
                }
                None => assert!(
                    UNREGISTERED.contains(&s.id),
                    "{} is neither declared nor listed as unregistered",
                    s.id
                ),
            }
        }
        assert_eq!(declared, 19, "19 家都已登记（D-20）");
        assert_eq!(UNREGISTERED.len() + declared, AppType::ALL.len());
    }

    /// 只有 OpenAI Chat 的两家（WorkBuddy / CodeBuddy）接 anthropic 上游是拒，不是猜。
    #[test]
    fn chat_only_agents_refuse_anthropic_entries() {
        for app in [AppType::WorkBuddy, AppType::Codebuddy] {
            let d = decide_entry(EntryKind::Shared, &app.spec(), Wire::Anthropic);
            assert_eq!(d.outcome, Outcome::Blocked, "{:?} + anthropic", app);
            assert_eq!(d.reason, Some(Reason::ProtocolUnsupportedNoRouter));
            assert_eq!(
                decide_entry(EntryKind::Shared, &app.spec(), Wire::OpenAiChat).outcome,
                Outcome::Direct
            );
        }
    }

    /// 累加式家族按各自的协议表直连：Pi / OpenCode / OpenClaw / Kimi / Omp 四种都收，
    /// Mcode / Dsh / Copilot / ZCode / Qoder 不收 gemini_native。
    #[test]
    fn additive_families_accept_exactly_their_own_wires() {
        for app in [
            AppType::OpenCode,
            AppType::OpenClaw,
            AppType::Pi,
            AppType::Kimi,
            AppType::Omp,
        ] {
            for wire in [
                Wire::Anthropic,
                Wire::OpenAiChat,
                Wire::OpenAiResponses,
                Wire::GeminiNative,
            ] {
                assert_eq!(
                    decide_entry(EntryKind::Shared, &app.spec(), wire).outcome,
                    Outcome::Direct,
                    "{:?} + {wire:?}",
                    app
                );
            }
        }
        for app in [
            AppType::Mcode,
            AppType::Dsh,
            AppType::Copilot,
            AppType::ZCode,
            AppType::Qoder,
        ] {
            let d = decide_entry(EntryKind::Shared, &app.spec(), Wire::GeminiNative);
            assert_eq!(d.outcome, Outcome::Blocked, "{:?} + gemini_native", app);
            assert_eq!(d.reason, Some(Reason::ProtocolUnsupportedNoRouter));
            for wire in [Wire::Anthropic, Wire::OpenAiChat, Wire::OpenAiResponses] {
                assert_eq!(
                    decide_entry(EntryKind::Shared, &app.spec(), wire).outcome,
                    Outcome::Direct,
                    "{:?} + {wire:?}",
                    app
                );
            }
        }
    }

    /// Agy 的网关只有 genai / openai 两种协议；Claude Desktop 与 Grok Build 没有登记在池的
    /// 路由器表里，所以非原生协议是 RouterCannotConvert，不是 Routed。
    #[test]
    fn routed_slots_that_are_not_in_the_router_table_are_blocked() {
        for (app, native, other) in [
            (AppType::Agy, Wire::GeminiNative, Wire::Anthropic),
            (AppType::ClaudeDesktop, Wire::Anthropic, Wire::OpenAiChat),
            (AppType::GrokBuild, Wire::OpenAiResponses, Wire::Anthropic),
        ] {
            assert_eq!(
                decide_entry(EntryKind::Shared, &app.spec(), native).outcome,
                Outcome::Direct,
                "{app:?} native"
            );
            let d = decide_entry(EntryKind::Shared, &app.spec(), other);
            assert_eq!(d.outcome, Outcome::Blocked, "{app:?} + {other:?}");
            assert_eq!(d.reason, Some(Reason::RouterCannotConvert));
        }
        assert_eq!(
            decide_entry(EntryKind::Shared, &spec(AppType::Agy), Wire::OpenAiChat).outcome,
            Outcome::Direct
        );
    }

    /// Hermes 按自己的 `api_mode` 说三种协议，三种都直连；gemini_native 不在它的枚举里。
    #[test]
    fn hermes_declares_three_wires_and_not_gemini() {
        for wire in [Wire::Anthropic, Wire::OpenAiChat, Wire::OpenAiResponses] {
            let d = decide_entry(EntryKind::Shared, &spec(AppType::Hermes), wire);
            assert_eq!(d.outcome, Outcome::Direct, "hermes + {wire:?}");
            assert!(d.can_assign());
        }
        let d = decide_entry(
            EntryKind::Shared,
            &spec(AppType::Hermes),
            Wire::GeminiNative,
        );
        assert_eq!(d.outcome, Outcome::Blocked);
        assert!(!d.can_assign());
    }

    #[test]
    fn every_reason_code_has_a_distinct_code_and_i18n_key() {
        let all = [
            Reason::OfficialNotPoolable,
            Reason::ProtocolUnsupportedNoRouter,
            Reason::ProtocolViaRouter,
            Reason::RouterCannotConvert,
            Reason::CapabilityUnknown,
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                if i != j {
                    assert_ne!(a.code(), b.code());
                    assert_ne!(a.i18n_key(), b.i18n_key());
                }
            }
            assert!(a.i18n_key().starts_with("pool.reason."));
        }
        assert_eq!(
            Reason::ProtocolViaRouter.code(),
            "PROTOCOL_VIA_ROUTER",
            "reason codes are part of the UI contract"
        );
    }

    /// codex 只登记 responses 一种；将来要加 chat 时这个测试会提醒改证据表。
    #[test]
    fn codex_declares_responses_only() {
        assert_eq!(native_wires("codex"), Some(RESPONSES_ONLY));
    }
}
