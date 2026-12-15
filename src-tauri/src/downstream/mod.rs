//! 下游分支自有功能的中立目录（Provider Pool，PLAN §3 / DEV-PLAN §4.1）。
//!
//! 这个目录存在的理由是 NFR-1：自有代码 ≥90% 落在新增文件里，上游文件只留
//! `lib.rs` 的 `mod downstream;` 与 `generate_handler!` 末尾两处加性改动
//! （受控触点 1）。本目录不改上游表结构、不占 `SCHEMA_VERSION` 梯子（版本写进
//! `settings.downstream_schema_version`），也不自建 live 写入路径（I-3：所有生效
//! 文件写入都必须走 `services::provider::live::sync_current_to_live`）。
//!
//! I-3 有一个必须先看清的例外：**某个 agent 处于路由模式时，它的生效文件归上游的
//! `mode::controller` 写**（内容是本地代理地址），`sync_current_to_live` 那时不是
//! 生效文件的作者。我们的漂移检测照常能读文件，但"改完 L1 立刻读文件验证生效"这类
//! 断言在那个模式下不成立（DEV-PLAN §13.12）。今天没有任何一条路径会把 agent 推进
//! 路由模式（[`router`] 只是登记表，没有写路径）。
//!
//! ## 一刀开关
//!
//! [`pool_enabled`] 是 kill switch，缺键即关闭。关闭时本模块的读路径返回空、
//! 写路径拒绝，既有 19 个 editor 与切换行为与今天完全一致（NFR-4 / AC-10.1）。
//! 默认关闭是刻意的：一个把凭据集中起来的功能，不该在用户没点头之前就改变行为。

pub mod codec;
pub mod commands;
pub mod dao;
pub mod decide;
pub mod inventory;
pub mod model;
pub mod project;
pub mod router;
pub mod schema;
pub mod service;

/// NFR-7：临时 HOME + 内存库，断言磁盘上的生效文件（L2 / I-7 / 漂移）。
/// 单元测试证不了"用户打开配置文件看得见的那份"，所以单独一份集成测试。
#[cfg(test)]
mod integration_tests;

use rusqlite::{params, Connection};

/// kill switch 的 settings key。带前缀写进上游 `settings` 表，避免与上游将来
/// 可能新增的同名键互相踩踏。
pub const POOL_ENABLED_KEY: &str = "pool.downstream_enabled";

/// 读 kill switch。缺键、空值、坏值一律按关闭处理。
pub fn pool_enabled(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![POOL_ENABLED_KEY],
        |row| row.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
    .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on"))
    .unwrap_or(false)
}

/// 写 kill switch。`true` 之前必须先跑过 [`schema::ensure`]，否则功能开着但表不存在。
pub fn set_pool_enabled(conn: &Connection, enabled: bool) -> Result<(), crate::error::AppError> {
    if enabled && schema::installed_version(conn).is_none() {
        return Err(crate::error::AppError::Config(
            "provider pool tables are not installed; refusing to enable".to_string(),
        ));
    }
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![POOL_ENABLED_KEY, if enabled { "true" } else { "false" }],
    )
    .map_err(|e| crate::error::AppError::Config(format!("pool switch write failed: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)")
            .unwrap();
        conn
    }

    #[test]
    fn defaults_to_off_when_key_is_absent_or_unparseable() {
        let c = conn();
        assert!(!pool_enabled(&c), "absent key must mean off");

        for raw in ["", "  ", "yes", "TRUE ", "0", "maybe"] {
            c.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![POOL_ENABLED_KEY, raw],
            )
            .unwrap();
            let on = pool_enabled(&c);
            assert_eq!(on, raw.trim().eq_ignore_ascii_case("true"), "value {raw:?}");
        }
    }

    /// 开着功能但表不存在 = AC-10.1 的反面，必须在写入侧就被挡住。
    #[test]
    fn refuses_to_enable_without_schema() {
        let c = conn();
        let err = set_pool_enabled(&c, true).expect_err("must refuse");
        assert!(err.to_string().contains("not installed"));
        assert!(!pool_enabled(&c));
    }

    #[test]
    fn enable_round_trips_after_schema() {
        let c = conn();
        schema::ensure(&c).unwrap();
        set_pool_enabled(&c, true).unwrap();
        assert!(pool_enabled(&c));
        set_pool_enabled(&c, false).unwrap();
        assert!(!pool_enabled(&c));
    }

    /// kill switch 的键不得占用上游梯子或上游的键名空间。
    #[test]
    fn kill_switch_key_is_namespaced() {
        assert!(POOL_ENABLED_KEY.starts_with("pool."));
        assert_ne!(POOL_ENABLED_KEY, "pool_enabled");
    }
}
