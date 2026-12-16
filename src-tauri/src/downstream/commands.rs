//! Provider Pool 的命令层（DEV-PLAN §4.1 受控触点 1 的另一半）。
//!
//! 这一层只做两件事：取库连接、把 `AppError` 变成前端拿得到的字符串（仓库里所有命令
//! 都是 `Result<T, String>`，这里跟着上游走）。业务规则一律不在这里：判定在
//! [`super::decide`]，写在库里在 [`super::dao`]，三层生效在 [`super::service`]。
//!
//! ## 建表发生在哪里
//!
//! **不在启动路径上。** 本模块没有 `setup` 钩子、不在 `lib.rs` 的启动序列里跑任何东西：
//! 只有当某个 pool_* 命令真的被调用时，才在命令体里 `schema::ensure`（幂等，只碰我们自己
//! 的两张表与带命名空间的 settings 键）。读命令现在也 ensure——池没有开关、右栏一进来就
//! 查条目，表必须先在那里，否则第一屏就是一个"no such table"。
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
use super::inventory::{self, AdoptReport, Inventory, ScanReport};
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

/// 某个 agent 现在挂着哪些池条目（右栏中间那一列的数据源）。
#[tauri::command]
pub async fn pool_providers_for_app(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<Assignment>, String> {
    // 不认识这个 agent 就报错：右栏只会用认识的 id 来问，问到不认识的是调用方的 bug
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    let conn = ready(&state)?;
    dao::assignments_for_app(&conn, app.spec().id).map_err(err_text)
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
#[tauri::command]
pub async fn pool_assign(
    state: State<'_, AppState>,
    pool_id: String,
    app_type: String,
) -> Result<ApplyOutcome, String> {
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    {
        let conn = ready(&state)?;
        dao::assign(&conn, &pool_id, app.spec().id).map_err(err_text)?;
    }
    service::apply_to_one_app(&state, &pool_id, app.spec().id).map_err(err_text)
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

        let blocked = DecisionView::of(&AppType::Kimi.spec(), Wire::Anthropic);
        assert!(!blocked.can_assign, "未登记的 agent 不能指派");
        assert_eq!(blocked.reason_code, Some("CAPABILITY_UNKNOWN"));
    }
    /// 池没有开关 → 每条碰我们自己两张表的命令都必须先 `ready`（建表，幂等）。
    /// 漏一条的症状不是报错而是第一屏一个 `no such table: provider_pool`，
    /// 所以这条用源码核对，不靠"跑到了才发现"。
    #[test]
    fn every_command_touching_our_tables_goes_through_ready() {
        let body = production_src();
        for name in [
            "pub async fn pool_list_entries",
            "pub async fn pool_entry_holders",
            "pub async fn pool_providers_for_app",
            "pub async fn pool_create_entry",
            "pub async fn pool_update_entry",
            "pub async fn pool_delete_entry",
            "pub async fn pool_assign",
            "pub async fn pool_unassign",
            "pub async fn pool_scan_providers",
            "pub async fn pool_adopt_providers",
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
