//! Provider Pool 的命令层（DEV-PLAN §4.1 受控触点 1 的另一半）。
//!
//! 这一层只做三件事：取状态、挡 kill switch、把 `AppError` 变成前端拿得到的字符串
//! （仓库里所有命令都是 `Result<T, String>`，这里跟着上游走）。业务规则一律不在这里：
//! 判定在 [`super::decide`]，写在库里在 [`super::dao`]，三层生效在 [`super::service`]。
//!
//! ## 建表发生在哪里
//!
//! **不在启动路径上。** 本模块没有 `setup` 钩子、不在 `lib.rs` 的启动序列里跑任何东西：
//! 只有当某个 pool_* 命令真的被调用时，写侧才会 `schema::ensure`（幂等，只碰我们自己的
//! 两张表与一个带前缀的 settings 键）。这样在右栏画出来之前、在用户没点"启用"之前，
//! `~/.cc-switch/cc-switch.db` 一个字节都不会因为这条分支而改变。
//!
//! ## kill switch
//!
//! [`crate::downstream::pool_enabled`] 关闭时：读命令返回空、写命令拒绝（NFR-4 / AC-10.1）。
//! 打开它只有一个入口——[`pool_set_enabled`]，也就是将来右栏顶部那个开关。

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::store::AppState;

use super::dao::{self, DeleteReport, PoolEntryInput};
use super::inventory::{self, AdoptReport, Inventory, ScanReport};
use super::model::{Assignment, PoolEntry, Wire};
use super::service::{self, ApplyOutcome, FanoutReport};
use super::{pool_enabled, schema, set_pool_enabled};

/// 前端渲染右栏顶部要的一次读到的全部状态。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolStatus {
    pub enabled: bool,
    /// 我们自己的两张表装好了没（`settings.downstream_schema_version`）
    pub schema_installed: Option<i32>,
    /// 上游梯子当前值，只用于诊断展示。**我们永远不写它**（NFR-2）。
    pub upstream_schema_version: i32,
}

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

/// 读一下 kill switch。单独一个函数是为了让锁在返回前一定放开：
/// 命令体里紧接着还要再取一次锁，`if !pool_enabled(&conn_of(..))` 那种写法把守卫
/// 留在条件表达式里，将来改成 `if let` 或换 edition 就会自锁。
fn enabled(state: &AppState) -> bool {
    pool_enabled(&conn_of(state))
}

/// 状态读命令**不受 kill switch 影响**：顶部那个开关本身要能画出来，
/// 就得先知道现在是开着还是关着。
fn read_status(state: &AppState) -> PoolStatus {
    let conn = conn_of(state);
    PoolStatus {
        enabled: pool_enabled(&conn),
        schema_installed: schema::installed_version(&conn),
        upstream_schema_version: crate::database::SCHEMA_VERSION,
    }
}

#[tauri::command]
pub async fn pool_status(state: State<'_, AppState>) -> Result<PoolStatus, String> {
    Ok(read_status(&state))
}

/// 开 / 关这个功能。开之前先把两张表建好（幂等），所以手工把 settings 键写成
/// `true` 但表不存在的那种半吊子状态，在这里被一次性收拾干净。
#[tauri::command]
pub async fn pool_set_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<PoolStatus, String> {
    if enabled {
        let conn = conn_of(&state);
        schema::ensure(&conn).map_err(err_text)?;
    }
    {
        let conn = conn_of(&state);
        set_pool_enabled(&conn, enabled).map_err(err_text)?;
    }
    // 不 `pool_status(state).await`：在 async 命令里 await 另一个命令会让这把库锁
    // 的存活期跨过快照点，编译器直接判定 future 不是 Send。读状态本来就是同步的。
    Ok(read_status(&state))
}

/// 写侧闸门。关掉时任何写命令都被拒（NFR-4 / AC-10.1）。
///
/// 判据与"读"分开成一个纯函数，是为了让这条 AC 能脱开 `AppState` 测：
/// 造一个 `AppState` 要碰真实的配置目录，而 NFR-7 不许测试碰 `~/.cc-switch/`。
fn write_gate(enabled: bool) -> Result<(), String> {
    if enabled {
        Ok(())
    } else {
        Err("Provider Pool 未启用".to_string())
    }
}

/// 关掉时读命令返回空列表而不是报错（见各读命令开头那句 `if !enabled(..)`）：
/// 右栏在功能关闭时的正确样子就是"这一栏不存在"。

#[tauri::command]
pub async fn pool_list_entries(state: State<'_, AppState>) -> Result<Vec<PoolEntry>, String> {
    if !enabled(&state) {
        return Ok(Vec::new());
    }
    let conn = conn_of(&state);
    dao::list_entries(&conn).map_err(err_text)
}

/// 点名效应（FR-7）：这个条目被哪些 agent 持有。删除确认框要原样列出这份名单。
#[tauri::command]
pub async fn pool_entry_holders(
    state: State<'_, AppState>,
    pool_id: String,
) -> Result<Vec<String>, String> {
    if !enabled(&state) {
        return Ok(Vec::new());
    }
    let conn = conn_of(&state);
    dao::blast_radius(&conn, &pool_id).map_err(err_text)
}

/// 某个 agent 现在挂着哪些池条目（右栏中间那一列的数据源）。
#[tauri::command]
pub async fn pool_providers_for_app(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<Assignment>, String> {
    if !enabled(&state) {
        return Ok(Vec::new());
    }
    // 不认识这个 agent 就报错：右栏只会用认识的 id 来问，问到不认识的是调用方的 bug
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    let conn = conn_of(&state);
    dao::assignments_for_app(&conn, app.spec().id).map_err(err_text)
}

/// 新建条目：**只入池，不指派**（FR-1）。指派是另一只手的事（[`pool_assign]`）。
#[tauri::command]
pub async fn pool_create_entry(
    state: State<'_, AppState>,
    input: PoolEntryInput,
) -> Result<PoolEntry, String> {
    write_gate(enabled(&state))?;
    let conn = conn_of(&state);
    schema::ensure(&conn).map_err(err_text)?;
    dao::create_entry(&conn, input).map_err(err_text)
}

/// 编辑条目 → 同一次调用里扇出到每个持有者（FR-11 / AC-11.1）。
/// 返回逐 agent 的四态报告：界面把它原样画出来，不做二次解释。
#[tauri::command]
pub async fn pool_update_entry(
    state: State<'_, AppState>,
    input: PoolEntryInput,
) -> Result<FanoutReport, String> {
    write_gate(enabled(&state))?;
    let entry = {
        let conn = conn_of(&state);
        schema::ensure(&conn).map_err(err_text)?;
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
    write_gate(enabled(&state))?;
    let conn = conn_of(&state);
    dao::delete_entry(&conn, &pool_id, unassign_all.unwrap_or(false)).map_err(err_text)
}

/// 指派（FR-3）：接线 + 立刻投影成这个 agent 的一行。
#[tauri::command]
pub async fn pool_assign(
    state: State<'_, AppState>,
    pool_id: String,
    app_type: String,
) -> Result<ApplyOutcome, String> {
    write_gate(enabled(&state))?;
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    {
        let conn = conn_of(&state);
        schema::ensure(&conn).map_err(err_text)?;
        dao::assign(&conn, &pool_id, app.spec().id).map_err(err_text)?;
    }
    service::apply_to_one_app(&state, &pool_id, app.spec().id).map_err(err_text)
}

/// 能不能指派：右栏画 `＋` / `🔒` 之前问一次，不要自己抄一份判定表（I-8）。
///
/// 参数是 `(app_type, wire)` 而不是 `(app_type, pool_id)`，为的是**完全不碰库**：
/// 新建条目还没入库时也要能先问"这家能不能给 Codex 用"，而且 kill switch 关闭、
/// 我们自己的表还没建起来时这条命令依然成立。判定本身是纯函数（[`super::decide`]）。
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
    write_gate(enabled(&state))?;
    let app = AppType::from_str(&app_type).map_err(err_text)?;
    service::unassign(&state, &pool_id, app.spec().id).map_err(err_text)
}

// ─── 存量收拢（DEV-PLAN §4.11 / §4.13）─────────────────────────────────────

/// 存量供应商的**计数**总览。**不受 kill switch 挡，而且一个字节都不写**
/// （AC-18.1）。理由与 `pool_status` 不受挡是同一条：右栏那块关闭态的说明板要能
/// 说出"检测到 N 家原版供应商"，用户才谈得上点"启用并收拢"。
///
/// 返回里**没有任何名字、地址、Key**——只有计数。第一句人话因此不会先泄露什么。
#[tauri::command]
pub async fn pool_inventory(state: State<'_, AppState>) -> Result<Inventory, String> {
    let conn = conn_of(&state);
    inventory::inventory(&conn).map_err(err_text)
}

/// 收拢候选清单（带掩码 Key、来源、会丢什么）。**受写闸门挡**：这一份要把明文
/// 地址与 Key 指纹送到前端，就得先承认这个功能是开着的。
///
/// 第一次调用会写一把 Key 指纹用的盐（`settings.pool.key_salt`），这是它必须在
/// 闸门后面的另一个理由。
#[tauri::command]
pub async fn pool_scan_providers(
    state: State<'_, AppState>,
) -> Result<ScanReport, String> {
    write_gate(enabled(&state))?;
    let conn = conn_of(&state);
    schema::ensure(&conn).map_err(err_text)?;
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
    write_gate(enabled(&state))?;
    let db = state.db.clone();
    let backup = tauri::async_runtime::spawn_blocking(move || db.backup_database_file())
        .await
        .map_err(|e| format!("备份任务未跑完：{e}"))?
        .map_err(err_text)?;
    if backup.is_none() {
        // 主库都不存在就收拢，等于在没有回滚点的情况下写凭据
        return Err("数据库文件不存在，未做备份，收拢取消".to_string());
    }

    let conn = conn_of(&state);
    schema::ensure(&conn).map_err(err_text)?;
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

    /// AC-10.1 的写侧一半：功能关闭时每个写命令都被拒。
    /// 判据是纯函数，所以这条测试不碰 `AppState`、也就不会碰 `~/.cc-switch/`（NFR-7）。
    #[test]
    fn write_gate_refuses_when_the_switch_is_off() {
        let err = write_gate(false).expect_err("关闭时必须拒写");
        assert!(err.contains("未启用"), "文案要能看懂是没启用：{err}");
        assert!(write_gate(true).is_ok());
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
    /// 读命令必须在关闭状态下也能被调用（顶部那个开关与首次运行那张卡都要先画得出来）。
    /// 用源码核对：这两个命令的函数体里都不许有写闸门。
    #[test]
    fn the_ungated_read_commands_stay_ungated() {
        let body = production_src();
        for name in ["pub async fn pool_status", "pub async fn pool_inventory"] {
            let start = body.find(name).expect("命令存在");
            let rest = &body[start..];
            let end = rest.find("\n}").expect("函数结束");
            let fn_body = &rest[..end];
            assert!(
                !fn_body.contains("write_gate"),
                "{name} 自己不能被开关挡住"
            );
        }
    }

    /// 反向那半：**送明文地址与 Key 指纹出去的命令必须在闸门后面**（A-5 / NFR-4）。
    #[test]
    fn the_commands_that_reach_for_credentials_are_gated() {
        let body = production_src();
        for name in [
            "pub async fn pool_scan_providers",
            "pub async fn pool_adopt_providers",
        ] {
            let start = body.find(name).expect("命令存在");
            let rest = &body[start..];
            let end = rest.find("\n}").expect("函数结束");
            assert!(
                rest[..end].contains("write_gate"),
                "{name} 会把凭据相关信息送到前端，必须有写闸门"
            );
        }
    }
}
