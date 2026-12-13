//! Provider Pool 的数据模型（DEV-PLAN §4.2）。
//!
//! **投影行的身份不写进 `providers.meta`**。`meta` 列虽然由 serde 反序列化，但落点是
//! 强类型结构 [`ProviderMeta`](../provider.rs)（[provider.rs:592](../provider.rs)）：它没有
//! `deny_unknown_fields`，所以读的时候不认识键不报错，**但任何一次上游对该行的写回都会把
//! 不认识的键静默丢掉**。把 "这行是谁的投影" 存在那里，等于把功能正确性押在
//! "上游永远不重新序列化 meta" 上。改为：
//!
//! - 投影行的 id 恒为 `pool-{pool_id}`（`providers` 主键是 `(id, app_type)`，agent 已在键里），
//!   于是投影关系**可推导**、写不丢；
//! - 权威映射在 `provider_assignment(pool_id, app_id)` 本身，漂移指纹 `projected_hash`
//!   也存我们自己的表里。

use rusqlite::Row;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 供应商说话的协议。判定与模板选择都读它（DEV-PLAN §4.4 / §4.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wire {
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "openai_chat")]
    OpenAiChat,
    #[serde(rename = "openai_responses")]
    OpenAiResponses,
    #[serde(rename = "gemini_native")]
    GeminiNative,
}

impl Wire {
    pub fn as_str(self) -> &'static str {
        match self {
            Wire::Anthropic => "anthropic",
            Wire::OpenAiChat => "openai_chat",
            Wire::OpenAiResponses => "openai_responses",
            Wire::GeminiNative => "gemini_native",
        }
    }

    /// 未知协议串一律返回 `None`，由调用方决定拒绝还是停下——**不猜**。
    /// 上游若将来加第五种协议，这里必须是编译期以外的显式空白，而不是默默当成某一种。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "anthropic" => Some(Wire::Anthropic),
            "openai_chat" => Some(Wire::OpenAiChat),
            "openai_responses" => Some(Wire::OpenAiResponses),
            "gemini_native" => Some(Wire::GeminiNative),
            _ => None,
        }
    }
}

/// 池条目：与 agent 无关的一份凭据 + 展示信息（FR-1、FR-10 单一事实源）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolEntry {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub wire: Wire,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub notes: Option<String>,
    pub website_url: Option<String>,
    pub meta: Value,
    pub sort_index: Option<i64>,
    pub created_at: Option<i64>,
}

/// 一个池条目与一个 agent 之间的接线（FR-2）。删掉它 = 收回，凭据仍在池里（FR-6）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub pool_id: String,
    /// 与 `AppSpec.id` 同一命名空间："claude"、"codex"、…
    pub app_id: String,
    pub enabled: bool,
    pub is_current: bool,
    pub sort_index: Option<i64>,
    pub in_failover_queue: bool,
    /// 只有该 agent 需要的差异：模型档位映射、别名等（§4.3 投影的最后一步）
    pub override_json: Value,
    /// 上次投影写出的那行内容的指纹；`None` = 从未投影（漂移检测的起点）
    pub projected_hash: Option<String>,
}

/// 生成池条目 id。沿用仓库里既有的 uuid v4 用法（[dsh_config.rs:599](../dsh_config.rs)）。
pub fn new_pool_id() -> String {
    format!("pool-{}", uuid::Uuid::new_v4().simple())
}

/// 投影行**复用池条目的 id**：`providers` 的主键是 `(id, app_type)`，agent 已经在键里，
/// 所以同一个 id 在不同 agent 下是不同行，正好一对一。复用 id 而不是加后缀，是为了
/// 让"重投影命中同一行"这件事不依赖任何可写坏的映射记录（I-2）。
pub const PROJECTED_ID_PREFIX: &str = "pool-";

/// 这行的 id 长得像不像投影行。只用于展示与守卫测试，
/// **权威判据是 `provider_assignment` 里有没有对应接线**（见模块注释）。
pub fn looks_projected(provider_id: &str) -> bool {
    provider_id.starts_with(PROJECTED_ID_PREFIX)
}

/// `pool_enabled` 之外的公共默认值：读不到就是关闭。
/// 把 `meta` / `override_json` 列解析成 JSON；空串或坏 JSON 退化成 `{}`。
///
/// 这里**故意不报错**：这两个列不影响凭据正确性，坏值不该让整条列表打不开。
/// 真正的坏数据由 `decide()` 与投影路径在使用时拒绝。
pub(crate) fn parse_json_or_empty(raw: Option<String>) -> Value {
    raw.filter(|s| !s.trim().is_empty())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()))
}

impl PoolEntry {
    /// 从 `provider_pool` 的一行读出。列序与 [`crate::downstream::schema`] 的 DDL 一致，
    /// 顺序变了这里会读到错的类型并返回 Err，而不是静默串列。
    pub(crate) fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let wire_raw: String = row.get(4)?;
        let wire = Wire::parse(&wire_raw).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                4,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("unknown wire_protocol {wire_raw:?}"),
                )),
            )
        })?;
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            base_url: row.get(2)?,
            api_key: row.get(3)?,
            wire,
            category: row.get(5)?,
            icon: row.get(6)?,
            icon_color: row.get(7)?,
            notes: row.get(8)?,
            website_url: row.get(9)?,
            meta: parse_json_or_empty(row.get(10)?),
            sort_index: row.get(11)?,
            created_at: row.get(12)?,
        })
    }

    pub const SELECT_COLUMNS: &'static str =
        "id, name, base_url, api_key, wire_protocol, category, \
        icon, icon_color, notes, website_url, meta, sort_index, created_at";
}

impl Assignment {
    pub(crate) fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            pool_id: row.get(0)?,
            app_id: row.get(1)?,
            enabled: row.get::<_, i64>(2)? != 0,
            is_current: row.get::<_, i64>(3)? != 0,
            sort_index: row.get(4)?,
            in_failover_queue: row.get::<_, i64>(5)? != 0,
            override_json: parse_json_or_empty(row.get(6)?),
            projected_hash: row.get(7)?,
        })
    }

    pub const SELECT_COLUMNS: &'static str = "pool_id, app_id, enabled, is_current, sort_index, \
        in_failover_queue, override_json, projected_hash";
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn wire_round_trips_and_refuses_unknown() {
        for w in [
            Wire::Anthropic,
            Wire::OpenAiChat,
            Wire::OpenAiResponses,
            Wire::GeminiNative,
        ] {
            assert_eq!(Wire::parse(w.as_str()), Some(w));
        }
        assert_eq!(Wire::parse("openai"), None);
        assert_eq!(Wire::parse(""), None);
    }

    #[test]
    fn projected_id_reuses_the_pool_id() {
        assert_eq!(PROJECTED_ID_PREFIX, "pool-");
        assert!(looks_projected("pool-abc"));
        assert!(!looks_projected("universal-claude-u1"));
        assert!(!looks_projected("my-own-provider"));
    }

    /// 列序错位是本模块最容易悄悄发生的错：读一次真行来钉住列序。
    #[test]
    fn from_row_reads_columns_in_declared_order() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"CREATE TABLE provider_pool (
                 id TEXT PRIMARY KEY, name TEXT NOT NULL, base_url TEXT NOT NULL,
                 api_key TEXT NOT NULL, wire_protocol TEXT NOT NULL, category TEXT,
                 icon TEXT, icon_color TEXT, notes TEXT, website_url TEXT,
                 meta TEXT NOT NULL DEFAULT '{}', sort_index INTEGER, created_at INTEGER);
            CREATE TABLE provider_assignment (
                 pool_id TEXT NOT NULL, app_id TEXT NOT NULL, enabled BOOLEAN NOT NULL DEFAULT 1,
                 is_current BOOLEAN NOT NULL DEFAULT 0, sort_index INTEGER,
                 in_failover_queue BOOLEAN NOT NULL DEFAULT 0,
                 override_json TEXT NOT NULL DEFAULT '{}', projected_hash TEXT,
                 PRIMARY KEY (pool_id, app_id));"#,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, meta, sort_index, created_at)
             VALUES ('pool-1','Demo','https://192.0.2.10/v1','sk-****fake','anthropic','{\"k\":1}',3,1700000000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_assignment (pool_id, app_id, enabled, is_current, override_json, projected_hash)
             VALUES ('pool-1','codex',1,1,'{\"model\":\"x\"}','abc')",
            [],
        )
        .unwrap();

        let entry = conn
            .query_row(
                &format!("SELECT {} FROM provider_pool", PoolEntry::SELECT_COLUMNS),
                [],
                PoolEntry::from_row,
            )
            .unwrap();
        assert_eq!(entry.name, "Demo");
        assert_eq!(entry.wire, Wire::Anthropic);
        assert_eq!(entry.meta["k"], 1);
        assert_eq!(entry.sort_index, Some(3));
        assert_eq!(entry.created_at, Some(1700000000));

        let asn = conn
            .query_row(
                &format!(
                    "SELECT {} FROM provider_assignment",
                    Assignment::SELECT_COLUMNS
                ),
                [],
                Assignment::from_row,
            )
            .unwrap();
        assert_eq!(asn.app_id, "codex");
        assert!(asn.enabled && asn.is_current);
        assert_eq!(asn.override_json["model"], "x");
        assert_eq!(asn.projected_hash.as_deref(), Some("abc"));
    }

    /// 未知协议必须在读的时候炸出来，不能被当成某一种协议继续投影。
    #[test]
    fn unknown_wire_protocol_fails_the_row_read() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE provider_pool (id TEXT, name TEXT, base_url TEXT, api_key TEXT,
             wire_protocol TEXT, category TEXT, icon TEXT, icon_color TEXT, notes TEXT,
             website_url TEXT, meta TEXT, sort_index INTEGER, created_at INTEGER)",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_pool VALUES ('p','n','u','k','graphql',NULL,NULL,NULL,NULL,NULL,'{}',NULL,NULL)",
            [],
        )
        .unwrap();
        let err = conn.query_row(
            &format!("SELECT {} FROM provider_pool", PoolEntry::SELECT_COLUMNS),
            [],
            PoolEntry::from_row,
        );
        assert!(err.is_err(), "unknown wire must not decode");
    }

    #[test]
    fn broken_json_columns_degrade_to_empty_object() {
        assert_eq!(parse_json_or_empty(None), serde_json::json!({}));
        assert_eq!(
            parse_json_or_empty(Some("  ".into())),
            serde_json::json!({})
        );
        assert_eq!(
            parse_json_or_empty(Some("{oops".into())),
            serde_json::json!({})
        );
        assert_eq!(parse_json_or_empty(Some("{\"a\":2}".into()))["a"], 2);
    }

    #[test]
    fn new_pool_ids_are_distinct_and_prefixed() {
        let a = new_pool_id();
        let b = new_pool_id();
        assert!(a.starts_with("pool-") && b.starts_with("pool-"));
        assert_ne!(a, b);
    }
}
