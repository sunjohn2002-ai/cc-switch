//! 指派生效路径（DEV-PLAN §4.10 / FR-11 / I-3）。
//!
//! "实时生效"必须拆开说，否则承诺无法兑现。三层：
//!
//! | 层 | 内容 | 谁保证 |
//! | --- | --- | --- |
//! | L1 | `providers` 表里的投影行 | 本模块，同一事务内全部指派行一起更新 |
//! | L2 | 该 agent 的生效配置文件 | 同一次保存内，**且仅当**该条目是这个 agent 的当前项 |
//! | L3 | 已经在跑的 agent 进程 | **不保证**（上游自己都在横幅里承认探测不到运行中的进程） |
//!
//! L2 只调用一次既有的 `ProviderService::sync_current_to_live`——那是仓库里唯一
//! 被认可的生效文件写入路径（它自带写锁与写前意图日志）。本模块**不自己写文件**（I-3）。
//!
//! 漂移的行一律跳过而不是覆盖：用户手改过的内容比"让池的值生效"优先级更高（§4.3）。

use serde::Serialize;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::ProviderService;
use crate::store::AppState;

use super::dao;
use super::decide::{decide_entry, EntryKind, Outcome, Reason};
use super::model::{Assignment, PoolEntry};
use super::project::{check_drift, project, Drift, Projected};

/// 逐 agent 结局。四态不是"成/败"两态——用户的下一个问题永远是"我改了为什么没变"。
///
/// DEV-PLAN §4.10 给的是四个结局（成/等/跳/败）。实现时补了两个**写之前**就被拒的
/// 状态：`NeedsRouter` 与 `Blocked`。把它们塞进 `SkippedDrift` 会撒谎——那个状态的意思是
/// "你没有被覆盖，因为你的手改更值钱"，而这两种情形根本没碰到过任何行。判定表
/// （[`super::decide::Outcome`]）本来就是 Direct / Routed / Blocked 三岔，报告如实镜像它。
///
/// **T-25b 之后 `NeedsRouter` 的意思变了**（§13.27）：路由投影落地了，那一行会真的写出来，
/// 所以这个状态现在说的是"行写好了，但它要经本地路由器才生效"，不再是"什么都没写"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ApplyState {
    /// 已写入该 agent 的生效文件（L2 完成）
    AppliedLive,
    /// 库里已更新，切换到时才写生效文件（L1 完成）
    WaitsUntilSwitch,
    /// 被漂移挡住，未覆盖手改内容
    SkippedDrift,
    /// **行写好了，但它要经本地路由器才生效**（协议不匹配、路由器转得动）。
    ///
    /// 这一状态原来是说"路由投影还没实现、什么都没写"。T-25b 落地之后，路由投影
    /// 会写出那一行（带 `meta.apiFormat`），所以它不再是"写之前就被拒"——它说的是
    /// 那一行的**用法**：库里有了，但它不是直连卡，要经本地路由。
    NeedsRouter,
    /// 判定表判定不可指派（官方卡 / 无路由器 / 能力未登记），什么都没写
    Blocked,
    /// 失败，带原因
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    pub app_id: String,
    pub state: ApplyState,
    /// 机器可读的理由码（[`Reason::code`] 或本模块的 [`reason`] 常量）。
    /// 前端按它取自己那份文案（T-34 的自有 bundle），不翻译 `detail`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    /// 人读的兜底文本，供日志与"复制详情"用。语言不保证跟随 UI 语言，
    /// 所以界面永远优先用 [`ApplyOutcome::reason`] 渲染。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// 本模块自己产生的理由码（判定表之外的三种）。
pub mod reason {
    /// 行存在且内容与我们上次写的不同 → 有人手改过
    pub const DRIFT: &str = "DRIFT";
    /// 同 id 的行不是池创建的 → 不碰
    pub const FOREIGN_ROW: &str = "FOREIGN_ROW";
    /// 接线指向一个今天已经不存在的 agent id
    pub const UNKNOWN_AGENT: &str = "UNKNOWN_AGENT";
    /// 投影或写库这一趟本身失败（原因文本里有原始错误）
    pub const APPLY_FAILED: &str = "APPLY_FAILED";
    /// 收回时这个 agent 的生效文件没能同步
    pub const LIVE_SYNC_FAILED: &str = "LIVE_SYNC_FAILED";
    /// 收回 Kimi 时，这条正是 config.toml 里 `default_model` 所属的那家，而 Kimi 里
    /// 没有别家可以接过去（详见 [`yield_kimi_default`]）
    pub const KIMI_DEFAULT_IN_USE: &str = "KIMI_DEFAULT_IN_USE";
}

impl ApplyOutcome {
    fn waiting(app_id: &str) -> Self {
        Self {
            app_id: app_id.to_string(),
            state: ApplyState::WaitsUntilSwitch,
            reason: None,
            detail: None,
        }
    }
    fn skipped(app_id: &str, code: &'static str, why: impl Into<String>) -> Self {
        Self {
            app_id: app_id.to_string(),
            state: ApplyState::SkippedDrift,
            reason: Some(code),
            detail: Some(why.into()),
        }
    }
    fn refused(
        app_id: &str,
        state: ApplyState,
        code: &'static str,
        why: impl Into<String>,
    ) -> Self {
        Self {
            app_id: app_id.to_string(),
            state,
            reason: Some(code),
            detail: Some(why.into()),
        }
    }
    fn failed(app_id: &str, code: &'static str, why: impl ToString) -> Self {
        Self {
            app_id: app_id.to_string(),
            state: ApplyState::Failed,
            reason: Some(code),
            detail: Some(why.to_string()),
        }
    }
}

/// 一次写侧操作的完整结果。前端画的就是这个（T-36）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FanoutReport {
    pub entry: PoolEntry,
    pub outcomes: Vec<ApplyOutcome>,
}

pub(super) fn app_by_id(app_id: &str) -> Option<AppType> {
    AppType::ALL.into_iter().find(|a| a.spec().id == app_id)
}

/// **L1**：把条目投影进所有已指派 agent 的 `providers` 行。只写库，一个文件都不碰。
///
/// 返回的第二项是"这些 agent 里哪些把它当当前项"——即 L2 的候选名单。L2 由
/// [`apply_entry_with_live`] 处理；只想改库的调用方（比如导入路径）直接用这个函数。
pub fn apply_entry_to_assigned_db(
    db: &Database,
    entry: &PoolEntry,
) -> Result<(FanoutReport, Vec<String>), AppError> {
    let assignments = {
        let conn = crate::database::lock_conn!(db.conn);
        dao::assignments_for_entry(&conn, &entry.id)?
    };

    let mut outcomes = Vec::with_capacity(assignments.len());
    let mut current_agents = Vec::new();

    for asn in assignments {
        match apply_one(db, entry, &asn) {
            Ok(OneOutcome::Written { is_current, routed }) => {
                outcomes.push(written_outcome(&asn.app_id, routed));
                if is_current {
                    current_agents.push(asn.app_id.clone());
                }
            }
            Ok(OneOutcome::Skipped(code, why)) => {
                outcomes.push(ApplyOutcome::skipped(&asn.app_id, code, why))
            }
            Ok(OneOutcome::Refused(state, code, why)) => {
                outcomes.push(ApplyOutcome::refused(&asn.app_id, state, code, why))
            }
            Ok(OneOutcome::Failed(code, why)) => {
                outcomes.push(ApplyOutcome::failed(&asn.app_id, code, why))
            }
            Err(err) => outcomes.push(ApplyOutcome::failed(&asn.app_id, reason::APPLY_FAILED, err)),
        }
    }

    Ok((
        FanoutReport {
            entry: entry.clone(),
            outcomes,
        },
        current_agents,
    ))
}

enum OneOutcome {
    Written {
        is_current: bool,
        /// 这一行是**路由投影**出来的：库里那一行描述的是真上游，协议要靠本地
        /// 路由器改写。它已经写好了，但要经路由器才生效（§13.12：接管路由指针
        /// 要一次显式点击，所以这里只报事实，不替用户接管）。
        routed: bool,
    },
    /// 漂移挡住：行存在，且内容不是我们上次写出去的（被人手改过 / 不是池创建的行）
    Skipped(&'static str, String),
    /// 判定表在写之前就拒了（不可指派）：一个字节都没碰
    Refused(ApplyState, &'static str, String),
    /// 数据本身有问题（接线指向不存在的 agent）
    Failed(&'static str, String),
}

/// 这一行此刻是不是该 agent 的当前项。
///
/// **不用 `db.get_current_provider`**：那是 `read_cache` 的 `get_or_load`
/// （[providers.rs:336](../database/dao/providers.rs)），值可能来自本次保存之前，
/// 而缓存失效时机由上游掌握，不是我们能假设的。直接读刚写的那一行的 `is_current`
/// 才是权威——那一列本来就是这一行的属性（[providers.rs:571](../database/dao/providers.rs)
/// 的 `set_current_provider` 就是 UPDATE 这一列）。
fn row_is_current(db: &Database, app: &AppType, provider_id: &str) -> Result<bool, AppError> {
    let conn = crate::database::lock_conn!(db.conn);
    let current: i64 = conn
        .query_row(
            "SELECT is_current FROM providers WHERE id = ?1 AND app_type = ?2",
            rusqlite::params![provider_id, app],
            |row| row.get(0),
        )
        .map_err(|e| AppError::Database(format!("current flag read failed: {e}")))?;
    Ok(current != 0)
}

fn apply_one(db: &Database, entry: &PoolEntry, asn: &Assignment) -> Result<OneOutcome, AppError> {
    let Some(app) = app_by_id(&asn.app_id) else {
        return Ok(OneOutcome::Failed(
            reason::UNKNOWN_AGENT,
            format!("接线指向今天已经不存在的 agent '{}'", asn.app_id),
        ));
    };
    let spec = app.spec();

    // 判定与投影各拒一次：判定管"能不能"，投影管"怎么写"。两者都通过才写。
    let decision = decide_entry(EntryKind::Shared, &spec, entry.wire);
    match decision.outcome {
        Outcome::Direct => {}
        Outcome::Routed => {
            // 路由投影（T-25b）：这一行描述的是**真上游**，`meta.apiFormat` 记下它的
            // 上游协议（`project::routed_meta`）。协议由本地路由器改写，路由器地址是
            // 设备本地状态，不进这一行——所以这一行在中栏里是一张普通的卡。
            // 真正生效还要用户把它接入本地路由：接管路由指针要一次显式点击（§13.12）。
        }
        Outcome::Blocked => {
            let code = decision
                .reason
                .map(Reason::code)
                .unwrap_or(Reason::CapabilityUnknown.code());
            // 接线说的是"这个 agent 持有这条"。判定说它接不了，它就没被持有——
            // 留着那行接线就是一句谎话（界面会画成"已指派"，读路径还会把它当成
            // "副本没了"）。所以被拒的这一对，连接线也不留。
            drop_wiring(db, &entry.id, &asn.app_id);
            return Ok(OneOutcome::Refused(
                ApplyState::Blocked,
                code,
                format!("不可指派（{code}）——本 agent 未被改动"),
            ));
        }
    }

    let existing = db.read_provider(&app, &entry.id)?.and_then(|r| r.ok());
    if let Some(row) = existing.as_ref() {
        match check_drift(asn.projected_hash.as_deref(), row) {
            Drift::Safe => {}
            Drift::Drifted => {
                return Ok(OneOutcome::Skipped(
                    reason::DRIFT,
                    "这个 agent 上的副本被人手改过，池不会覆盖它".to_string(),
                ))
            }
            Drift::UnknownOrigin => {
                return Ok(OneOutcome::Skipped(
                    reason::FOREIGN_ROW,
                    "同一个 id 上已经有一行不是池创建的，不动它".to_string(),
                ))
            }
        }
    }

    let Projected {
        provider,
        fingerprint,
    } = project(entry, asn, &app, decision.outcome)?;

    db.save_provider(&app, &provider)?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        dao::set_projected_hash(&conn, &entry.id, &asn.app_id, &fingerprint)?;
    }

    let is_current = row_is_current(db, &app, &provider.id)?;
    // 累加式应用（Hermes）没有"当前项"：它的生效文件里列着全部供应商，所以每次投影
    // 都算"已经写到 live"（和上游 `ProviderService::add` 对上累加式应用的写法一致）。
    let is_current = is_current || spec.additive;

    Ok(OneOutcome::Written {
        is_current,
        routed: decision.outcome == Outcome::Routed,
    })
}

/// **L1 + L2**：先改库，再对被标记为"当前项"的 agent 调用一次既有同步函数。
///
/// `sync_current_to_live` 是整个应用的重同步入口（它自己遍历所有 agent，自带写锁），
/// 所以这里**只调一次**，不是每个 agent 调一次。失败时不谎报：那些 agent 停在
/// `WaitsUntilSwitch`，并带上错误文本。
pub fn apply_entry_with_live(
    state: &AppState,
    entry: &PoolEntry,
) -> Result<FanoutReport, AppError> {
    let (mut report, current_agents) = apply_entry_to_assigned_db(&state.db, entry)?;
    if !current_agents.is_empty() {
        promote_to_live(state, &entry.id, &mut report.outcomes, &current_agents);
    }
    Ok(report)
}

/// 这些累加式应用的 live 写入**不走** `sync_current_to_live`：上游那条总同步刻意跳过它们
/// （`services/provider/live.rs:1057`），因为它们各自经自己的服务/文件函数写 live
/// （Pi / Omp / Qoder / Copilot 是服务，其余是带校验的 config 函数）。WorkBuddy 虽在总同步
/// 里，但总同步只刷新"当前版本 models.json 里已有的卡"，新卡要自己写一次。
fn writes_live_directly(app_id: &str) -> bool {
    matches!(
        app_id,
        "pi" | "mcode" | "kimi" | "dsh" | "omp" | "codebuddy" | "copilot" | "qoder" | "workbuddy"
    )
}

/// 把刚刚投进行里的供应商写进该 agent 的生效文件（L2，直写的那几家）。
///
/// 只调仓库里已有的写入函数（I-3）：服务封装优先（`add_to_live_config` / 各 config 的
/// `set_provider` / `change_and_commit`），不自己拼文件。行必须在 `providers` 里
/// （调用方刚 `apply_one` 写完）。
fn write_live_direct(state: &AppState, app: &AppType, pool_id: &str) -> Result<(), AppError> {
    let provider = state
        .db
        .get_provider_by_id(pool_id, app)?
        .ok_or_else(|| AppError::Message(format!("供应商 {pool_id} 不存在")))?;
    let id = provider.id.clone();
    match app {
        AppType::Pi => {
            // 已经是同一份时 `replace_pi_provider_if_present` 返回 Some（幂等）；
            // 不在文件里时返回 None，再插入。
            if crate::pi_config::replace_pi_provider_if_present(&id, &provider.settings_config)?
                .is_none()
            {
                crate::pi_config::insert_pi_provider(&id, &provider.settings_config)?;
            }
            Ok(())
        }
        AppType::Omp => {
            let change = if crate::omp_config::get_providers()?.contains_key(&id) {
                crate::omp_config::Change::ReplaceIfPresent
            } else {
                crate::omp_config::Change::Insert
            };
            crate::omp_config::change_and_commit(
                &id,
                Some(&provider.settings_config),
                change,
                |_| Ok(()),
            )
        }
        AppType::Kimi => crate::kimi_config::set_provider(&id, provider.settings_config.clone()),
        AppType::Dsh => crate::dsh_config::set_provider(&id, provider.settings_config.clone()),
        AppType::Mcode => crate::mcode_config::set_provider(&id, provider.settings_config.clone()),
        AppType::Codebuddy => {
            crate::codebuddy_config::set_provider(&id, provider.settings_config.clone())
        }
        AppType::WorkBuddy => crate::workbuddy_config::set_provider(&id, &provider.settings_config),
        AppType::Copilot => {
            if crate::copilot_config::provider_key_exists(&id)? {
                crate::copilot_config::save_and_commit(
                    &id,
                    Some(&provider.settings_config),
                    false,
                    || Ok(()),
                )
            } else {
                crate::copilot_config::add_and_commit(&id, &provider.settings_config, || Ok(()))
            }
        }
        AppType::Qoder => {
            let edition = crate::qoder_config::current_edition();
            if crate::qoder_models::providers(edition)?.contains_key(&id) {
                // 已在文件里：直接换这一家的条目。不走 `add_to_live`——那条路遇到已存在的
                // 原生条目会把旧配置写回库里，盖掉我们刚投影的行。
                let config = provider.settings_config.clone();
                crate::qoder_models::change_and_commit(
                    edition,
                    |document| crate::qoder_models::put_provider_in(document, &id, config),
                    || Ok(()),
                )
            } else {
                ProviderService::add_to_live_config(state, AppType::Qoder, &id)
            }
        }
        _ => Err(AppError::Message(format!(
            "{} 不走直写 live 的路",
            app.as_str()
        ))),
    }
}

/// 把 L2 的结果写回报告。
///
/// 两种出口：上游的 `sync_current_to_live`（这一趟只调一次，覆盖切换式应用与 OpenCode /
/// OpenClaw / Hermes / ZCode 这些总同步里管的累加式应用）与 [`writes_live_directly`] 的
/// 那几家（逐家调自己的写函数）。前者成功则它管的候选一起升；失败就一起留在
/// `waitsUntilSwitch` 并带理由码。后者逐家判，互不连坐。
fn promote_to_live(
    state: &AppState,
    pool_id: &str,
    outcomes: &mut [ApplyOutcome],
    current_agents: &[String],
) {
    let (direct, shared): (Vec<&String>, Vec<&String>) = current_agents
        .iter()
        .partition(|app_id| writes_live_directly(app_id));

    if !shared.is_empty() {
        match ProviderService::sync_current_to_live(state) {
            Ok(()) => {
                for outcome in outcomes.iter_mut() {
                    if shared.iter().any(|id| id.as_str() == outcome.app_id) {
                        outcome.state = ApplyState::AppliedLive;
                    }
                }
            }
            Err(err) => {
                for outcome in outcomes.iter_mut() {
                    if shared.iter().any(|id| id.as_str() == outcome.app_id) {
                        // 状态停在 waitsUntilSwitch（库是对的），理由码说明"为什么没到 live"。
                        outcome.reason = Some(reason::LIVE_SYNC_FAILED);
                        outcome.detail = Some(err.to_string());
                    }
                }
            }
        }
    }

    for app_id in direct {
        let Some(app) = app_by_id(app_id) else {
            continue;
        };
        let result = write_live_direct(state, &app, pool_id);
        let outcome = outcomes.iter_mut().find(|o| o.app_id == app_id.as_str());
        if let Some(outcome) = outcome {
            match result {
                Ok(()) => outcome.state = ApplyState::AppliedLive,
                Err(err) => {
                    outcome.reason = Some(reason::LIVE_SYNC_FAILED);
                    outcome.detail = Some(err.to_string());
                }
            }
        }
    }
}

/// 指派（FR-3）：接线 + 立刻投影成这个 agent 的一行。
///
/// **判定先行**：判定表说"不可指派"的那几种组合，接线也不写。
///
/// §13.1 那句"被拒的组合在**任何写入发生之前**就被拒"就是这个顺序的唯一依据。
/// 先写接线、投影被拒之后再把接线删掉，中间那一瞬库里的状态是假的（"已指派"却
/// 没有副本），而且读路径会把它误报成"副本被删掉了"（T-70）——用户点"重新投影"
/// 会再撞一次同样的墙。
pub fn assign(state: &AppState, pool_id: &str, app_id: &str) -> Result<ApplyOutcome, AppError> {
    let app = app_by_id(app_id).ok_or_else(|| {
        AppError::InvalidInput(format!("接线指向一个今天已经不存在的 agent '{app_id}'"))
    })?;
    let entry = {
        let conn = crate::database::lock_conn!(state.db.conn);
        dao::get_entry(&conn, pool_id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("池条目 {pool_id} 不存在，指派没有落点"))
        })?
    };

    let decision = decide_entry(EntryKind::Shared, &app.spec(), entry.wire);
    if decision.outcome == Outcome::Blocked {
        let code = decision
            .reason
            .map(Reason::code)
            .unwrap_or(Reason::CapabilityUnknown.code());
        // 同样不留接线：老版本可能已经留了一行（先写接线再投影），那行是假的。
        drop_wiring(&state.db, pool_id, app_id);
        return Ok(ApplyOutcome::refused(
            app_id,
            ApplyState::Blocked,
            code,
            format!("不可指派（{code}）——接线也没有写"),
        ));
    }

    {
        let conn = crate::database::lock_conn!(state.db.conn);
        dao::assign(&conn, pool_id, app_id)?;
    }
    apply_to_one_app(state, pool_id, app_id)
}

/// 指派之后（或重试时）只把一个 agent 投影出来，并处理它的 L2。
///
/// 与 [`apply_entry_with_live`] 的区别只是范围：右栏点 `＋` 时不该把这台机器上
/// 所有池条目都重投影一遍，那一次点击只关乎一个 agent。
pub fn apply_to_one_app(
    state: &AppState,
    pool_id: &str,
    app_id: &str,
) -> Result<ApplyOutcome, AppError> {
    let (entry, asn) = {
        let conn = crate::database::lock_conn!(state.db.conn);
        let entry = dao::get_entry(&conn, pool_id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("池条目 {pool_id} 不存在，指派没有落点"))
        })?;
        let asn = dao::assignment(&conn, pool_id, app_id)?.ok_or_else(|| {
            AppError::InvalidInput(format!("{pool_id} 并没有指派给 {app_id}，先指派再投影"))
        })?;
        (entry, asn)
    };

    let outcome = match apply_one(&state.db, &entry, &asn)? {
        OneOutcome::Written { is_current, routed } => {
            let mut outcome = written_outcome(app_id, routed);
            if is_current {
                promote_to_live(
                    state,
                    pool_id,
                    std::slice::from_mut(&mut outcome),
                    &[app_id.to_string()],
                );
            }
            outcome
        }
        OneOutcome::Skipped(code, why) => ApplyOutcome::skipped(app_id, code, why),
        OneOutcome::Refused(state_, code, why) => ApplyOutcome::refused(app_id, state_, code, why),
        OneOutcome::Failed(code, why) => ApplyOutcome::failed(app_id, code, why),
    };
    Ok(outcome)
}

/// 判定拒掉的那一对，**不留接线**。
///
/// 接线说的是"这个 agent 持有这条"。判定说它接不了，它就没被持有——留着那行接线
/// 就是一句谎话：界面会画成"已指派"，读路径还会把它当成"副本没了"（T-70）。
/// 所以不可指派时一个字节都不写；已经写着的（老版本留下的）也一并解掉。
fn drop_wiring(db: &Database, pool_id: &str, app_id: &str) {
    let conn = db
        .conn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = dao::unassign(&conn, pool_id, app_id);
}

/// 写成功之后的那份报告。
///
/// 路由投影（`routed`）也是写成功了——只是这一行描述的是真上游，**协议要靠本地
/// 路由器改写**。状态说成 `NeedsRouter`（不是"写好了就能用"），理由码说清是哪一个
/// agent 的哪一对协议；界面才不会把"行写好了"说成"已经能用"。
fn written_outcome(app_id: &str, routed: bool) -> ApplyOutcome {
    if !routed {
        return ApplyOutcome::waiting(app_id);
    }
    ApplyOutcome {
        app_id: app_id.to_string(),
        state: ApplyState::NeedsRouter,
        reason: Some(Reason::ProtocolViaRouter.code()),
        detail: Some("这一行经本地路由器提供：协议由路由器改写。接入路由之后才会生效".to_string()),
    }
}

/// Kimi Code 的 config.toml 有一条上游不变量：`default_model` 指向的那家不能被摘掉
/// （`kimi_config::apply_provider_unchecked` 的守卫，上游自己删当前那家也吃同一句拒绝）。
/// 收回池条目之前，若默认模型正归它，先把默认交给 Kimi 配置里另一家（优先已登录的官方
/// 账号，其次别的供应商），再用上游的 `remove_from_live_config` 摘掉——只调
/// `kimi_config::switch_and_commit`，不自己改文件（I-3）。
///
/// 返回 `Ok(false)` = Kimi 里只剩这一家且默认就是它：上游没有"把 config 清空"的公开
/// 写口（任何切换都至少留下一家），也就不伪造一家临时供应商来顶位。调用方据此把
/// [`reason::KIMI_DEFAULT_IN_USE`] 说给用户听，库里的接线与行一个字节都不动——否则
/// 库里说"没指派"、Kimi 却还在用它。
fn yield_kimi_default(pool_id: &str) -> Result<bool, AppError> {
    if crate::kimi_config::current_provider()? != pool_id {
        return Ok(true);
    }
    let providers = crate::kimi_config::get_providers()?;
    let mut others: Vec<(&String, &serde_json::Value)> = providers
        .iter()
        .filter(|(id, archived)| {
            id.as_str() != pool_id
                && archived
                    .get("models")
                    .and_then(serde_json::Value::as_object)
                    .is_some_and(|models| !models.is_empty())
        })
        .collect();
    // 官方登录账号排前：收回后 Kimi 先回到它自己那家。
    others.sort_by_key(|(_, archived)| !crate::kimi_config::is_official_provider(archived));
    for (other_id, archived) in others {
        if crate::kimi_config::switch_and_commit(other_id, archived.clone(), |_| Ok(())).is_ok() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 收回（FR-6 / AC-13.1 的同一套规矩：解除接线，不删凭据）。
///
/// 投影行分两种处理：
/// - **没被手改过** → 删掉。这行是我们造的，删掉才是"回到撤销前"。
/// - **被手改过** → 保留，并把它降级成一个普通的本地供应商（清掉我们的指纹）。
///   这正是 §4.3 两出口里的"把手改吸收进 agent 侧"，而不是拿删除把它一起丢掉。
pub fn unassign(state: &AppState, pool_id: &str, app_id: &str) -> Result<ApplyOutcome, AppError> {
    let app = match app_by_id(app_id) {
        Some(app) => app,
        None => {
            return Ok(ApplyOutcome::failed(
                app_id,
                reason::UNKNOWN_AGENT,
                "unknown agent",
            ))
        }
    };

    let stored_hash = {
        let conn = crate::database::lock_conn!(state.db.conn);
        dao::assignment(&conn, pool_id, app_id)?
            .map(|a| a.projected_hash)
            .unwrap_or(None)
    };

    let row = state.db.read_provider(&app, pool_id)?.and_then(|r| r.ok());
    let was_current = row_is_current(&state.db, &app, pool_id)? || app.spec().additive;

    if let Some(row) = row.as_ref() {
        match check_drift(stored_hash.as_deref(), row) {
            // 我们写的、没人手改 → 删掉这行才是"回到撤销前"
            Drift::Safe => {
                if app.spec().additive {
                    // 累加式应用的条目同时活在 live 文件里（Hermes 的 `custom_providers`）：
                    // 按上游删供应商的那条路先把它从 live 摘掉，再删库里的行。
                    if app == AppType::Kimi && !yield_kimi_default(pool_id)? {
                        // 上游不肯摘掉 `default_model` 所属的那一家，而 Kimi 里没有别家
                        // 可接：什么都不动，把原因交给界面（见 [`yield_kimi_default`]）。
                        return Ok(ApplyOutcome::failed(
                            app_id,
                            reason::KIMI_DEFAULT_IN_USE,
                            "Kimi Code 正在用这条的模型，且配置里没有别的供应商可以接过去",
                        ));
                    }
                    if let Err(err) =
                        ProviderService::remove_from_live_config(state, app.clone(), pool_id)
                    {
                        // live 没摘掉：库里那行与接线都不能动，否则两边对不上。
                        return Ok(ApplyOutcome::failed(app_id, reason::LIVE_SYNC_FAILED, err));
                    }
                }
                state.db.delete_provider(&app, pool_id)?;
            }
            // 被手改过 → 保留内容。下面删掉 assignment 行（指纹就存在那里），
            // 这行于是自动变成一个普通的本地供应商：§4.3 的"把手改留在 agent 侧"。
            Drift::Drifted => {}
            // 不是我们写的行 → 一律不碰，只解除接线
            Drift::UnknownOrigin => {}
        }
    }

    {
        let conn = crate::database::lock_conn!(state.db.conn);
        dao::unassign(&conn, pool_id, app_id)?;
    }

    // 收回之后这个 agent 还剩哪些池条目：**在解线之后**数。用户收回后紧接着问的一定是
    // "那我切到哪"，`0` 要能画成红色的"没有可切换的池条目"（FR-6）。
    let remaining = {
        let conn = crate::database::lock_conn!(state.db.conn);
        dao::assignments_for_app(&conn, app_id)
            .map(|rows| rows.len())
            .unwrap_or(0)
    };

    let mut outcome = ApplyOutcome {
        app_id: app_id.to_string(),
        state: ApplyState::WaitsUntilSwitch,
        reason: None,
        detail: Some(format!("收回后这个 agent 还剩 {remaining} 个池条目")),
    };

    if was_current {
        // 这个 agent 正在用这条配置：删掉之后必须让生效文件跟上，否则它还在用旧凭据。
        // 删的正是当前项时上游的收拾方式尚未逐支核实，见 DEV-PLAN T-24b。
        match ProviderService::sync_current_to_live(state) {
            Ok(()) => outcome.state = ApplyState::AppliedLive,
            Err(err) => {
                outcome.reason = Some(reason::LIVE_SYNC_FAILED);
                outcome.detail = Some(err.to_string());
            }
        }
    }

    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downstream::model::Wire;
    use crate::downstream::{dao::PoolEntryInput, schema};
    use rusqlite::Connection;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const FAKE_KEY: &str = "sk-****fake-not-a-real-key";

    /// 真·上游表结构 + 我们两张表，全在内存里（NFR-7）。
    /// `create_tables_on_conn` 是 crate 内可见的上游建表函数
    /// （[schema.rs:24](../database/schema.rs)），用它而不是抄一份 DDL：
    /// 上游改表结构时这里会立刻编译不过或测不过，而不是悄悄测了个假表。
    fn test_db() -> Database {
        let conn = Connection::open_in_memory().expect("open memory db");
        Database::create_tables_on_conn(&conn).expect("upstream schema");
        schema::ensure(&conn).expect("downstream schema");
        Database {
            conn: Arc::new(Mutex::new(conn)),
            read_cache: Arc::new(Default::default()),
            route_revisions: Arc::new(std::array::from_fn(|_| {
                std::sync::atomic::AtomicU64::new(0)
            })),
            log_count_cache: Arc::new(Mutex::new(None)),
        }
    }

    fn seeded_entry() -> PoolEntry {
        PoolEntry {
            id: "pool-demo".to_string(),
            name: "Demo Vendor".to_string(),
            base_url: "https://192.0.2.10".to_string(),
            api_key: FAKE_KEY.to_string(),
            wire: Wire::Anthropic,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: None,
            meta: json!({}),
            sort_index: None,
            created_at: Some(1700000000),
        }
    }

    fn insert_entry(db: &Database, entry: &PoolEntry) {
        let conn = conn_of(db);
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, meta)
             VALUES (?1,?2,?3,?4,?5,'{}')",
            rusqlite::params![
                entry.id,
                entry.name,
                entry.base_url,
                entry.api_key,
                entry.wire.as_str()
            ],
        )
        .unwrap();
    }

    fn assign(db: &Database, pool_id: &str, app_id: &str) {
        let conn = conn_of(db);
        dao::assign(&conn, pool_id, app_id).unwrap();
    }

    fn conn_of(db: &Database) -> std::sync::MutexGuard<'_, Connection> {
        // 测试里不用 lock_conn! 宏：它带 `?`，只能在返回 Result 的函数里用
        db.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn read_row(db: &Database, app: AppType, id: &str) -> Option<crate::provider::Provider> {
        // read_provider 返回 Option<Result<Provider, Unreadable>>：读不出来的行
        // 在我们这里等同于"没有可用行"，见 [providers.rs:161](../database/dao/providers.rs)
        db.read_provider(&app, id)
            .ok()
            .flatten()
            .and_then(|r| r.ok())
    }

    /// **L1 的核心断言**：直连的持有者拿到投影行，内容是投影结果；
    /// 直连的持有者拿到那一行；**判定表说不可指派**的持有者一行都拿不到。
    ///
    /// 这个用例里 claude 与 gemini 各说一种原生协议（claude=anthropic /
    /// gemini=gemini_native），一条 anthropic 条目只对 claude 直连；gemini 对它是
    /// `ROUTER_CANNOT_CONVERT`。另一个持有者可以有——走路由投影（T-25b）或 Hermes
    /// 那种原生就说多种协议的 agent，见 `hermes_gets_a_hermes_shaped_row_and_is_live_bound`。
    #[test]
    fn l1_writes_a_row_for_direct_holders_and_none_for_blocked_ones() {
        let db = test_db();
        let entry = seeded_entry(); // anthropic
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude"); // 原生 anthropic → Direct
        assign(&db, &entry.id, "gemini"); // 原生 gemini_native，且路由器不替它转 → 直接拒

        let (report, currents) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        assert_eq!(report.outcomes.len(), 2);
        assert!(
            currents.is_empty(),
            "nothing is marked current in a fresh db"
        );

        let claude = outcome_for(&report, "claude");
        assert_eq!(claude.state, ApplyState::WaitsUntilSwitch);
        assert_eq!(claude.reason, None);

        let gemini = outcome_for(&report, "gemini");
        // 不是 needsRouter：`GeminiAdapter` 没有转换器，"等路由器"是空头承诺
        // （DEV-PLAN §13.12）。这一格今天就是拒，理由码说清楚是谁的问题。
        assert_eq!(gemini.state, ApplyState::Blocked);
        assert_eq!(gemini.reason, Some("ROUTER_CANNOT_CONVERT"));

        let claude_row = read_row(&db, AppType::Claude, &entry.id).expect("row written");
        assert_eq!(
            claude_row.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
            FAKE_KEY
        );
        assert!(
            read_row(&db, AppType::Gemini, &entry.id).is_none(),
            "被拒的 agent 一行都不该有"
        );
    }

    /// 登记表的形状（D-20）：19 家全部登记；只有 OpenAI Chat 的两家只收 chat，其余
    /// 累加式家族至少收 chat / responses / anthropic 三种。
    #[test]
    fn direct_wire_registry_is_the_expected_shape() {
        use super::super::decide::native_wires;
        let mut declared = 0;
        for app in crate::app_config::AppType::ALL {
            let wires =
                native_wires(app.spec().id).unwrap_or_else(|| panic!("{} 还没登记", app.spec().id));
            declared += 1;
            if matches!(app, AppType::WorkBuddy | AppType::Codebuddy) {
                assert_eq!(wires, &[Wire::OpenAiChat]);
            } else if !app.spec().route_mode {
                assert!(
                    wires.contains(&Wire::OpenAiChat)
                        && wires.contains(&Wire::OpenAiResponses)
                        && wires.contains(&Wire::Anthropic),
                    "{} 至少能说 chat / responses / anthropic 三种：{wires:?}",
                    app.spec().id
                );
            }
        }
        assert_eq!(declared, 19, "19 家都已登记");
    }

    /// Hermes 的投影行：`api_mode` 由 wire 决定，而且它是累加式应用——没有"当前项"
    /// 却每次投影都算 live 的候选（L2 立刻同步）。
    #[test]
    fn hermes_gets_a_hermes_shaped_row_and_is_live_bound() {
        let db = test_db();
        let entry = seeded_entry(); // anthropic
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "hermes");

        let (report, currents) = apply_entry_to_assigned_db(&db, &entry).unwrap();

        let outcome = outcome_for(&report, "hermes");
        assert_eq!(outcome.state, ApplyState::WaitsUntilSwitch);
        assert_eq!(outcome.reason, None);
        assert_eq!(currents, vec!["hermes".to_string()]);

        let row = read_row(&db, AppType::Hermes, &entry.id).expect("hermes row written");
        assert_eq!(row.settings_config["base_url"], "https://192.0.2.10");
        assert_eq!(row.settings_config["api_key"], FAKE_KEY);
        assert_eq!(row.settings_config["api_mode"], "anthropic_messages");
        assert!(row.settings_config.get("models").is_none());
    }

    fn outcome_for<'a>(report: &'a FanoutReport, app_id: &str) -> &'a ApplyOutcome {
        report
            .outcomes
            .iter()
            .find(|o| o.app_id == app_id)
            .unwrap_or_else(|| {
                panic!(
                    "报告里没有 {app_id}，只有 {:?}",
                    report
                        .outcomes
                        .iter()
                        .map(|o| o.app_id.as_str())
                        .collect::<Vec<_>>()
                )
            })
    }

    /// 幂等（I-2）：再投影一次，行内容与指纹都不变。
    #[test]
    fn reproject_is_idempotent() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude");

        apply_entry_to_assigned_db(&db, &entry).unwrap();
        let first = read_row(&db, AppType::Claude, &entry.id).unwrap();
        let hash_first = {
            let conn = conn_of(&db);
            dao::assignments_for_entry(&conn, &entry.id).unwrap()[0]
                .projected_hash
                .clone()
        };

        apply_entry_to_assigned_db(&db, &entry).unwrap();
        let second = read_row(&db, AppType::Claude, &entry.id).unwrap();
        let hash_second = {
            let conn = conn_of(&db);
            dao::assignments_for_entry(&conn, &entry.id).unwrap()[0]
                .projected_hash
                .clone()
        };

        assert_eq!(first.settings_config, second.settings_config);
        assert_eq!(hash_first, hash_second, "fingerprint must not churn");
    }

    /// 编辑池条目 → 同一次调用内，**所有能写的持有者**一起更新（FR-11 / AC-11.1 的 L1 部分）。
    /// 不能写的（判定表说不可指派）保持原样并带理由，不出现"改了一半"。
    #[test]
    fn edit_propagates_to_every_writable_holder() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude"); // 直连：会被更新
        assign(&db, &entry.id, "codex"); // 路由投影：也会更新，但那一行带协议标记
        apply_entry_to_assigned_db(&db, &entry).unwrap();

        let edited = PoolEntry {
            api_key: "sk-****rotated-fake".to_string(),
            ..entry.clone()
        };
        {
            let conn = conn_of(&db);
            conn.execute(
                "UPDATE provider_pool SET api_key = ?2 WHERE id = ?1",
                rusqlite::params![edited.id, edited.api_key],
            )
            .unwrap();
        }
        let report = apply_entry_to_assigned_db(&db, &edited).unwrap().0;
        assert_eq!(report.outcomes.len(), 2);

        let value = serde_json::to_string(
            &read_row(&db, AppType::Claude, &edited.id)
                .unwrap()
                .settings_config,
        )
        .unwrap();
        assert!(
            value.contains("sk-****rotated-fake"),
            "claude 必须拿到新 key"
        );
        assert_eq!(outcome_for(&report, "codex").state, ApplyState::NeedsRouter);
        let codex_row =
            read_row(&db, AppType::Codex, &edited.id).expect("路由投影那一侧也会写出那一行");
        assert_eq!(
            codex_row
                .meta
                .as_ref()
                .and_then(|m| m.api_format.as_deref()),
            Some("anthropic"),
            "路由投影那一行必须带协议标记：上游靠它决定路由怎么改写协议"
        );
        let codex_value = serde_json::to_string(&codex_row.settings_config).unwrap();
        assert!(
            codex_value.contains("sk-****rotated-fake"),
            "codex 也必须拿到新 key"
        );
    }

    /// AC-11.1 的 C 分支：漂移的行被跳过，且**字节不变**。
    #[test]
    fn drifted_row_is_skipped_and_not_touched() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude");
        apply_entry_to_assigned_db(&db, &entry).unwrap();

        // 用户在全页编辑器里手改了 key
        let hand = "sk-****hand-edited-fake";
        {
            let mut current = read_row(&db, AppType::Claude, &entry.id).expect("row exists");
            current.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!(hand);
            db.save_provider(&AppType::Claude, &current).unwrap();
        }

        let edited = PoolEntry {
            api_key: "sk-****rotated-fake".to_string(),
            ..entry.clone()
        };
        let report = apply_entry_to_assigned_db(&db, &edited).unwrap().0;
        assert_eq!(report.outcomes[0].state, ApplyState::SkippedDrift);

        let row = read_row(&db, AppType::Claude, &entry.id).unwrap();
        assert_eq!(
            row.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"], hand,
            "hand-edited bytes must survive"
        );
    }

    /// 判定拒掉的 agent 有接线也不会被写出半对的配置：判定表给 `Blocked`，
    /// 理由码是 `PROTOCOL_UNSUPPORTED_NO_ROUTER`（WorkBuddy 只走 chat，anthropic 上游不认）。
    #[test]
    fn blocked_pair_never_gets_a_row() {
        let db = test_db();
        let entry = seeded_entry(); // anthropic
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "workbuddy");

        let (report, _) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        let outcome = outcome_for(&report, "workbuddy");
        assert_eq!(outcome.state, ApplyState::Blocked);
        assert_eq!(outcome.reason, Some("PROTOCOL_UNSUPPORTED_NO_ROUTER"));
        assert!(read_row(&db, AppType::WorkBuddy, &entry.id).is_none());
    }

    /// 协议不匹配的条目（claude + openai_chat）现在**会**写出一行（T-25b 的路由投影），
    /// 但那一行要经本地路由器才生效，所以报的是 `needsRouter` + `PROTOCOL_VIA_ROUTER`，
    /// 不是"漂移"、也不是"已经能用"。
    ///
    /// 这一行描述的是**真上游**（不是路由器地址），并且带着协议标记——上游认得它，
    /// 前端也靠它把"这张卡要经路由"画出来。
    #[test]
    fn routed_entry_writes_a_row_that_says_it_needs_the_router() {
        let db = test_db();
        let mut entry = seeded_entry();
        entry.wire = Wire::OpenAiChat;
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude");

        let (report, currents) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        let claude = outcome_for(&report, "claude");
        assert_eq!(claude.state, ApplyState::NeedsRouter);
        assert_eq!(claude.reason, Some("PROTOCOL_VIA_ROUTER"));
        assert!(
            currents.is_empty(),
            "新写的那一行不是当前项，不进 L2 候选名单"
        );

        let row = read_row(&db, AppType::Claude, &entry.id).expect("路由投影写出了那一行");
        assert_eq!(
            row.meta.as_ref().and_then(|m| m.api_format.as_deref()),
            Some("openai_chat"),
            "标记就是上游协议串本身"
        );
        let value = serde_json::to_string(&row.settings_config).unwrap();
        assert!(
            !value.contains("127.0.0.1"),
            "行里不该有路由器地址：路由器地址是设备本地状态"
        );
    }

    /// 外部已经存在同 id 的行（不是我写的）→ 不覆盖。
    #[test]
    fn foreign_row_with_same_id_is_left_alone() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        db.save_provider(
            &AppType::Claude,
            &crate::provider::Provider {
                id: entry.id.clone(),
                name: "someone else's row".to_string(),
                settings_config: json!({"env": {"ANTHROPIC_BASE_URL": "https://198.51.100.9"}}),
                website_url: None,
                category: None,
                created_at: None,
                sort_index: None,
                notes: None,
                meta: None,
                icon: None,
                icon_color: None,
                in_failover_queue: false,
            },
        )
        .unwrap();
        assign(&db, &entry.id, "claude");

        let (report, _) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        assert_eq!(report.outcomes[0].state, ApplyState::SkippedDrift);
        assert_eq!(
            read_row(&db, AppType::Claude, &entry.id).unwrap().name,
            "someone else's row"
        );
    }

    /// 当前项要被投影成 L2 候选（不在这个测试里写文件，只验点名）。
    #[test]
    fn current_provider_is_flagged_for_live_sync() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude");
        apply_entry_to_assigned_db(&db, &entry).unwrap();
        db.set_current_provider(&AppType::Claude, &entry.id)
            .unwrap();

        let (_, currents) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        assert_eq!(currents, vec!["claude".to_string()]);
    }

    #[test]
    fn unknown_agent_in_an_assignment_reports_failure() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        {
            let conn = conn_of(&db);
            conn.execute(
                "INSERT INTO provider_assignment (pool_id, app_id) VALUES (?1, 'agent-from-the-future')",
                rusqlite::params![entry.id],
            )
            .unwrap();
        }
        let (report, _) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        assert_eq!(report.outcomes[0].state, ApplyState::Failed);
    }

    #[test]
    fn input_validation_is_shared_with_dao() {
        // service 层不另立一套校验规则
        let bad = PoolEntryInput {
            id: None,
            name: "x".into(),
            base_url: "not-a-url".into(),
            api_key: String::new(),
            wire: Wire::Anthropic,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: None,
            sort_index: None,
            // 服务层内部造的那份是校验用的空壳，模板身份在这条路上没有意义
            preset_id: None,
            preset_name: None,
        };
        assert!(dao::validate(&bad).is_err());
    }
}
