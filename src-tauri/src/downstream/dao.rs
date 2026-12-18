//! 两张自有表的读写（FR-1、FR-2、FR-6、FR-13）。
//!
//! 全部函数收 `&Connection`，不收 `&Database`：这样测试可以用
//! `Connection::open_in_memory()`（沿用 [database/tests.rs:188](../database/tests.rs) 的既有做法），
//! 生产侧由命令层用 `lock_conn!(db.conn)` 包一层。DAO 不知道锁的存在。

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::AppError;

use super::model::{looks_projected, new_pool_id, Assignment, PoolEntry, Wire};

/// 创建 / 更新入参。`id` 只在更新时用。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolEntryInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub wire: Wire,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub icon_color: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub website_url: Option<String>,
    #[serde(default)]
    pub sort_index: Option<i64>,
    /// 建这条目时选的是哪个厂商模板（上游表单交出来的 `presetId`，如 `"claude-7"`）。
    /// **只有 `create_entry` 认它**——模板在首次创建时就定下，之后不改（DEV-PLAN §11 D-13）。
    #[serde(default)]
    pub preset_id: Option<String>,
    /// 那个模板当时显示的名字（人看的）。和 `preset_id` 同一条规则：只在建的时候记。
    #[serde(default)]
    pub preset_name: Option<String>,
}

/// `pool_delete` 的返回（FR-13）：删除一个仍被指派的条目本身就是一次扇出，
/// 所以逐 agent 报告，不返回 `bool`。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReport {
    pub removed: String,
    /// 删除前解除的接线（agent id 列表，按 id 排序，方便断言）
    pub unassigned_from: Vec<String>,
}

fn bad(input: impl Into<String>) -> AppError {
    AppError::InvalidInput(input.into())
}

/// 仍被指派时的拒绝前缀码（见 [`delete_entry`]）。
/// 命令层把它原样传给前端，前端据此弹"逐名确认"。
pub const STILL_ASSIGNED_CODE: &str = "POOL_STILL_ASSIGNED";

/// 入参校验。规则很朴素，但每一条都对应一种真实故障：
/// - 空名字：右栏会出现无法辨认的一行，用户无法选它做修改对象；
/// - 非 http(s)：`base_url` 会进 env 与 TOML，`file://` / `javascript:` 一类不是供应商地址；
/// - 含空白或控制字符：多半是粘贴带进来的，会写出静默失效的配置；
/// - 自定义 id 不带 `pool-` 前缀：投影行的身份是**推导**出来的（`providers` 主键
///   `(id, app_type)`，agent 已在键里，见 model.rs 模块注释）。前缀一旦破了，
///   池条目就可能和某个用户自己建的供应商撞在同一个 id 上，"这行是谁的投影"
///   就又要靠可写坏的映射记录了——那正是 model.rs 开头决定要避免的事；
/// - 空 api_key：**允许**（本地网关可以不要 key），与"没填完"区分开由 UI 负责。
pub fn validate(input: &PoolEntryInput) -> Result<(), AppError> {
    if input.name.trim().is_empty() {
        return Err(bad("pool entry name must not be empty"));
    }
    if let Some(id) = input.id.as_deref().filter(|s| !s.trim().is_empty()) {
        if !looks_projected(id) {
            return Err(bad(
                "pool entry id must start with the pool- prefix so projected rows stay derivable",
            ));
        }
    }
    let url = input.base_url.trim();
    if url.is_empty() {
        return Err(bad("pool entry base_url must not be empty"));
    }
    if url.contains(char::is_whitespace) || url.chars().any(|c| c.is_control()) {
        return Err(bad(
            "pool entry base_url must not contain spaces or control characters",
        ));
    }
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(bad(
            "pool entry base_url must start with http:// or https://",
        ));
    }
    if input.api_key.contains(char::is_control) {
        return Err(bad(
            "pool entry api_key must not contain control characters",
        ));
    }
    Ok(())
}

pub fn list_entries(conn: &Connection) -> Result<Vec<PoolEntry>, AppError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM provider_pool ORDER BY sort_index IS NULL, sort_index, name",
            PoolEntry::SELECT_COLUMNS
        ))
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], PoolEntry::from_row)
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

pub fn get_entry(conn: &Connection, id: &str) -> Result<Option<PoolEntry>, AppError> {
    conn.query_row(
        &format!(
            "SELECT {} FROM provider_pool WHERE id = ?1",
            PoolEntry::SELECT_COLUMNS
        ),
        params![id],
        PoolEntry::from_row,
    )
    .optional()
    .map_err(|e| AppError::Database(e.to_string()))
}

/// 模板身份住在 `meta` 里，不加列：`provider_pool.meta` 本来就是"这条目的来历"那一格
/// （§4.11 收拢时从源行读出来的 `model` 也住在这儿）——加键不用迁移，加列要。
///
/// **只有 `create_entry` 调它。** `update_entry` 故意不调：模板在首次创建时就定下、之后不改
/// （DEV-PLAN §11 D-13），所以"编辑改不了模板"不是界面上少画一颗按钮，而是**写侧根本没有这条路**。
fn stamp_preset(mut meta: serde_json::Value, input: &PoolEntryInput) -> serde_json::Value {
    let Some(id) = input.preset_id.as_deref().map(str::trim) else {
        return meta;
    };
    if id.is_empty() {
        return meta;
    }
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("presetId".to_string(), serde_json::json!(id));
        let name = input
            .preset_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        obj.insert("presetName".to_string(), serde_json::json!(name));
    }
    meta
}

pub fn create_entry(conn: &Connection, input: PoolEntryInput) -> Result<PoolEntry, AppError> {
    validate(&input)?;
    if let Some(candidate) = input.id.as_deref() {
        if get_entry(conn, candidate)?.is_some() {
            return Err(bad("pool entry id already exists"));
        }
    }
    // 先算 meta：结构体字面量里 `id` 那一行会把 `input.id` 搬走，之后再 `&input` 就是部分搬运
    let meta = stamp_preset(serde_json::json!({}), &input);
    let entry = PoolEntry {
        id: input.id.unwrap_or_else(new_pool_id).trim().to_string(),
        name: input.name.trim().to_string(),
        base_url: input.base_url.trim().to_string(),
        api_key: input.api_key.clone(),
        wire: input.wire,
        category: input.category.clone(),
        icon: input.icon.clone(),
        icon_color: input.icon_color.clone(),
        notes: input.notes.clone(),
        website_url: input.website_url.clone(),
        meta,
        sort_index: input.sort_index,
        created_at: Some(chrono::Utc::now().timestamp_millis()),
    };
    conn.execute(
        "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, category, icon,
                                    icon_color, notes, website_url, meta, sort_index, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![
            entry.id,
            entry.name,
            entry.base_url,
            entry.api_key,
            entry.wire.as_str(),
            entry.category,
            entry.icon,
            entry.icon_color,
            entry.notes,
            entry.website_url,
            entry.meta.to_string(),
            entry.sort_index,
            entry.created_at
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(entry)
}

/// 更新一条池条目。**不接受模板身份**（`preset_id` / `preset_name` 在这里被忽略）：
/// 建的时候用哪个厂商模板定的，往后编辑就不换（D-13）。要换厂商 = 新建一条 + 把旧的收回。
pub fn update_entry(conn: &Connection, input: PoolEntryInput) -> Result<PoolEntry, AppError> {
    validate(&input)?;
    let id = input
        .id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| bad("update needs an entry id"))?;
    if get_entry(conn, &id)?.is_none() {
        return Err(bad(format!("unknown pool entry {id}")));
    }
    conn.execute(
        "UPDATE provider_pool SET name=?1, base_url=?2, api_key=?3, wire_protocol=?4, category=?5,
                icon=?6, icon_color=?7, notes=?8, website_url=?9, sort_index=?10
         WHERE id=?11",
        params![
            input.name.trim(),
            input.base_url.trim(),
            input.api_key,
            input.wire.as_str(),
            input.category,
            input.icon,
            input.icon_color,
            input.notes,
            input.website_url,
            input.sort_index,
            id
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    get_entry(conn, &id)?
        .ok_or_else(|| AppError::Database(format!("entry {id} vanished after update")))
}

pub fn assignments_for_entry(
    conn: &Connection,
    pool_id: &str,
) -> Result<Vec<Assignment>, AppError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM provider_assignment WHERE pool_id = ?1 ORDER BY app_id",
            Assignment::SELECT_COLUMNS
        ))
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map(params![pool_id], Assignment::from_row)
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

pub fn assignments_for_app(conn: &Connection, app_id: &str) -> Result<Vec<Assignment>, AppError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM provider_assignment WHERE app_id = ?1 AND enabled = 1 ORDER BY sort_index IS NULL, sort_index",
            Assignment::SELECT_COLUMNS
        ))
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map(params![app_id], Assignment::from_row)
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// **每一条**接线：不分 agent、也不看 `enabled`（[`assignments_for_app`] 两个条件都带）。
///
/// 顺序固定按 `(pool_id, app_id)`——调用方按位置断言时不会因为插入顺序而抖。
/// D-14 之后右栏是池自己的视图（切 agent 一个字节都不变），所以它读这一份。
pub fn all_assignments(conn: &Connection) -> Result<Vec<Assignment>, AppError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM provider_assignment ORDER BY pool_id, app_id",
            Assignment::SELECT_COLUMNS
        ))
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], Assignment::from_row)
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// 这个 agent 的 `providers` 表里此刻有哪些 `pool-` 开头的行。
///
/// T-70 要的就是这一份：接线行在、投影行没了（上游那条删除只管自己那张卡，
/// 我们的接线毫发无损地留在原地），读路径必须能认出这个不一致，右栏才不会继续
/// 显示一个"已指派"却点开空白的条目。**只读**，且只按前缀过滤——我们不 owns `providers`。
pub fn projected_ids_for_app(conn: &Connection, app_id: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id FROM providers WHERE app_type = ?1 AND id LIKE ?2")
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map(
            params![app_id, format!("{}%", super::model::PROJECTED_ID_PREFIX)],
            |row| row.get::<_, String>(0),
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// 爆炸半径（FR-5）：这个条目当前影响哪些 agent。名字在 UI 侧解析，这里只给 id。
pub fn blast_radius(conn: &Connection, pool_id: &str) -> Result<Vec<String>, AppError> {
    Ok(assignments_for_entry(conn, pool_id)?
        .into_iter()
        .map(|a| a.app_id)
        .collect())
}

/// 指派。幂等：重复指派同一 (pool, app) 不产生第二行，也不报错。
pub fn assign(conn: &Connection, pool_id: &str, app_id: &str) -> Result<Assignment, AppError> {
    if get_entry(conn, pool_id)?.is_none() {
        return Err(bad(format!("unknown pool entry {pool_id}")));
    }
    if app_id.trim().is_empty() {
        return Err(bad("assignment needs an agent id"));
    }
    conn.execute(
        "INSERT INTO provider_assignment (pool_id, app_id, enabled, override_json)
         VALUES (?1, ?2, 1, '{}')
         ON CONFLICT(pool_id, app_id) DO UPDATE SET enabled = 1",
        params![pool_id, app_id],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    assignment(conn, pool_id, app_id)?
        .ok_or_else(|| AppError::Database("assignment vanished after assign".to_string()))
}

pub fn unassign(conn: &Connection, pool_id: &str, app_id: &str) -> Result<bool, AppError> {
    // FR-6：删的只是接线。provider_pool 行与凭据一律不动，由调用方负责
    // 把该 agent 的投影行与 live 文件收拾干净。
    let n = conn
        .execute(
            "DELETE FROM provider_assignment WHERE pool_id = ?1 AND app_id = ?2",
            params![pool_id, app_id],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(n > 0)
}

pub fn set_projected_hash(
    conn: &Connection,
    pool_id: &str,
    app_id: &str,
    hash: &str,
) -> Result<(), AppError> {
    let n = conn
        .execute(
            "UPDATE provider_assignment SET projected_hash = ?3 WHERE pool_id = ?1 AND app_id = ?2",
            params![pool_id, app_id, hash],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    if n == 0 {
        return Err(bad(format!("no assignment {pool_id} → {app_id}")));
    }
    Ok(())
}

pub(crate) fn assignment(
    conn: &Connection,
    pool_id: &str,
    app_id: &str,
) -> Result<Option<Assignment>, AppError> {
    conn.query_row(
        &format!(
            "SELECT {} FROM provider_assignment WHERE pool_id = ?1 AND app_id = ?2",
            Assignment::SELECT_COLUMNS
        ),
        params![pool_id, app_id],
        Assignment::from_row,
    )
    .optional()
    .map_err(|e| AppError::Database(e.to_string()))
}

/// 删除池条目（FR-13 / AC-13.2）。
///
/// 仍被指派时**默认拒绝**并回 `AppError::Config` 带上名单，让 UI 先逐名问一遍；
/// 人类确认后才允许 `unassign_all = true`，那一步在同一事务里"先解除全部接线、
/// 再删条目"。确认之前不写任何东西；事务内任一步失败则整体回滚（不留半删状态）。
pub fn delete_entry(
    conn: &Connection,
    pool_id: &str,
    unassign_all: bool,
) -> Result<DeleteReport, AppError> {
    let held = assignments_for_entry(conn, pool_id)?;
    if !held.is_empty() && !unassign_all {
        let who: Vec<String> = held.iter().map(|a| a.app_id.clone()).collect();
        // 前缀是机器可读的码：上游 `AppError` 是上游文件，加不了新变体
        // （NFR-1 的五个受控触点已用满），所以约定用前缀，而不是让前端去猜句子。
        // DEV-PLAN §4.5 里写的 `AppError::PoolStillAssigned` 因此落地成这个前缀形式。
        return Err(AppError::Config(format!(
            "{STILL_ASSIGNED_CODE}: {}",
            who.join(", ")
        )));
    }

    // 原子性用 SAVEPOINT 实现，而不是 `conn.transaction(...)`：后者在 rusqlite 0.31
    // 里要 `&mut Connection`，而本模块所有函数都收 `&Connection`（见模块注释）。
    // SAVEPOINT 还有一层好处：调用方已经在事务里时它能正确嵌套。
    conn.execute_batch("SAVEPOINT downstream_pool_delete")
        .map_err(|e| AppError::Database(e.to_string()))?;

    match run_delete(conn, pool_id, &held) {
        Ok(unassigned) => {
            conn.execute_batch("RELEASE SAVEPOINT downstream_pool_delete")
                .map_err(|e| AppError::Database(e.to_string()))?;
            Ok(DeleteReport {
                removed: pool_id.to_string(),
                unassigned_from: unassigned,
            })
        }
        Err(err) => {
            // 回到 SAVEPOINT，然后释放它：半途失败不留"接线已删、条目还在"的状态
            conn.execute_batch("ROLLBACK TO SAVEPOINT downstream_pool_delete")
                .map_err(|e| AppError::Database(e.to_string()))?;
            conn.execute_batch("RELEASE SAVEPOINT downstream_pool_delete")
                .map_err(|e| AppError::Database(e.to_string()))?;
            Err(err)
        }
    }
}

fn run_delete(
    conn: &Connection,
    pool_id: &str,
    held: &[Assignment],
) -> Result<Vec<String>, AppError> {
    let ids: Vec<String> = held.iter().map(|a| a.app_id.clone()).collect();
    conn.execute(
        "DELETE FROM provider_assignment WHERE pool_id = ?1",
        params![pool_id],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    // D-23：这条条目身上还挂着"从哪些源行收拢而来"的映射（去重并集里被并进来的那些）。
    // 映射跟着条目一起走——留着悬空映射会让下次自动收拢以为那些源行"已收过"。
    conn.execute(
        "DELETE FROM provider_pool_source WHERE pool_id = ?1",
        params![pool_id],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    let n = conn
        .execute("DELETE FROM provider_pool WHERE id = ?1", params![pool_id])
        .map_err(|e| AppError::Database(e.to_string()))?;
    if n == 0 {
        return Err(bad(format!("unknown pool entry {pool_id}")));
    }
    Ok(ids)
}

/// 收拢迁移的入参（§4.11 规矩 1、§4.13）。
///
/// **Key 由 Rust 侧自己从源行读**（见 [`super::inventory::Candidate`] 只带掩码与指纹），
/// 所以这个结构体是后端内部构造的，不由前端提交——明文 Key 全程不过界（A-5）。
#[derive(Debug, Clone)]
pub struct AdoptInput {
    /// `"{源 app}:{源行 id}"`，写进 `provider_pool.source_key`（幂等判据）
    pub source_key: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub wire: Wire,
    /// 来源与"会丢什么"的记录（§4.12 的 `Loses` 落库处）
    pub meta: serde_json::Value,
}

/// 一次收拢的两种结局。**没有"第三种：悄悄建了第二条"**——这是幂等的全部意思。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Adopted {
    /// 新建了池条目。装箱是为了让这个枚举保持小：`Already` 那一支只有一个 String，
    /// 不装的话每个 `Adopted` 都按 `PoolEntry` 的体积算（clippy::large_enum_variant）。
    Created(Box<PoolEntry>),
    /// 这条源行以前就收拢过了，返回当时那条的 id
    Already { pool_id: String },
}

/// 一条源行 → 一条池条目。**只入池，不指派**（FR-1），因此不碰生效文件（I-3 不参与）。
pub fn adopt_entry(conn: &Connection, input: AdoptInput) -> Result<Adopted, AppError> {
    if input.source_key.trim().is_empty() {
        return Err(bad("adopt needs a source_key"));
    }
    // 校验规则与手工新建条目共用同一份，不分叉（validate 的注释里逐条写了为什么）
    validate(&PoolEntryInput {
        id: None,
        name: input.name.clone(),
        base_url: input.base_url.clone(),
        api_key: input.api_key.clone(),
        wire: input.wire,
        category: None,
        icon: None,
        icon_color: None,
        notes: None,
        website_url: None,
        sort_index: None,
        // 收拢来的条目没有"用了哪个厂商模板"这回事——它的来历记在 `source_key` 上
        preset_id: None,
        preset_name: None,
    })?;

    if let Some(pool_id) = source_mapping(conn, &input.source_key)? {
        return Ok(Adopted::Already { pool_id });
    }

    let entry = PoolEntry {
        id: new_pool_id(),
        name: input.name.trim().to_string(),
        base_url: input.base_url.trim().to_string(),
        api_key: input.api_key,
        wire: input.wire,
        category: None,
        icon: None,
        icon_color: None,
        notes: None,
        website_url: None,
        meta: input.meta,
        sort_index: None,
        created_at: Some(chrono::Utc::now().timestamp_millis()),
    };
    // 并发/重放兜底：`idx_pool_source` 是唯一索引，同一 source_key 的第二条插不进来。
    // 撞上唯一索引（并发两路同时收拢同一源行）时重查一次，按 Already 回去而不是报错。
    if let Err(err) = conn.execute(
        "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, category, icon,
                                    icon_color, notes, website_url, meta, sort_index, created_at,
                                    source_key)
         VALUES (?1,?2,?3,?4,?5,NULL,NULL,NULL,NULL,NULL,?6,NULL,?7,?8)",
        params![
            entry.id,
            entry.name,
            entry.base_url,
            entry.api_key,
            entry.wire.as_str(),
            entry.meta.to_string(),
            entry.created_at,
            input.source_key
        ],
    ) {
        if let Some(existing) = entry_by_source_key(conn, &input.source_key)? {
            return Ok(Adopted::Already {
                pool_id: existing.id,
            });
        }
        return Err(AppError::Database(err.to_string()));
    }
    Ok(Adopted::Created(Box::new(entry)))
}

/// 按来源查一条池条目（幂等判据；`source_key` 上有唯一索引）。
pub fn entry_by_source_key(
    conn: &Connection,
    source_key: &str,
) -> Result<Option<PoolEntry>, AppError> {
    conn.query_row(
        &format!(
            "SELECT {} FROM provider_pool WHERE source_key = ?1",
            PoolEntry::SELECT_COLUMNS
        ),
        params![source_key],
        PoolEntry::from_row,
    )
    .optional()
    .map_err(|e| AppError::Database(e.to_string()))
}

/// 这条源行被收拢到了哪条池条目。D-23 起有两个落点：`provider_pool.source_key`
/// （这条池条目"自己的"第一条源行，v2 起的列）与 `provider_pool_source`（同一身份去重
/// 并进来的其余源行）。两处都查，调用方不用知道是哪一种。
pub fn source_mapping(conn: &Connection, source_key: &str) -> Result<Option<String>, AppError> {
    if let Some(entry) = entry_by_source_key(conn, source_key)? {
        return Ok(Some(entry.id));
    }
    conn.query_row(
        "SELECT pool_id FROM provider_pool_source WHERE source_key = ?1",
        params![source_key],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| AppError::Database(e.to_string()))
}

/// 记下"这条源行与 `pool_id` 是同一份身份，已并进池里"。幂等（同 source_key 重放不改）。
pub fn record_source_mapping(
    conn: &Connection,
    source_key: &str,
    pool_id: &str,
    at: i64,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO provider_pool_source (source_key, pool_id, collected_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(source_key) DO UPDATE SET pool_id = excluded.pool_id",
        params![source_key, pool_id, at],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

/// 已经收拢过的全部源行键（两张落点的并集）。
pub fn collected_source_keys(
    conn: &Connection,
) -> Result<std::collections::HashSet<String>, AppError> {
    let mut out = std::collections::HashSet::new();
    let mut stmt = conn
        .prepare(
            "SELECT source_key FROM provider_pool WHERE source_key IS NOT NULL
             UNION
             SELECT source_key FROM provider_pool_source",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| AppError::Database(e.to_string()))?;
    for key in rows {
        out.insert(key.map_err(|e| AppError::Database(e.to_string()))?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downstream::schema;
    use serde_json::json;

    /// 所有测试跑在内存库上，绝不碰 `~/.cc-switch/`（NFR-7）。
    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            .unwrap();
        schema::ensure(&conn).unwrap();
        conn
    }

    /// 模板身份：建的时候记下（进 `meta`），**编辑改不动**——写侧没有这条路（D-13）。
    #[test]
    fn preset_identity_is_stamped_on_create_and_immutable_after() {
        let conn = db();

        let mut first = input("DeepSeek", "https://192.0.2.20");
        first.preset_id = Some("claude-7".to_string());
        first.preset_name = Some("DeepSeek".to_string());
        let created = create_entry(&conn, first).unwrap();
        assert_eq!(
            created.meta["presetId"].as_str(),
            Some("claude-7"),
            "建条目时选的模板要记进 meta，编辑页据此说'用的是哪一家的模板'"
        );
        assert_eq!(created.meta["presetName"].as_str(), Some("DeepSeek"));

        // 编辑：就算前端硬塞一个新模板身份，update 也不认（不是界面不给点，是写侧没这条路）
        let mut edited = input("DeepSeek 改名", "https://192.0.2.21");
        edited.id = Some(created.id.clone());
        edited.preset_id = Some("codex-3".to_string());
        edited.preset_name = Some("换成别家".to_string());
        let after = update_entry(&conn, edited).unwrap();
        assert_eq!(
            after.meta["presetId"].as_str(),
            Some("claude-7"),
            "编辑不许换模板（首次创建时确定）"
        );
        assert_eq!(after.meta["presetName"].as_str(), Some("DeepSeek"));
        assert_eq!(after.name, "DeepSeek 改名", "其余字段照改不误");
    }

    /// 没给模板身份时不许在 `meta` 里留出空键——空串和"没有"是两件事，
    /// 编辑页要靠这个键区分"没记过"与"记成了空"。
    #[test]
    fn no_preset_means_no_preset_keys_in_meta() {
        let conn = db();
        let blank = create_entry(&conn, input("Plain", "https://192.0.2.30")).unwrap();
        assert_eq!(blank.meta, serde_json::json!({}));
        let mut empty_str = input("Blank", "https://192.0.2.31");
        empty_str.preset_id = Some("   ".to_string());
        let spaced = create_entry(&conn, empty_str).unwrap();
        assert_eq!(spaced.meta, serde_json::json!({}), "空白 id 等于没给");
    }

    fn input(name: &str, url: &str) -> PoolEntryInput {
        PoolEntryInput {
            id: None,
            name: name.to_string(),
            base_url: url.to_string(),
            api_key: "sk-****fake-not-a-real-key".to_string(),
            wire: Wire::Anthropic,
            category: None,
            icon: None,
            icon_color: None,
            notes: None,
            website_url: None,
            sort_index: None,
            preset_id: None,
            preset_name: None,
        }
    }

    #[test]
    fn create_then_read_round_trips() {
        let conn = db();
        let created = create_entry(&conn, input("Demo", "https://192.0.2.10/v1")).unwrap();
        assert!(created.id.starts_with("pool-"));
        let read = get_entry(&conn, &created.id).unwrap().expect("readable");
        assert_eq!(read.name, "Demo");
        assert_eq!(read.base_url, "https://192.0.2.10/v1");
        assert_eq!(read.api_key, "sk-****fake-not-a-real-key");
        assert_eq!(read.wire, Wire::Anthropic);
        assert_eq!(list_entries(&conn).unwrap().len(), 1);
    }

    /// 前缀破了会怎样：投影行的身份就不再可推导，池条目会和用户自己建的供应商
    /// 撞在同一个 id 上。所以 `pool-` 前缀是校验规则，不是命名偏好。
    #[test]
    fn custom_ids_must_carry_the_pool_prefix() {
        let mut i = input("Demo", "https://192.0.2.10");
        i.id = Some("my-vendor".to_string());
        let err = validate(&i).expect_err("非 pool- 前缀必须拒");
        assert!(err.to_string().contains("pool-"), "文案要说清规矩：{err}");

        i.id = Some("pool-mine".to_string());
        assert!(validate(&i).is_ok(), "自带前缀就放行");
        i.id = None;
        assert!(
            validate(&i).is_ok(),
            "没给 id 时由 new_pool_id 生成，也带前缀"
        );
    }

    #[test]
    fn explicit_id_is_honored_and_conflict_refused() {
        let conn = db();
        let mut i = input("Demo", "https://192.0.2.10");
        i.id = Some("pool-fixed".to_string());
        create_entry(&conn, i.clone()).unwrap();
        let err = create_entry(&conn, i).expect_err("duplicate id must fail");
        assert!(err.to_string().contains("already exists"));
    }

    #[test]
    fn validation_refuses_the_ways_real_configs_break() {
        let conn = db();
        let cases = [
            (input("", "https://192.0.2.10"), "name"),
            (input("n", "  "), "base_url"),
            (input("n", "ftp://192.0.2.10"), "http"),
            (input("n", "192.0.2.10"), "http"),
            (input("n", "https://192.0.2.10 /v1"), "whitespace"),
            (input("n", "https://192.0.2.10\nevil"), "control"),
        ];
        for (bad_input, hint) in cases {
            let err = create_entry(&conn, bad_input).expect_err("must refuse");
            let msg = err.to_string();
            assert!(
                msg.contains(hint) || msg.contains("base_url") || msg.contains("name"),
                "case {hint}: {msg}"
            );
        }
        assert_eq!(
            list_entries(&conn).unwrap().len(),
            0,
            "nothing may be written"
        );
    }

    /// 空 api_key 是合法形态（本地网关无鉴权），不能被当成"没填完"。
    #[test]
    fn empty_api_key_is_allowed() {
        let conn = db();
        let mut i = input("Local gateway", "http://192.0.2.20:8080/v1");
        i.api_key = String::new();
        assert!(create_entry(&conn, i).is_ok());
    }

    #[test]
    fn update_changes_fields_and_needs_an_id() {
        let conn = db();
        let created = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        let mut i = input("Renamed", "https://198.51.100.7:5310/v1");
        i.id = Some(created.id.clone());
        i.wire = Wire::OpenAiResponses;
        let updated = update_entry(&conn, i).unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.wire, Wire::OpenAiResponses);

        let err = update_entry(&conn, input("x", "https://192.0.2.10")).unwrap_err();
        assert!(err.to_string().contains("id"));
        let mut ghost = input("x", "https://192.0.2.10");
        ghost.id = Some("pool-nope".to_string());
        assert!(update_entry(&conn, ghost)
            .unwrap_err()
            .to_string()
            .contains("unknown"));
    }

    #[test]
    fn assign_is_idempotent_and_lists_holders() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        assign(&conn, &e.id, "codex").unwrap();
        assign(&conn, &e.id, "codex").unwrap();
        assign(&conn, &e.id, "claude").unwrap();

        assert_eq!(blast_radius(&conn, &e.id).unwrap(), vec!["claude", "codex"]);
        assert_eq!(assignments_for_entry(&conn, &e.id).unwrap().len(), 2);
        let for_codex = assignments_for_app(&conn, "codex").unwrap();
        assert_eq!(for_codex.len(), 1);
        assert!(for_codex[0].enabled);
        assert_eq!(for_codex[0].override_json, json!({}));
    }

    #[test]
    fn assign_to_unknown_entry_is_refused() {
        let conn = db();
        assert!(assign(&conn, "pool-nope", "codex").is_err());
    }

    /// FR-6：收回不删凭据，重新指派不用重填 key。
    #[test]
    fn unassign_keeps_the_credential() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        assign(&conn, &e.id, "codex").unwrap();
        assert!(unassign(&conn, &e.id, "codex").unwrap());
        assert!(
            !unassign(&conn, &e.id, "codex").unwrap(),
            "second unassign is a no-op"
        );

        let kept = get_entry(&conn, &e.id).unwrap().expect("entry survives");
        assert_eq!(kept.api_key, "sk-****fake-not-a-real-key");
        assert_eq!(kept.base_url, "https://192.0.2.10");

        assign(&conn, &e.id, "codex").unwrap();
        assert_eq!(blast_radius(&conn, &e.id).unwrap(), vec!["codex"]);
    }

    #[test]
    fn set_projected_hash_needs_a_real_assignment() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        assert!(set_projected_hash(&conn, &e.id, "codex", "h1").is_err());
        assign(&conn, &e.id, "codex").unwrap();
        set_projected_hash(&conn, &e.id, "codex", "h1").unwrap();
        assert_eq!(
            assignments_for_entry(&conn, &e.id).unwrap()[0]
                .projected_hash
                .as_deref(),
            Some("h1")
        );
    }

    /// AC-13.2：仍被指派时默认拒绝，且拒绝时必须什么都没写。
    #[test]
    fn delete_refuses_while_assigned_and_writes_nothing() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        assign(&conn, &e.id, "codex").unwrap();
        assign(&conn, &e.id, "claude").unwrap();

        let err = delete_entry(&conn, &e.id, false).expect_err("must refuse");
        assert!(
            err.to_string().contains("claude") && err.to_string().contains("codex"),
            "refusal must name every holder: {err}"
        );
        assert!(get_entry(&conn, &e.id).unwrap().is_some());
        assert_eq!(assignments_for_entry(&conn, &e.id).unwrap().len(), 2);
    }

    #[test]
    fn delete_with_consent_removes_entry_and_all_wirings() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        assign(&conn, &e.id, "codex").unwrap();
        assign(&conn, &e.id, "claude").unwrap();

        let report = delete_entry(&conn, &e.id, true).unwrap();
        assert_eq!(report.removed, e.id);
        assert_eq!(report.unassigned_from, vec!["claude", "codex"]);
        assert!(get_entry(&conn, &e.id).unwrap().is_none());
        assert!(assignments_for_entry(&conn, &e.id).unwrap().is_empty());
    }

    #[test]
    fn delete_of_unheld_entry_needs_no_consent() {
        let conn = db();
        let e = create_entry(&conn, input("Demo", "https://192.0.2.10")).unwrap();
        let report = delete_entry(&conn, &e.id, false).unwrap();
        assert!(report.unassigned_from.is_empty());
        assert!(delete_entry(&conn, "pool-nope", false).is_err());
    }

    /// 列表顺序：显式 sort_index 在前，NULL 之后按名字。计数条与分母同源靠的是
    /// 同一个查询，所以顺序也要稳定（DEV-PLAN §4.6 的"计数同源"规则）。
    #[test]
    fn list_order_is_stable_and_null_sort_index_last() {
        let conn = db();
        for (name, sort) in [("Zeta", Some(1)), ("alpha", None), ("Beta", None)] {
            let mut i = input(name, "https://192.0.2.10");
            i.sort_index = sort;
            create_entry(&conn, i).unwrap();
        }
        let names: Vec<String> = list_entries(&conn)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["Zeta", "Beta", "alpha"]);
    }

    #[test]
    fn wire_protocol_survives_the_database_round_trip() {
        let conn = db();
        for w in [
            Wire::Anthropic,
            Wire::OpenAiChat,
            Wire::OpenAiResponses,
            Wire::GeminiNative,
        ] {
            let mut i = input(&format!("w-{w:?}"), "https://192.0.2.10");
            i.wire = w;
            let e = create_entry(&conn, i).unwrap();
            assert_eq!(get_entry(&conn, &e.id).unwrap().unwrap().wire, w);
        }
    }

    fn adopt(name: &str) -> AdoptInput {
        AdoptInput {
            source_key: "claude:hand-written-row".to_string(),
            name: name.to_string(),
            base_url: "https://192.0.2.10/v1".to_string(),
            api_key: "sk-****fake-not-a-real-key".to_string(),
            wire: Wire::Anthropic,
            meta: json!({ "source": "adopted", "lost": ["env.MY_TOGGLE"] }),
        }
    }

    /// 幂等是 AC-18.1 的后半句："再点一次重新扫描不产生第二批"。
    /// 判据是 `source_key`，不是名字或地址——用户会改名，源行 id 才是稳定的。
    #[test]
    fn adopting_the_same_source_row_twice_creates_exactly_one_entry() {
        let conn = db();
        let first = adopt_entry(&conn, adopt("第一次")).unwrap();
        let pool_id = match &first {
            Adopted::Created(entry) => entry.id.clone(),
            Adopted::Already { pool_id } => panic!("第一次应当新建，拿到 {pool_id}"),
        };
        let second = adopt_entry(&conn, adopt("改名了也没用")).unwrap();
        let reused = match second {
            Adopted::Created(_) => panic!("第二次不该再建一条"),
            Adopted::Already { pool_id } => pool_id,
        };
        assert_eq!(reused, pool_id);

        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "同一条源行不许长出第二条池条目");
        assert_eq!(
            entry_by_source_key(&conn, "claude:hand-written-row")
                .unwrap()
                .expect("按来源查得到")
                .id,
            pool_id
        );
    }

    /// 校验规则与手工新建共用一份：坏 base_url 的源行**不收**，而不是收进来再报错。
    #[test]
    fn adopt_reuses_the_same_validation_and_writes_nothing_when_it_refuses() {
        let conn = db();
        let mut row = adopt("坏地址");
        row.base_url = "file:///etc/passwd".to_string();
        assert!(adopt_entry(&conn, row).is_err());
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
    }

    /// "会丢什么"要能在条目上被读回来（§4.11 规矩 2 / AC-14 那条"说清丢了什么"）。
    #[test]
    fn adopted_entry_carries_its_provenance_and_lost_list() {
        let conn = db();
        let Adopted::Created(entry) = adopt_entry(&conn, adopt("一家")).unwrap() else {
            panic!("第一次应当新建");
        };
        let back = get_entry(&conn, &entry.id).unwrap().unwrap();
        assert_eq!(back.meta["source"], "adopted");
        assert_eq!(back.meta["lost"][0], "env.MY_TOGGLE");
        // source_key 不在 PoolEntry 的列里（它是查表键，不是条目内容），但仍存着
        let stored: String = conn
            .query_row(
                "SELECT source_key FROM provider_pool WHERE id = ?1",
                params![entry.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, "claude:hand-written-row");
    }
}
