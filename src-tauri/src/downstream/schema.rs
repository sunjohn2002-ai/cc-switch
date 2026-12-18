//! Provider Pool 自有表（DEV-PLAN §4.2）。
//!
//! 两条不可谈判的边界：
//!
//! 1. **不占上游的 `SCHEMA_VERSION` 梯子**。上游用它做迁移并会在升级前自动备份
//!    （[mod.rs:61](../database/mod.rs) `SCHEMA_VERSION = 31`，[mod.rs:305](../database/mod.rs)）。
//!    我们若递增它，就等于替上游决定它的数据库长什么样，且每次上游加版本都要在这里
//!    改一行——冲突面正好落在最危险的文件上。版本写进 `settings` 的
//!    `downstream_schema_version`，与上游梯子在两个命名空间里。
//! 2. **不建指向 `providers` 的外键**。`providers` 是投影产物、可重建（I-2）；外键会把
//!    派生数据的生命周期反绑到源上，并让 FR-6（收回不等于删除凭据）无法实现。

use rusqlite::{params, Connection};

use crate::error::AppError;

/// 自有 schema 的版本。改表结构时递增，并在 [`ensure`] 里补对应的幂等迁移步骤。
pub const DOWNSTREAM_SCHEMA_VERSION: i32 = 3;

/// 版本记录键。与上游 `settings` 共用一表，键名带 `downstream_` 前缀避免撞名。
pub const VERSION_KEY: &str = "downstream_schema_version";

/// v1 → v2 加的列：收拢迁移的来源标记（§4.11 规矩 3 / §4.13）。
///
/// **为什么不存进 `providers.meta`**：那一列是上游的强类型 `ProviderMeta`，
/// 上游一次写回就会把我们不认识的键静默丢掉（§4.2）。来源必须存在只有我们碰的表里。
/// 值形如 `"claude:my-provider-id"`，"收拢过没有"因此是一次可索引的查表。
pub const SOURCE_KEY_COLUMN: &str = "source_key";

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS provider_pool (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  base_url      TEXT NOT NULL,
  api_key       TEXT NOT NULL,
  wire_protocol TEXT NOT NULL,
  category      TEXT,
  icon          TEXT,
  icon_color    TEXT,
  notes         TEXT,
  website_url   TEXT,
  meta          TEXT NOT NULL DEFAULT '{}',
  sort_index    INTEGER,
  created_at    INTEGER,
  source_key    TEXT
);

CREATE TABLE IF NOT EXISTS provider_assignment (
  pool_id             TEXT NOT NULL,
  app_id              TEXT NOT NULL,
  enabled             BOOLEAN NOT NULL DEFAULT 1,
  is_current          BOOLEAN NOT NULL DEFAULT 0,
  sort_index          INTEGER,
  in_failover_queue   BOOLEAN NOT NULL DEFAULT 0,
  override_json       TEXT NOT NULL DEFAULT '{}',
  projected_hash      TEXT,
  PRIMARY KEY (pool_id, app_id)
);

CREATE INDEX IF NOT EXISTS idx_assign_app ON provider_assignment(app_id, enabled);

CREATE TABLE IF NOT EXISTS provider_pool_source (
  source_key   TEXT PRIMARY KEY,
  pool_id      TEXT NOT NULL,
  collected_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_pool_source_map ON provider_pool_source(pool_id);
"#;

/// 建表并记录版本。**必须在 `Database::init()` 之后调用**：版本要写进上游的
/// `settings` 表，该表由上游 schema 创建。
///
/// 幂等：`CREATE TABLE IF NOT EXISTS` + 补列 + UPSERT 版本键，重复调用无副作用。
/// 只碰上面三张自有表与 `settings` 里我们自己的那一行，不读不写 `providers`。
///
/// v2 → v3 加的是 `provider_pool_source`（D-23）：一条池条目可以被多个 agent 的源行
/// 收拢而来（去重并集），同一份身份的后续源行记在这里，而不是撞 `provider_pool.source_key`
/// 的唯一索引。它是一条纯新增表，`CREATE TABLE IF NOT EXISTS` 对 v1/v2 老库同样幂等。
pub fn ensure(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch(DDL)
        .map_err(|e| AppError::Config(format!("provider pool schema failed: {e}")))?;

    // 老库（v1 建的表）不会从 CREATE TABLE IF NOT EXISTS 得到新列，显式补一次。
    add_column_if_missing(conn, "provider_pool", SOURCE_KEY_COLUMN, "TEXT")?;
    // 补完列才建索引：v1 库里的 `provider_pool` 没有 source_key，索引若写在 DDL 里
    // 会让整个 ensure 在补列之前就失败。
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_pool_source ON provider_pool(source_key);",
    )
    .map_err(|e| AppError::Config(format!("provider pool index failed: {e}")))?;

    // 明确依赖上游 settings 表：缺表时给出可行动的错误，而不是让调用方看到
    // "no such table: settings" 这种无从下手的消息。
    if !table_exists(conn, "settings")? {
        return Err(AppError::Config(
            "provider pool schema must run after the upstream schema init (settings table missing)"
                .to_string(),
        ));
    }

    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![VERSION_KEY, DOWNSTREAM_SCHEMA_VERSION.to_string()],
    )
    .map_err(|e| AppError::Config(format!("provider pool version write failed: {e}")))?;

    Ok(())
}

/// 已安装的自有 schema 版本；从未建过表时为 `None`。
///
/// 生产侧今天没人读它——原先唯一的读者是 `pool_status` 那个诊断字段，随总开关一起删了
/// （DEV-PLAN §11 D-9）。留着是因为本模块与 `integration_tests` 都要拿它断言；标成
/// `#[cfg(test)]` 而不是删掉或留着当死码：**"只有测试在用"在生产构建里就该看得见**，
/// 这正是 `cargo clippy --lib`（不带 `--tests`）在场的原因（§13.20）。
#[cfg(test)]
pub fn installed_version(conn: &Connection) -> Option<i32> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![VERSION_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|v| v.parse::<i32>().ok())
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, AppError> {
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![name],
            |row| row.get(0),
        )
        .map_err(|e| AppError::Config(format!("sqlite_master query failed: {e}")))?;
    Ok(n > 0)
}

/// 缺列才 `ADD COLUMN`。
///
/// 上游 schema 用的是 rusqlite 的 `Migration` 表（[database/schema.rs](../database/schema.rs)），
/// 我们不复用那张表：迁移历史一旦共享，"我们的列"就会被记进上游的迁移账本里，
/// 而 NFR-2 要求我们不动上游那套记账。自有版本记在 `settings`，补列靠这里幂等重放。
fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    decl: &str,
) -> Result<(), AppError> {
    let exists: bool = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| AppError::Config(format!("table_info({table}) failed: {e}")))?
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| AppError::Config(format!("table_info({table}) query failed: {e}")))?
        .filter_map(|item| item.ok())
        .any(|name| name == column);
    if exists {
        return Ok(());
    }
    conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))
        .map_err(|e| AppError::Config(format!("add column {table}.{column} failed: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 镜像上游 settings 的真实结构（[schema.rs:173](../database/schema.rs)：
    /// `CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT)`）。
    /// 测试用内存库，绝不碰 `~/.cc-switch/`（NFR-7）。
    fn conn_with_upstream_settings() -> Connection {
        let conn = Connection::open_in_memory().expect("open memory db");
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            .expect("create settings");
        conn
    }

    #[test]
    fn ensure_creates_three_tables_and_their_indexes() {
        let conn = conn_with_upstream_settings();
        ensure(&conn).expect("first ensure");

        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'provider_%' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            tables,
            vec![
                "provider_assignment".to_string(),
                "provider_pool".to_string(),
                "provider_pool_source".to_string()
            ]
        );

        for index in ["idx_assign_app", "idx_pool_source_map"] {
            let idx: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name=?1",
                    params![index],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(idx, 1, "缺索引 {index}");
        }
    }

    /// 幂等是 I-2 的一部分：第二次启动、以及每次同步上游后重跑，都必须无事发生。
    #[test]
    fn ensure_is_idempotent_and_preserves_rows() {
        let conn = conn_with_upstream_settings();
        ensure(&conn).expect("first ensure");
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol)
             VALUES ('p1','Demo','https://192.0.2.10/v1','sk-****fake','openai_chat')",
            [],
        )
        .unwrap();

        ensure(&conn).expect("second ensure");
        ensure(&conn).expect("third ensure");

        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "re-running ensure must not duplicate or drop rows");
    }

    /// 自有版本不得占用上游梯子：上游用 `PRAGMA user_version` 记账
    /// （[mod.rs:305](../database/mod.rs)），我们碰它就等于冒充上游的迁移。
    #[test]
    fn ensure_does_not_touch_upstream_user_version() {
        let conn = conn_with_upstream_settings();
        conn.pragma_update(None, "user_version", 31).unwrap();

        ensure(&conn).expect("ensure");

        let uv: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            uv, 31,
            "downstream schema must not move SCHEMA_VERSION bookkeeping"
        );
        assert_eq!(installed_version(&conn), Some(DOWNSTREAM_SCHEMA_VERSION));
    }

    /// 上游 schema 还没建 settings 表时，必须报可行动的错误，而不是 "no such table"。
    #[test]
    fn ensure_refuses_without_upstream_settings_table() {
        let conn = Connection::open_in_memory().unwrap();
        let err = ensure(&conn).expect_err("must refuse");
        assert!(
            err.to_string().contains("after the upstream schema init"),
            "error should name the fix, got: {err}"
        );
        // 建表已经发生（DDL 在前），但版本没写：此时功能仍视为未启用
        assert_eq!(installed_version(&conn), None);
    }

    #[test]
    fn installed_version_is_none_on_a_untouched_database() {
        let conn = conn_with_upstream_settings();
        assert_eq!(installed_version(&conn), None);
    }

    /// v1 库升上来：补 `source_key` 列、建唯一索引、**已有条目一条不许少**。
    /// 这条测试是"补列而不是重建表"的凭据——重建表会洗掉用户的池（§13.17 里
    /// 上游整库镜像干的就是这件事，我们不该对自己人干同样的事）。
    #[test]
    fn upgrading_a_v1_database_adds_the_column_and_keeps_every_row() {
        let conn = conn_with_upstream_settings();
        conn.execute_batch(
            "CREATE TABLE provider_pool (
               id TEXT PRIMARY KEY, name TEXT NOT NULL, base_url TEXT NOT NULL,
               api_key TEXT NOT NULL, wire_protocol TEXT NOT NULL, category TEXT,
               icon TEXT, icon_color TEXT, notes TEXT, website_url TEXT,
               meta TEXT NOT NULL DEFAULT '{}', sort_index INTEGER, created_at INTEGER);
             CREATE TABLE provider_assignment (
               pool_id TEXT NOT NULL, app_id TEXT NOT NULL,
               enabled BOOLEAN NOT NULL DEFAULT 1, is_current BOOLEAN NOT NULL DEFAULT 0,
               sort_index INTEGER, in_failover_queue BOOLEAN NOT NULL DEFAULT 0,
               override_json TEXT NOT NULL DEFAULT '{}', projected_hash TEXT,
               PRIMARY KEY (pool_id, app_id));
             CREATE INDEX idx_assign_app ON provider_assignment(app_id, enabled);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol)
             VALUES ('pool-old','旧条目','https://192.0.2.10/v1','sk-****fake','anthropic')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('downstream_schema_version','1')",
            [],
        )
        .unwrap();

        ensure(&conn).expect("upgrade from v1");
        assert_eq!(installed_version(&conn), Some(DOWNSTREAM_SCHEMA_VERSION));

        let source_key: Option<String> = conn
            .query_row(
                "SELECT source_key FROM provider_pool WHERE id = 'pool-old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            source_key, None,
            "老条目没有来源，读回来应是 NULL 而不是报错"
        );

        let idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_pool_source'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1, "唯一索引要在补列之后建起来");

        // 再跑一次仍然无事（升级路径也要幂等）
        ensure(&conn).expect("second upgrade run");
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// 唯一索引只管非 NULL 的来源键：手工建的条目（source_key 为 NULL）可以有多少条有多少条。
    #[test]
    fn the_source_key_index_allows_many_rows_without_one() {
        let conn = conn_with_upstream_settings();
        ensure(&conn).unwrap();
        for i in 0..3 {
            conn.execute(
                "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol)
                 VALUES (?1,'n','https://192.0.2.10','sk-****fake','anthropic')",
                params![format!("pool-{i}")],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, source_key)
             VALUES ('pool-a','n','https://192.0.2.10','sk-****fake','anthropic','claude:x')",
            [],
        )
        .unwrap();
        let dup = conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, source_key)
             VALUES ('pool-b','n','https://192.0.2.10','sk-****fake','anthropic','claude:x')",
            [],
        );
        assert!(dup.is_err(), "同一条源行插第二次必须被唯一索引挡住");
    }
}
