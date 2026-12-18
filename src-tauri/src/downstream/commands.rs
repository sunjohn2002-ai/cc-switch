//! Provider Pool 的命令层（DEV-PLAN §4.1 受控触点 1 的另一半）。
//!
//! 这一层只做两件事：取库连接、把 `AppError` 变成前端拿得到的字符串（仓库里所有命令
//! 都是 `Result<T, String>`，这里跟着上游走）。业务规则一律不在这里：判定在
//! [`super::decide`]，写在库里在 [`super::dao`]，三层生效在 [`super::service`]。
//!
//! ## 建表发生在哪里
//!
//! **不在启动路径上无条件建。** 只有当某个 pool_* 命令真的被调用时，才在命令体里
//! `schema::ensure`（幂等，只碰我们自己的三张表与带命名空间的 settings 键）。读命令现在也
//! ensure——池没有开关、右栏一进来就查条目，表必须先在那里，否则第一屏就是一个
//! "no such table"。
//!
//! 唯一的启动序列调用是 D-23 的自动收拢（`inventory::auto_collect_on_startup`，由 `lib.rs`
//! setup 在上游 live 导入之后调用）：它自己先 `schema::ensure`、只在真的有新可读行时才
//! 备份并写池，无事可做时零写入。
//!
//! 唯一**不**ensure 的是 [`pool_inventory`]：它一次计数都不写，是整条路径上唯一
//! "我们自己的表还不存在时也成立"的命令（`inventory_writes_nothing_and_only_scan_writes_the_salt`
//! 那条测试钉着这件事）。
//!
//! ## 没有写闸门
//!
//! 这里曾经有一个 kill switch：关闭时读命令返回空、写命令拒绝（NFR-4 / AC-10.1）。
//! 那一整套（settings 键、`pool_status`、`pool_set_enabled`、`write_gate`）在人的一句话之后
//! 整块删了——池是这款产品本身，不提供"关掉它"的按钮（DEV-PLAN §11 D-9 / 本模块文档）。
//! 留在原地的纪律换成三条更具体的：**没被点就不写**、**只写我们自己的表**、
//! **生效文件只走 I-3 那一个出口**。

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::store::AppState;

use super::dao::{self, DeleteReport, PoolEntryInput};
use super::inventory::{self, AdoptReport, CollectReport, Inventory, ScanReport};
use super::model::{Assignment, PoolEntry, Wire};
use super::schema;
use super::service::{self, ApplyOutcome, FanoutReport};

fn err_text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// 取一把连接。不用上游的 `lock_conn!` 宏：它带 `?`，只能写在返回 `Result` 的函数里。
fn conn_of<'a>(state: &'a AppState) -> std::sync::MutexGuard<'a, rusqlite::Connection> {
    state
        .db
        .conn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 我们自己的两张表在第一次用到时立起来（幂等）。读命令也要走它——池没有开关，
/// 右栏一挂载就查条目，表不存在时第一屏会是"no such table"而不是空态。
fn ready(state: &AppState) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, String> {
    let conn = conn_of(state);
    schema::ensure(&conn).map_err(err_text)?;
    Ok(conn)
}

#[tauri::command]
pub async fn pool_list_entries(state: State<'_, AppState>) -> Result<Vec<PoolEntry>, String> {
    let conn = ready(&state)?;
    dao::list_entries(&conn).map_err(err_text)
}

/// 点名效应（FR-7）：这个条目被哪些 agent 持有。删除确认框要原样列出这份名单。
#[tauri::command]
pub async fn pool_entry_holders(
    state: State<'_, AppState>,
    pool_id: String,
) -> Result<Vec<String>, String> {
    let conn = ready(&state)?;
    dao::blast_radius(&conn, &pool_id).map_err(err_text)
}

/// 接线 + 一句真话：**这一行此刻还在不在**。
///
/// `projected=false` 就是 T-70 那个不一致：接线还挂着，`providers` 里那行却不在了
/// （上游的删除只管自己那张卡，不解除我们的接线）。右栏据此画"那一行被删掉了 ·
/// 重新投影"，而不是继续画一个点得动却什么也没发生的"已指派"。
///
/// 但"行不在"有两种，界面说的话不一样，所以两种都要报得出来：
///
/// - `ever_projected=true` → 这一份**曾经**投影出来过（接线行上记着指纹），
///   后来那一行没了：这是 T-70，界面说"被删掉了 · 重新投影"。
/// - `ever_projected=false` → 这一份**从来没投影出来过**：被判定拒了、或者投影
///   本身失败了。这时候说"被删掉了"是撒谎——没有东西被删过。界面该说的是
///   "还没投影到 X"（外加理由码）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentView {
    #[serde(flatten)]
    pub assignment: Assignment,
    pub projected: bool,
    /// 这一份**曾经**投影出来过吗（接线行上的指纹在不在）。
    pub ever_projected: bool,
    /// 这一份要**经本地路由器**才生效吗（协议不匹配、但路由器转得动）。
    ///
    /// 判定只有一份、也只在后端做（I-8）：界面要这个事实时问后端，不自己抄一份判定表。
    pub routed: bool,
}

/// 某个 agent 现在挂着哪些池条目（右栏中间那一列的数据源）。
#[tauri::command]
pub async fn pool_providers_for_app(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<AssignmentView>, String> {
    // 不认识这个 agent 就报错：右栏只会用认识的 id 来问，问到不认识的是调用方的 bug
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    let rows = {
        let conn = ready(&state)?;
        let alive: std::collections::HashSet<String> =
            dao::projected_ids_for_app(&conn, app.spec().id)
                .map_err(err_text)?
                .into_iter()
                .collect();
        let mut entries = std::collections::HashMap::new();
        dao::assignments_for_app(&conn, app.spec().id)
            .map_err(err_text)?
            .into_iter()
            .map(|assignment| {
                let routed = routed_for(&conn, &app, &assignment.pool_id, &mut entries);
                projected_flag(assignment, &alive, routed)
            })
            .collect::<Vec<_>>()
    };
    Ok(rows)
}

/// 把"行还在不在"这件事贴到接线上。分开成一个函数只为了让它可测（不需要 `AppState`）。
pub(super) fn projected_flag(
    assignment: Assignment,
    alive: &std::collections::HashSet<String>,
    routed: bool,
) -> AssignmentView {
    let projected = alive.contains(&assignment.pool_id);
    // 指纹在 = 曾经投影出来过。指纹不在 = 从来没有（`model.rs` 里 Assignment 的注释
    // 说的就是这件事："`None` = 从未投影"）。
    let ever_projected = assignment.projected_hash.is_some();
    AssignmentView {
        assignment,
        projected,
        ever_projected,
        routed,
    }
}

/// 这一份要不要经本地路由器才生效：问判定表，不自己判。
///
/// `entries` 是这一轮里已经读过的条目缓存——同一条池条目在几个 agent 下的接线
/// 读的是同一份条目，不该重复查库。
fn routed_for(
    conn: &rusqlite::Connection,
    app: &AppType,
    pool_id: &str,
    entries: &mut std::collections::HashMap<String, Option<super::model::PoolEntry>>,
) -> bool {
    let entry = entries
        .entry(pool_id.to_string())
        .or_insert_with(|| dao::get_entry(conn, pool_id).ok().flatten());
    let Some(entry) = entry.as_ref() else {
        return false;
    };
    super::decide::decide_entry(super::decide::EntryKind::Shared, &app.spec(), entry.wire).outcome
        == super::decide::Outcome::Routed
}

/// **全部**接线 + 每一行此刻还在不在（D-14：右栏与 agent 解耦之后的数据源）。
///
/// 与 [`pool_providers_for_app`] 只差"带不带 agent 过滤"——右栏现在是池自己的视图，
/// 切 agent 时一个字节都不该变，所以它读这一份。`projected` 是**逐 agent** 的事实
/// （`providers` 的主键是 `(id, app_type)`，同一条目在两个 agent 下是两行），所以
/// "哪些行还在"按 agent 各取一次：最多 19 次查询，不随条目数增长。
pub(super) fn all_assignment_views(
    conn: &rusqlite::Connection,
) -> Result<Vec<AssignmentView>, crate::error::AppError> {
    let rows = dao::all_assignments(conn)?;
    let mut alive: std::collections::HashMap<String, std::collections::HashSet<String>> =
        std::collections::HashMap::new();
    let mut entries: std::collections::HashMap<String, Option<super::model::PoolEntry>> =
        std::collections::HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for assignment in rows {
        let app_id = assignment.app_id.clone();
        if !alive.contains_key(&app_id) {
            let ids = dao::projected_ids_for_app(conn, &app_id)?;
            alive.insert(app_id.clone(), ids.into_iter().collect());
        }
        let set = &alive[&app_id];
        let routed = match super::service::app_by_id(&app_id) {
            Some(app) => routed_for(conn, &app, &assignment.pool_id, &mut entries),
            None => false,
        };
        out.push(projected_flag(assignment, set, routed));
    }
    Ok(out)
}

/// 全部接线（含 `enabled = 0` 的、以及 `projected = false` 的）。右栏画"持有者"用。
#[tauri::command]
pub async fn pool_all_assignments(
    state: State<'_, AppState>,
) -> Result<Vec<AssignmentView>, String> {
    let conn = ready(&state)?;
    all_assignment_views(&conn).map_err(err_text)
}

/// 新建条目：**只入池，不指派**（FR-1）。指派是另一只手的事（[`pool_assign]`）。
#[tauri::command]
pub async fn pool_create_entry(
    state: State<'_, AppState>,
    input: PoolEntryInput,
) -> Result<PoolEntry, String> {
    let conn = ready(&state)?;
    dao::create_entry(&conn, input).map_err(err_text)
}

/// 编辑条目 → 同一次调用里扇出到每个持有者（FR-11 / AC-11.1）。
/// 返回逐 agent 的四态报告：界面把它原样画出来，不做二次解释。
#[tauri::command]
pub async fn pool_update_entry(
    state: State<'_, AppState>,
    input: PoolEntryInput,
) -> Result<FanoutReport, String> {
    let entry = {
        let conn = ready(&state)?;
        dao::update_entry(&conn, input).map_err(err_text)?
    };
    service::apply_entry_with_live(&state, &entry).map_err(err_text)
}

/// 删除条目（FR-13）。仍被指派且 `unassignAll=false` 时拒绝，错误文本以
/// [`dao::STILL_ASSIGNED_CODE`] 开头并带名单——前端据此弹逐名确认，不自己数。
#[tauri::command]
pub async fn pool_delete_entry(
    state: State<'_, AppState>,
    pool_id: String,
    unassign_all: Option<bool>,
) -> Result<DeleteReport, String> {
    let conn = ready(&state)?;
    dao::delete_entry(&conn, &pool_id, unassign_all.unwrap_or(false)).map_err(err_text)
}

/// 指派（FR-3）：接线 + 立刻投影成这个 agent 的一行。
///
/// 判定先行这件事在 [`super::service::assign`] 里（业务规则不落在命令层）。
#[tauri::command]
pub async fn pool_assign(
    state: State<'_, AppState>,
    pool_id: String,
    app_type: String,
) -> Result<ApplyOutcome, String> {
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    {
        // 建表（幂等）。指派碰我们自己的两张表，所以先 ready 一次——这条纪律由
        // `every_command_touching_our_tables_goes_through_ready` 守着。
        let _conn = ready(&state)?;
    }
    service::assign(&state, &pool_id, app.spec().id).map_err(err_text)
}

/// 能不能指派：右栏画 `＋` / `🔒` 之前问一次，不要自己抄一份判定表（I-8）。
///
/// 参数是 `(app_type, wire)` 而不是 `(app_type, pool_id)`，为的是**完全不碰库**：
/// 新建条目还没入库时也要能先问"这家能不能给 Codex 用"，而且在我们自己的表还没
/// 立起来的第一次调用里它照样成立。判定本身是纯函数（[`super::decide`]）。
///
/// 返回里 `canAssign` 决定 `＋` 是否点得动，`i18nKey` 是不匹配时的 tooltip 文案键——
/// 前端因此完全不需要知道 `Wire` 与 `AppSpec` 的存在。
#[tauri::command]
pub async fn pool_decide(app_type: String, wire: String) -> Result<DecisionView, String> {
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    let wire = Wire::parse(&wire).ok_or_else(|| format!("不认识的协议 {wire:?}"))?;
    Ok(DecisionView::of(&app.spec(), wire))
}

/// 池条目 ⇄ 某一个 agent 的方言，**双向走同一条命令**。
///
/// 为什么要它（D-11 / T-69）：池的编辑器复用上游那张表单，而上游表单说的是
/// `settings_config`——它自己的语言。要"回填"就得把池条目翻译过去（走 `project()`），
/// 要"提交"就得翻回来（走 `codec::read()`）。两个方向放一条命令里，命令面就只 +1
/// 而不是 +2，而且两边共用同一份 codec，不会出现两份方言知识（I-8 的同一句话）。
///
/// 方向由入参决定，互斥：给 `poolId` = 翻出去；给 `settingsConfig` = 翻回来。
/// 两个都不给或都给，是调用方的 bug，直接拒。
#[tauri::command]
pub async fn pool_translate(
    state: State<'_, AppState>,
    app_type: String,
    pool_id: Option<String>,
    settings_config: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    match (pool_id, settings_config) {
        // 池条目 → 这个 agent 的方言（回填表单用；不写库，一次都不写）
        (Some(pool_id), None) => {
            let conn = ready(&state)?;
            translate_out(&conn, &app, &pool_id)
        }
        // 这个 agent 的方言 → 池条目的字段（提交前解码；纯函数，不碰库）
        (None, Some(settings_config)) => translate_in(&app, settings_config),
        _ => Err("pool_translate needs exactly one of poolId / settingsConfig".to_string()),
    }
}

/// 翻出去：池条目 → `app` 的方言。**一次数据库读，零次写。**
///
/// 拆成自由函数（而不是留在 `match` 里）只为了一件事：它能在集成测试里被直接调用
/// （那里有 `&Connection`，没有 `State<'_, AppState>`）。命令本体因此只剩取锁。
///
/// 接线行可能根本不存在——新建还没指派、或已被收回，都要能打开编辑器。那种情况下
/// 用 [`Assignment::probe`]（一条"探针"接线：不落库、不带 override），投影照走，
/// 表单照填。真正的写仍然是保存那一下的事。
pub(super) fn translate_out(
    conn: &rusqlite::Connection,
    app: &AppType,
    pool_id: &str,
) -> Result<serde_json::Value, String> {
    let spec = app.spec();
    let entry = dao::get_entry(conn, pool_id)
        .map_err(err_text)?
        .ok_or_else(|| format!("unknown pool entry {pool_id}"))?;
    let assignment = dao::assignment(conn, pool_id, spec.id)
        .map_err(err_text)?
        .unwrap_or_else(|| super::model::Assignment::probe(pool_id, spec.id));
    let outcome = super::decide::decide_entry(super::decide::EntryKind::Shared, &spec, entry.wire);
    if outcome.outcome != super::decide::Outcome::Direct {
        // 说得出理由码，前端就能翻成人话（`pool.reason.*`）。不降级成"半个表单"：
        // 半填的表单比空的表单更坏，它会让人以为改到了东西。
        return Err(format!(
            "{}: 这个条目在这个 agent 上不能直连投影，换一个能直连的 agent 来编辑",
            outcome
                .reason
                .map(super::decide::Reason::code)
                .unwrap_or("CAPABILITY_UNKNOWN")
        ));
    }
    let projected =
        super::project::project(&entry, &assignment, app, super::decide::Outcome::Direct)
            .map_err(err_text)?;
    Ok(serde_json::json!({
        "settingsConfig": projected.provider.settings_config,
        "name": entry.name,
        "wire": entry.wire.as_str(),
    }))
}

/// 翻回来：`app` 的方言 → 池字段。纯函数，**不碰库也不碰磁盘**。
///
/// 拒绝时把 [`super::codec::Refusal`] 的码放在最前面（`NO_STATIC_KEY: …`）——前端
/// 按前缀分支翻文案，不解析句子（跟 `POOL_STILL_ASSIGNED:` 同一套做法）。
pub(super) fn translate_in(
    app: &AppType,
    settings_config: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let row: crate::provider::Provider = serde_json::from_value(serde_json::json!({
        "id": "pool-draft",
        "name": "",
        "settingsConfig": settings_config,
    }))
    .map_err(|e| format!("这份配置不是一个供应商行: {e}"))?;
    match super::codec::read(app, &row) {
        super::codec::Read::Parsed(draft) => {
            serde_json::to_value(draft).map_err(|e| format!("draft serialization failed: {e}"))
        }
        super::codec::Read::Refused(refusal) => Err(format!(
            "{}: 这份配置里读不出一个能进池的供应商",
            refusal.code()
        )),
    }
}

/// [`pool_decide`] 的返回：判定 + 界面要的两样东西（点不点得动、说不清时用哪个 key）。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionView {
    pub outcome: super::decide::Outcome,
    pub can_assign: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i18n_key: Option<&'static str>,
}

impl DecisionView {
    fn of(app: &crate::app_config::AppSpec, wire: super::model::Wire) -> Self {
        let decision = super::decide::decide_entry(super::decide::EntryKind::Shared, app, wire);
        Self {
            can_assign: decision.can_assign(),
            reason_code: decision.reason.map(super::decide::Reason::code),
            i18n_key: decision.reason.map(super::decide::Reason::i18n_key),
            outcome: decision.outcome,
        }
    }
}

/// 收回（FR-6）：解除接线；投影行按漂移情况决定删除还是降级成本地供应商。
#[tauri::command]
pub async fn pool_unassign(
    state: State<'_, AppState>,
    pool_id: String,
    app_type: String,
) -> Result<ApplyOutcome, String> {
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    // 收回要读我们自己的表（投影行、漂移），所以先把表立起来；锁在这一句末尾就放回，
    // service::unassign 自己会再取一次——同一把 std::sync::Mutex 不可重入。
    drop(ready(&state)?);
    service::unassign(&state, &pool_id, app.spec().id).map_err(err_text)
}

// ─── 存量收拢（DEV-PLAN §4.11 / §4.13）─────────────────────────────────────

/// 存量供应商的**计数**总览，而且**一个字节都不写**（AC-18.1）。它是整条路径上唯一
/// "我们自己的表还不存在时也成立"的命令：右栏第一次挂载时它和 `pool_list_entries`
/// 同时发出去，谁先回来都不影响对方，也不会顺手建表。
///
/// 返回里**没有任何名字、地址、Key**——只有计数。第一句人话因此不会先泄露什么。
#[tauri::command]
pub async fn pool_inventory(state: State<'_, AppState>) -> Result<Inventory, String> {
    let conn = conn_of(&state);
    inventory::inventory(&conn).map_err(err_text)
}

/// 收拢候选清单（带掩码 Key、来源、会丢什么）。
///
/// 第一次调用会写一把 Key 指纹用的盐（`settings.pool.key_salt`）——这是它要 `ready`
/// （建表 + 幂等）而 `pool_inventory` 不要的原因。明文 Key 从来不出 Rust 侧：出门的
/// 只有尾四位掩码与加盐摘要（A-5）。
#[tauri::command]
pub async fn pool_scan_providers(state: State<'_, AppState>) -> Result<ScanReport, String> {
    let conn = ready(&state)?;
    inventory::scan(&conn).map_err(err_text)
}

/// 把勾中的源行收拢进池（FR-18）。
///
/// 顺序是刻意的：**先备份再写**（FR-8），备份那一步自己会拿库锁，所以这里先把
/// 本地那把锁放开再调它——同一把 `std::sync::Mutex` 不可重入，嵌套取会直接死锁。
///
/// 只建 `provider_pool` 行：不指派、不改 `providers`、不碰生效文件。
#[tauri::command]
pub async fn pool_adopt_providers(
    state: State<'_, AppState>,
    source_keys: Vec<String>,
) -> Result<AdoptReport, String> {
    let db = state.db.clone();
    let backup = tauri::async_runtime::spawn_blocking(move || db.backup_database_file())
        .await
        .map_err(|e| format!("备份任务未跑完：{e}"))?
        .map_err(err_text)?;
    if backup.is_none() {
        // 主库都不存在就收拢，等于在没有回滚点的情况下写凭据
        return Err("数据库文件不存在，未做备份，收拢取消".to_string());
    }

    let conn = ready(&state)?;
    let at = chrono::Utc::now().timestamp_millis();
    let report = inventory::adopt(&conn, &source_keys, at).map_err(err_text)?;
    if !source_keys.is_empty() {
        inventory::mark_onboarded(&conn, at).map_err(err_text)?;
    }
    Ok(report)
}

/// D-23：扫一遍全部 agent 已有的 provider，自动收拢成去重并集（幂等）。
///
/// 与 [`pool_adopt_providers`] 一样**先备份再写**，但只在真的有没收集过的可读行时才备份；
/// 无事可做时零写入纯读。前端每次挂载池视图时调一次，启动序列里也跑一次
/// （[`inventory::auto_collect_on_startup`]）——"任何一次运行都检测并补充"靠这两处。
#[tauri::command]
pub async fn pool_auto_collect(state: State<'_, AppState>) -> Result<CollectReport, String> {
    let pending = {
        let conn = ready(&state)?;
        inventory::has_pending_collection(&conn).map_err(err_text)?
    };
    if pending {
        let db = state.db.clone();
        let backup = tauri::async_runtime::spawn_blocking(move || db.backup_database_file())
            .await
            .map_err(|e| format!("备份任务未跑完：{e}"))?
            .map_err(err_text)?;
        if backup.is_none() {
            return Err("数据库文件不存在，未做备份，自动收拢取消".to_string());
        }
    }
    let conn = ready(&state)?;
    let at = chrono::Utc::now().timestamp_millis();
    inventory::auto_collect(&conn, at).map_err(err_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只取 `#[cfg(test)]` 之前的部分：不然本文件测试里的字符串字面量会被当成
    /// "命令层出现了 SQL"，一条测试因为自己的文本而永远红。
    fn production_src() -> String {
        let src = include_str!("commands.rs");
        let body = src.split("#[cfg(test)]").next().unwrap_or("");
        body.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 命令面必须比实现面窄：这里不写规则、不写 SQL。一旦出现第二条直接写库的路径，
    /// I-3（生效文件只有一个出口）与"两张表只由 dao 碰"就有了缺口。
    #[test]
    fn command_layer_holds_no_sql_of_its_own() {
        let body = production_src();
        // 探针本身拼出来，避免源码里出现可直接匹配的字面量
        let exec = format!("{}{}", "conn.", "execute");
        let query = format!("{}{}", "conn.", "query_row");
        let prepare = format!("{}{}", "conn.", "prepare");
        for probe in [exec.as_str(), query.as_str(), prepare.as_str()] {
            assert!(
                !body.contains(probe),
                "命令层不该有自己的 SQL（发现 {probe:?}）"
            );
        }
    }

    /// 那个 kill switch 是**人决定删掉的**（DEV-PLAN §11 D-9）。这条测试钉的是"别再回来"：
    /// 一次上游合并、一次好心的兜底，都可能把 `pool_enabled` / `write_gate` 悄悄带回来，
    /// 而带回它就等于带回一个界面上已经没有出口的功能。
    #[test]
    fn the_kill_switch_stayed_deleted() {
        let body = production_src();
        for gone in [
            "write_gate",
            "pool_enabled",
            "pool_status",
            "POOL_ENABLED_KEY",
        ] {
            assert!(
                !body.contains(gone),
                "总开关已经按人的决定删掉了，命令层不该再出现 {gone:?}"
            );
        }
    }

    /// 命令命名空间：前端 `src/lib/pool/api.ts` 按 `pool_*` 一对一 invoke。
    #[test]
    fn every_command_is_namespaced_pool() {
        let body = production_src();
        let mut count = 0;
        for line in body.lines().filter(|l| l.contains("pub async fn")) {
            let name = line
                .split("pub async fn ")
                .nth(1)
                .unwrap()
                .split('(')
                .next()
                .unwrap()
                .to_string();
            assert!(name.starts_with("pool_"), "命令 {name} 少了 pool_ 前缀");
            count += 1;
        }
        assert!(count >= 10, "命令面比设计里窄了：{count} 个");
    }

    /// 判定视图就是右栏 `＋` 的全部依据：三种结果各一条，前端不再抄一遍表。
    #[test]
    fn decision_view_covers_the_three_outcomes() {
        use crate::app_config::AppType;
        let direct = DecisionView::of(&AppType::Claude.spec(), Wire::Anthropic);
        assert!(
            direct.can_assign && matches!(direct.outcome, super::super::decide::Outcome::Direct)
        );
        assert!(direct.reason_code.is_none() && direct.i18n_key.is_none());

        let routed = DecisionView::of(&AppType::Codex.spec(), Wire::Anthropic);
        assert!(routed.can_assign, "能指派，只是要经路由器");
        assert_eq!(routed.reason_code, Some("PROTOCOL_VIA_ROUTER"));
        assert_eq!(routed.i18n_key, Some("pool.reason.viaRouter"));

        let blocked = DecisionView::of(&AppType::WorkBuddy.spec(), Wire::Anthropic);
        assert!(
            !blocked.can_assign,
            "只走 chat 的 agent 接不了 anthropic 上游"
        );
        assert_eq!(blocked.reason_code, Some("PROTOCOL_UNSUPPORTED_NO_ROUTER"));

        // 能力未登记（上游明天新加的 agent）：仍然是显式拒绝，不猜。
        let unknown = crate::app_config::AppSpec {
            id: "hypothetical",
            additive: true,
            local_proxy: false,
            route_mode: false,
            stack: false,
        };
        let unregistered = DecisionView::of(&unknown, Wire::Anthropic);
        assert!(!unregistered.can_assign);
        assert_eq!(unregistered.reason_code, Some("CAPABILITY_UNKNOWN"));
    }

    // ─── pool_translate（T-72 / D-11）：编辑器复用上游表单的全部风险都在这三条 ───

    const FAKE_KEY: &str = "sk-****fake-not-a-real-key";
    const URL: &str = "https://192.0.2.10";

    fn entry(wire: Wire) -> PoolEntry {
        PoolEntry {
            id: "pool-demo".to_string(),
            name: "Demo Vendor".to_string(),
            base_url: URL.to_string(),
            api_key: FAKE_KEY.to_string(),
            wire,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: None,
            meta: serde_json::json!({}),
            sort_index: None,
            created_at: None,
        }
    }

    /// **两个方向互为逆运算**，而且三家方言各自都成立——除了一个写在这里的例外。
    ///
    /// 这是 D-11 那笔复用欠的债：编辑器把池条目灌进上游表单，用户改完再解回来。
    /// 中间任何一步"少带一样东西"，症状都是**保存之后地址或 Key 悄悄变了**——
    /// 那是最难查的一类 bug，所以要一条测试把三家方言钉住（不只是"有一家在"）。
    ///
    /// 例外是 codex 的地址：投影会把纯 origin 补成 `…/v1`（上游的 `config.toml` 要带
    /// 版本段，[super::project::normalize_codex_base_url]），回读因此带回来的是补过的
    /// 那一份。这条测试**不掩盖它**：期望值按方言各写一遍，再证第二遍不再变——
    /// "归一化"与"每次保存都漂一点"是两件不同的事，只有幂等那条能把它们分开。
    #[test]
    fn translating_out_and_back_loses_nothing_the_pool_cares_about() {
        use crate::app_config::AppType;
        // `want_url` 与 `want_lost` 按方言**各写一遍**，不取并集、不写"多半是空"：
        // 这两列就是这个测试要证的的全部东西。
        for (app_id, wire, want_url, want_lost) in [
            ("claude", Wire::Anthropic, URL, 0usize),
            ("codex", Wire::OpenAiResponses, "https://192.0.2.10/v1", 1),
            ("gemini", Wire::GeminiNative, URL, 1),
        ] {
            let app = AppType::from_str(app_id).expect("known agent");
            let out = translate_out_of(&entry(wire), &probe(&entry(wire), app_id), &app);
            let back = translate_in(&app, out["settingsConfig"].clone())
                .unwrap_or_else(|e| panic!("{app_id} 的方言解不回来：{e}"));
            assert_eq!(
                back["baseUrl"].as_str(),
                Some(want_url),
                "{app_id}: 地址在往返里变了"
            );
            assert_eq!(
                back["apiKey"].as_str(),
                Some(FAKE_KEY),
                "{app_id}: Key 在往返里丢了"
            );
            assert_eq!(
                back["wire"].as_str(),
                Some(wire.as_str()),
                "{app_id}: 协议被翻译改了"
            );
            // 装不进池的字段必须**被说出来**，不许静默丢（codec 那边同一句话）。
            // 那两个 1 都是**我们自己的模板**写进去的：codex 的 `model_reasoning_effort`
            // 与 gemini 的 `env.GEMINI_MODEL`（claude 的三个模型键反倒读得回来，因为
            // `codec` 认得它们）。回读时池里没有对应的列，于是这两家每次编辑都会提醒一次
            // "这几个字段留在 agent 侧"。听着烦，但比静默丢掉诚实——把它们接进
            // `override_json`（或让 translate_out 标出"这是模板写的，不是用户留下的"）
            // 是 T-73，不是把这条断言改成 0。
            assert_eq!(
                back["lost"].as_array().map(Vec::len),
                Some(want_lost),
                "{app_id}: 被留在 agent 侧却没被说出来的字段变了：{}",
                back["lost"]
            );

            // 第二遍：拿读回来的地址再走一遍同样的路，值不许再变。
            let mut round_two = entry(wire);
            round_two.base_url = want_url.to_string();
            let out2 = translate_out_of(&round_two, &probe(&round_two, app_id), &app);
            let back2 = translate_in(&app, out2["settingsConfig"].clone()).expect("round two");
            assert_eq!(
                back2["baseUrl"], back["baseUrl"],
                "{app_id}: 第二遍还在变 —— 那不是归一化，是每次保存都漂一点"
            );
        }
    }

    fn probe(entry: &PoolEntry, app_id: &str) -> super::super::model::Assignment {
        super::super::model::Assignment::probe(&entry.id, app_id)
    }

    /// `project()` 的薄封装，只为让上面那条不必手搓 `AppType` 之外的东西。
    fn translate_out_of(
        entry: &PoolEntry,
        assignment: &super::super::model::Assignment,
        app: &crate::app_config::AppType,
    ) -> serde_json::Value {
        let projected = super::super::project::project(
            entry,
            assignment,
            app,
            super::super::decide::Outcome::Direct,
        )
        .expect("project for the form");
        serde_json::json!({
            "settingsConfig": projected.provider.settings_config,
            "name": entry.name,
            "wire": entry.wire.as_str(),
        })
    }

    /// 读不出静态 Key 时必须**报码**，不能返回一个 Key 为空的半成品草稿：
    /// 那种草稿一旦保存，就把用户原有的 OAuth 凭据覆盖成空字符串。
    #[test]
    fn a_dialect_with_no_static_key_is_refused_with_its_code_first() {
        use crate::app_config::AppType;
        let app = AppType::from_str("claude").expect("claude");
        let err = translate_in(
            &app,
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": URL } }),
        )
        .expect_err("没有 Key 的方言不能进池");
        assert!(
            err.starts_with("NO_STATIC_KEY:"),
            "拒绝码必须在最前面，前端按前缀分支：{err}"
        );
    }

    /// D-23 起 19 家都有读取器：拿别的家的方言（claude 的 env）喂给 kimi，拒在
    /// 具体理由码（`NO_STATIC_KEY`）而不是 `NO_READER`——"有读取器但这一行读不出"。
    #[test]
    fn a_known_agent_with_the_wrong_dialect_is_refused_with_a_specific_reason() {
        use crate::app_config::AppType;
        let app = AppType::from_str("kimi").expect("kimi");
        let err = translate_in(
            &app,
            serde_json::json!({ "env": { "ANTHROPIC_BASE_URL": URL } }),
        )
        .expect_err("kimi 的读取器读不出 claude 的 env 形状");
        assert!(
            err.starts_with("NO_STATIC_KEY:"),
            "应当拒在 NO_STATIC_KEY：{err}"
        );
    }

    /// 池没有开关 → 每条碰我们自己两张表的命令都必须先 `ready`（建表，幂等）。
    /// 漏一条的症状不是报错而是第一屏一个 `no such table: provider_pool`，
    /// 所以这条用源码核对，不靠"跑到了才发现"。
    #[test]
    fn every_command_touching_our_tables_goes_through_ready() {
        let body = production_src();
        for name in [
            "pub async fn pool_list_entries",
            "pub async fn pool_all_assignments",
            "pub async fn pool_entry_holders",
            "pub async fn pool_providers_for_app",
            "pub async fn pool_create_entry",
            "pub async fn pool_update_entry",
            "pub async fn pool_delete_entry",
            "pub async fn pool_assign",
            "pub async fn pool_unassign",
            // 回填方向读 `provider_pool`（取条目），所以它也在这一列里
            "pub async fn pool_translate",
            "pub async fn pool_scan_providers",
            "pub async fn pool_adopt_providers",
            "pub async fn pool_auto_collect",
        ] {
            let fn_body = command_body(&body, name);
            assert!(fn_body.contains("ready("), "{name} 碰我们自己的表却没建表");
        }
    }

    /// 反向那一半：`pool_inventory` 是整条路径上唯一**一个字节都不写**的命令，
    /// 它不许顺手建表——建表就是写。它也是唯一"自有表还不存在时也成立"的命令，
    /// 所以右栏第一次挂载时它可以和别的查询同时发，谁先回来都一样。
    #[test]
    fn the_write_free_overview_never_touches_our_tables() {
        let fn_body = command_body(&production_src(), "pub async fn pool_inventory");
        for probe in ["ready(", "schema::", "ensure"] {
            assert!(
                !fn_body.contains(probe),
                "pool_inventory 应当一个字节都不写，函数体里却有 {probe:?}"
            );
        }
    }

    /// 取某个命令的函数体（到第一个独占一行的 `}` 为止）。测试都用它，避免六份
    /// 一样的 `find(..)+find("\n}")`。返回**自有字符串**：调用点常常直接传
    /// `production_src()` 这个临时值，借用的话就得每个调用点先绑一个 `let`。
    fn command_body(src: &str, name: &str) -> String {
        let start = src.find(name).expect("命令存在");
        let rest = &src[start..];
        let end = rest.find("\n}").expect("函数结束");
        rest[..end].to_string()
    }
}
