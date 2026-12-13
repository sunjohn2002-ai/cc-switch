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
pub const DOWNSTREAM_SCHEMA_VERSION: i32 = 1;

/// 版本记录键。与上游 `settings` 共用一表，键名带 `downstream_` 前缀避免撞名。
pub const VERSION_KEY: &str = "downstream_schema_version";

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
  created_at    INTEGER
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
"#;

/// 建表并记录版本。**必须在 `Database::init()` 之后调用**：版本要写进上游的
/// `settings` 表，该表由上游 schema 创建。
///
/// 幂等：`CREATE TABLE IF NOT EXISTS` + UPSERT 版本键，重复调用无副作用。
/// 只碰上面两张表与 `settings` 里我们自己的那一行，不读不写 `providers`。
pub fn ensure(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch(DDL)
        .map_err(|e| AppError::Config(format!("provider pool schema failed: {e}")))?;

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
    fn ensure_creates_two_tables_and_one_index() {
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
                "provider_pool".to_string()
            ]
        );

        let idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_assign_app'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1);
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
}
