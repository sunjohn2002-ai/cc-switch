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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ApplyState {
    /// 已写入该 agent 的生效文件（L2 完成）
    AppliedLive,
    /// 库里已更新，切换到时才写生效文件（L1 完成）
    WaitsUntilSwitch,
    /// 被漂移挡住，未覆盖手改内容
    SkippedDrift,
    /// 协议不匹配、需要本地路由器改写；路由投影尚未实现（T-25），什么都没写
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

fn app_by_id(app_id: &str) -> Option<AppType> {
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
            Ok(OneOutcome::Written { is_current }) => {
                outcomes.push(ApplyOutcome::waiting(&asn.app_id));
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
    },
    /// 漂移挡住：行存在，且内容不是我们上次写出去的（被人手改过 / 不是池创建的行）
    Skipped(&'static str, String),
    /// 判定表在写之前就拒了（需要路由器 / 不可指派）：一个字节都没碰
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
            return Ok(OneOutcome::Refused(
                ApplyState::NeedsRouter,
                Reason::ProtocolViaRouter.code(),
                format!(
                    "该供应商说 {}，这个 agent 原生不说；要经本地路由器改写。路由投影见 DEV-PLAN T-25，尚未实现——本 agent 未被改动",
                    entry.wire.as_str()
                ),
            ))
        }
        Outcome::Blocked => {
            let code = decision
                .reason
                .map(Reason::code)
                .unwrap_or(Reason::CapabilityUnknown.code());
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
    } = project(entry, asn, &app)?;

    db.save_provider(&app, &provider)?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        dao::set_projected_hash(&conn, &entry.id, &asn.app_id, &fingerprint)?;
    }

    let is_current = row_is_current(db, &app, &provider.id)?;

    Ok(OneOutcome::Written { is_current })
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
        promote_to_live(state, &mut report.outcomes, &current_agents);
    }
    Ok(report)
}

/// 把 L2 的结果写回报告。`sync_current_to_live` 在这一趟里只调一次（见上），
/// 所以成功就是所有候选一起升，失败就是一起留在 `waitsUntilSwitch` 并带上理由码。
fn promote_to_live(state: &AppState, outcomes: &mut [ApplyOutcome], current_agents: &[String]) {
    match ProviderService::sync_current_to_live(state) {
        Ok(()) => {
            for outcome in outcomes.iter_mut() {
                if current_agents.contains(&outcome.app_id) {
                    outcome.state = ApplyState::AppliedLive;
                }
            }
        }
        Err(err) => {
            for outcome in outcomes.iter_mut() {
                if current_agents.contains(&outcome.app_id) {
                    // 状态停在 waitsUntilSwitch（库是对的），理由码说明"为什么没到 live"。
                    outcome.reason = Some(reason::LIVE_SYNC_FAILED);
                    outcome.detail = Some(err.to_string());
                }
            }
        }
    }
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
        OneOutcome::Written { is_current } => {
            let mut outcome = ApplyOutcome::waiting(app_id);
            if is_current {
                promote_to_live(
                    state,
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
    let was_current = row_is_current(&state.db, &app, pool_id)?;

    if let Some(row) = row.as_ref() {
        match check_drift(stored_hash.as_deref(), row) {
            // 我们写的、没人手改 → 删掉这行才是"回到撤销前"
            Drift::Safe => {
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
    /// 需要路由的持有者被显式拒绝并且**没有**被写出行。
    ///
    /// 为什么一条条目在这里只有一个 agent 能直连：今天登记在
    /// [`super::decide::native_wires`] 里的三个 agent 各说一种原生协议
    /// （claude=anthropic / codex=openai_responses / gemini=gemini_native），
    /// 一条池条目只有一个 `wire`。所以"一个条目 → 多个持有者直连"这件事**必然**要等
    /// 路由投影（T-25）。见 `no_wire_is_direct_for_two_registered_agents_today`。
    #[test]
    fn l1_writes_a_row_only_for_direct_holders() {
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

    /// 登记表的形状——"一条池条目今天最多只能直连一个 agent"是**当前事实**，
    /// 不是实现偷懒。T-25 或再登记 agent 之后这个测试会失败，那时要么更新它，
    /// 要么说明登记表 widened 了。
    #[test]
    fn no_wire_is_direct_for_two_registered_agents_today() {
        use super::super::decide::native_wires;
        let mut seen: Vec<(&'static str, Wire)> = Vec::new();
        for app in crate::app_config::AppType::ALL {
            if let Some(wires) = native_wires(app.spec().id) {
                for w in wires {
                    let pair = (app.spec().id, *w);
                    assert!(
                        seen.iter().all(|(_, other)| *other != *w),
                        "wire {} 忽然有了第二个直连 agent（{pair:?}）：{seen:?}",
                        w.as_str()
                    );
                    seen.push(pair);
                }
            }
        }
        assert_eq!(seen.len(), 3, "登记表形状变了，文档要一起改");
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
    /// 不能写的（要路由）保持原样并带理由，不出现"改了一半"。
    #[test]
    fn edit_propagates_to_every_writable_holder() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude"); // 直连：会被更新
        assign(&db, &entry.id, "codex"); // 要路由：一行都不该有，也不该报错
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
        assert!(
            read_row(&db, AppType::Codex, &edited.id).is_none(),
            "路由那一侧不能被写出半套配置"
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

    /// 未登记的 agent 有接线也不会被写出半对的配置：判定表给 `Blocked`，
    /// 理由码是 `CAPABILITY_UNKNOWN`（不是"漂移"）。
    #[test]
    fn unregistered_agent_never_gets_a_row() {
        let db = test_db();
        let entry = seeded_entry();
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "kimi");

        let (report, _) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        let kimi = outcome_for(&report, "kimi");
        assert_eq!(kimi.state, ApplyState::Blocked);
        assert_eq!(kimi.reason, Some("CAPABILITY_UNKNOWN"));
        assert!(read_row(&db, AppType::Kimi, &entry.id).is_none());
    }

    /// 协议不匹配的条目（claude + openai_chat）不写行——那需要走路由器，
    /// 而且报的是 `needsRouter` + `PROTOCOL_VIA_ROUTER`，不是"漂移"。
    #[test]
    fn routed_entry_writes_no_row() {
        let db = test_db();
        let mut entry = seeded_entry();
        entry.wire = Wire::OpenAiChat;
        insert_entry(&db, &entry);
        assign(&db, &entry.id, "claude");

        let (report, currents) = apply_entry_to_assigned_db(&db, &entry).unwrap();
        let claude = outcome_for(&report, "claude");
        assert_eq!(claude.state, ApplyState::NeedsRouter);
        assert_eq!(claude.reason, Some("PROTOCOL_VIA_ROUTER"));
        assert!(currents.is_empty(), "被拒的条目不能进 L2 候选名单");
        assert!(read_row(&db, AppType::Claude, &entry.id).is_none());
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
