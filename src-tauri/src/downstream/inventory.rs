//! 存量供应商的清点与收拢（DEV-PLAN §4.11 的 S1/S2、§4.13 的首次运行迁移）。
//!
//! ## 这个模块回答两个问题，而且**分开答**
//!
//! 1. **"这台机器上有多少家原版填过的供应商？"** —— [`inventory`]，只回**计数**。
//!    它是整条路径上唯一**一次写入都没有**的命令（AC-18.1 的"这一次读取不写任何字节"），
//!    也是唯一"我们自己的表还不存在时也成立"的一条，所以右栏第一次挂载时它能和别的
//!    查询同时发出去。
//! 2. **"具体是哪几条、哪些是重复的？"** —— [`scan`]，回候选清单（带掩码 Key 与来源）。
//!    它要先把我们自己的表立起来（要读 `provider_pool.source_key` 才知道谁已经在池里），
//!    第一次调用还会写一把 Key 指纹用的盐。
//!
//! ## 三条规矩（§4.11）
//!
//! 1. **只拷不删**：本模块只读 `providers`，一行都不写；收拢写的是我们自己的
//!    `provider_pool`。源行永远保持原样，原版怎么看它都不变。
//! 2. **丢什么要说出来**：每条候选带 [`codec::Draft::lost`]。
//! 3. **来源记在我们自己的表里**：`provider_pool.source_key = "{app}:{源行 id}"`
//!    （不是 `providers.meta`——那列上游一次写回就会把我们的键静默丢掉，§4.2）。
//!
//! ## 官方卡先扣掉
//!
//! §4.6 定了"官方订阅卡不入池"。判据不自己发明：`is_official_seed_id` /
//! `is_official_account_card_id`（上游种子的 id 形状）+ `is_official_for_app`
//! （各家自己的官方认法）+ `has_official_category`（`category == "official"`）。
//! 扣掉的理由逐条报出来，用户能看见"为什么那三家没进候选"。

use std::str::FromStr;

use rusqlite::{params, Connection};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::database::{is_official_seed_id, OFFICIAL_ACCOUNT_CARD_INFIX};
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::provider::official_account_cards::is_official_for_app;

use super::codec::{self, Draft, Refusal};
use super::dao;
use super::model::{PoolEntry, Wire};

/// 收拢完成标记（自有命名空间，不占上游 `user_version` 梯子）。
/// 只在这台机器真的做过一次收拢之后写。今天界面**不**按它分支（右栏的空态提示只看
/// `pool_inventory` 的计数），留着是给"别再自动弹收拢"这类将来判断用的。
pub const ONBOARDED_KEY: &str = "pool.onboarded_at";

/// Key 指纹用的盐。每安装一把，随机生成，只为"同一台机器上比较两次 Key 是否相同"，
/// 不当作密钥用（明文 Key 从来不出 Rust 侧，A-5）。`pub` 只为了给 `mod.rs` 那条
/// "自有键必须带命名空间"的测试钉住它。
pub const KEY_SALT_KEY: &str = "pool.key_salt";

/// 官方卡被扣掉时用的规则名（界面上逐条显示，让人知道为什么少了三家）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum OfficialRule {
    SeedId,
    AccountCardId,
    OfficialForApp,
    OfficialCategory,
}

impl OfficialRule {
    pub fn code(self) -> &'static str {
        match self {
            OfficialRule::SeedId => "OFFICIAL_SEED_ID",
            OfficialRule::AccountCardId => "OFFICIAL_ACCOUNT_CARD",
            OfficialRule::OfficialForApp => "OFFICIAL_FOR_APP",
            OfficialRule::OfficialCategory => "OFFICIAL_CATEGORY",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            OfficialRule::SeedId => "pool.import.official.seedId",
            OfficialRule::AccountCardId => "pool.import.official.accountCard",
            OfficialRule::OfficialForApp => "pool.import.official.forApp",
            OfficialRule::OfficialCategory => "pool.import.official.category",
        }
    }
}

/// 一行 `providers` 的归类结果。四个分支互斥，**顺序有意义**：
/// 投影行（我们自己的产物）先排掉，再排官方卡，然后才轮到"能不能读"。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// id 以 `pool-` 开头：这是我们自己投影出去的行，绝不能被再次收拢（会自我复制）
    Projected,
    Excluded(OfficialRule),
    Adoptable,
    Refused(Refusal),
}

/// `pool_inventory` 的返回：**只有计数**，没有任何名字、地址、Key。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    /// 收拢做过的时间戳；没做过 = `None`，右栏据此决定画不画首次运行那张卡
    pub onboarded_at: Option<i64>,
    /// `providers` 总行数（含官方卡与我们的投影行）
    pub total_rows: i64,
    pub projected_rows: i64,
    pub official_rows: i64,
    /// 官方卡以外、我们今天读得出的行数（= 收拢候选的上界）
    pub readable_rows: i64,
    /// 官方卡以外、但我们的读取器还不认的行数（按理由码分开的总数）
    pub unreadable_rows: i64,
    /// 同地址 + 同协议、且不止一行的组数。**只是计数**，是不是同一家由人确认
    pub same_address_groups: i64,
    pub per_app: Vec<AppCounts>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCounts {
    pub app_id: String,
    pub total: i64,
    pub official: i64,
    pub projected: i64,
    pub readable: i64,
    pub no_reader: i64,
    pub no_static_key: i64,
    /// Key 有，但它所在的鉴权形状池里带不了（claude 的 `x-api-key` 那种、跨家网关）
    pub key_shape_not_portable: i64,
    /// 有凭据但没有可搬的地址（Bedrock / Vertex 那类）
    pub no_address: i64,
    pub unknown_wire: i64,
    pub broken_dialect: i64,
}

/// 一行读出来后的内部形态。
struct Scanned {
    app_id: &'static str,
    provider: Provider,
    verdict: Verdict,
    draft: Option<Draft>,
}

/// 读 `providers` 并逐行归类。**只读，一个字节都不写**（AC-18.1）。
///
/// 为什么 SQL 写在这里而不是 `dao.rs`：`dao` 的契约是"只碰我们自己的两张表"，
/// 而这里读的是上游的 `providers`，且永远是只读——把两种权限混进一个模块，
/// 就没法再说"能写 `providers` 的代码在哪个文件里"。
fn scan_rows(conn: &Connection) -> Result<Vec<Scanned>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT app_type, id, name, settings_config, category, website_url, notes,
                    icon, icon_color, created_at, sort_index
             FROM providers
             ORDER BY app_type, id",
        )
        .map_err(|e| AppError::Database(format!("inventory read failed: {e}")))?;
    let mut mapped = stmt
        .query_map([], |row| {
            let app_raw: String = row.get(0)?;
            Ok((
                app_raw,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, Option<i64>>(10)?,
            ))
        })
        .map_err(|e| AppError::Database(format!("inventory query failed: {e}")))?;

    // query_map 的借用把每行绑在 stmt 上，所以在 stmt 还活着的时候就把行摊平成结构体。
    let mut out: Vec<Scanned> = Vec::new();
    while let Some(Ok((
        app_raw,
        id,
        name,
        settings_raw,
        category,
        website_url,
        notes,
        icon,
        icon_color,
        created_at,
        sort_index,
    ))) = mapped.next()
    {
        let Ok(app_type) = AppType::from_str(&app_raw) else {
            // 不认识的 app_type（上游将来新加的家）：整行跳过而不是猜一个家。
            // 计数上体现在"total 比各家之和多"，这条差异由下面的测试钉住语义。
            continue;
        };
        let settings = serde_json::from_str(&settings_raw).unwrap_or_else(|_| {
            // 方言本身坏了：仍要计数（分类成 BrokenDialect），但不能当空文档继续走
            serde_json::Value::Null
        });
        let provider = Provider {
            id,
            name,
            settings_config: settings,
            website_url,
            category,
            created_at,
            sort_index: sort_index.map(|v| v as usize),
            notes,
            meta: None,
            icon,
            icon_color,
            in_failover_queue: false,
        };
        let verdict = classify(&app_type, &provider);
        let draft = match verdict {
            Verdict::Adoptable => match codec::read(&app_type, &provider) {
                codec::Read::Parsed(draft) => Some(draft),
                codec::Read::Refused(refusal) => {
                    out.push(Scanned {
                        app_id: app_type.spec().id,
                        provider,
                        verdict: Verdict::Refused(refusal),
                        draft: None,
                    });
                    continue;
                }
            },
            _ => None,
        };
        out.push(Scanned {
            app_id: app_type.spec().id,
            provider,
            verdict,
            draft,
        });
    }
    Ok(out)
}

/// 归类。顺序即优先级（见 [`Verdict`]）。
fn classify(app_type: &AppType, provider: &Provider) -> Verdict {
    if super::model::looks_projected(&provider.id) {
        return Verdict::Projected;
    }
    if let Some(rule) = official_rule(app_type, provider) {
        return Verdict::Excluded(rule);
    }
    if codec::is_readable(app_type.spec().id) {
        // 能不能真读出来由 codec 说了算；这里只是分流到"有读取器的家"
        return Verdict::Adoptable;
    }
    Verdict::Refused(Refusal::NoReader)
}

/// 官方判据的**并**，逐条报出第一条命中的规则。全部 import 自上游，不在这里抄 id 字符串。
/// 上游那份同名的判定我们**在生产代码里拿不到**：`dao::providers_seed` 模块是私有的，
/// 而 `database/mod.rs` 给它的再导出写着 `#[cfg(test)]`（`is_official_account_card_id`
/// 那一行）。只从 `cargo test --lib` 编译时它存在，只从 `cargo build` 编译时它不存在——
/// 我们第一版就是这么漏过去的（`clippy --lib --tests` 带 cfg(test)，看不见这个洞）。
///
/// 所以这里用**两块导出的料**把它复原：中缀是上游导出的常量，app 前缀来自
/// [`AppType::all()`] 登记表，一个字符串都没手敲。**范围比上游略宽**：上游只认它那
/// 四家的卡片 id，我们认登记表里所有家——宽出来的方向是"多排除"，而排除是安全方向
/// （宁可不收，不可误收官方订阅卡），再加上"后缀必须是 16 位十六进制"这一条硬约束，
/// 误伤的代价需要一个用户自己把 id 填成 `xxx-official-acct-0123456789abcdef`。
fn is_official_account_card_id(id: &str) -> bool {
    AppType::all().any(|app| {
        let prefix = format!("{}{}", app.as_str(), OFFICIAL_ACCOUNT_CARD_INFIX);
        id.strip_prefix(&prefix).is_some_and(|rest| {
            rest.len() == 16 && rest.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    })
}

fn official_rule(app_type: &AppType, provider: &Provider) -> Option<OfficialRule> {
    if is_official_seed_id(&provider.id) {
        return Some(OfficialRule::SeedId);
    }
    if is_official_account_card_id(&provider.id) {
        return Some(OfficialRule::AccountCardId);
    }
    if is_official_for_app(app_type, provider) {
        return Some(OfficialRule::OfficialForApp);
    }
    if provider.has_official_category() {
        return Some(OfficialRule::OfficialCategory);
    }
    None
}

/// 计数版总览（`pool_inventory` 的实现）。
pub fn inventory(conn: &Connection) -> Result<Inventory, AppError> {
    let rows = scan_rows(conn)?;
    let mut per_app: Vec<AppCounts> = Vec::new();
    let mut address_groups: std::collections::BTreeMap<(String, &'static str), i64> =
        std::collections::BTreeMap::new();
    let mut projected = 0i64;
    let mut official = 0i64;
    let mut readable = 0i64;
    let mut unreadable = 0i64;

    for row in &rows {
        let counts = match per_app.iter_mut().find(|c| c.app_id == row.app_id) {
            Some(existing) => existing,
            None => {
                per_app.push(AppCounts {
                    app_id: row.app_id.to_string(),
                    total: 0,
                    official: 0,
                    projected: 0,
                    readable: 0,
                    no_reader: 0,
                    no_static_key: 0,
                    key_shape_not_portable: 0,
                    no_address: 0,
                    unknown_wire: 0,
                    broken_dialect: 0,
                });
                per_app.last_mut().expect("just pushed")
            }
        };
        counts.total += 1;
        match row.verdict {
            Verdict::Projected => {
                projected += 1;
                counts.projected += 1;
            }
            Verdict::Excluded(_) => {
                official += 1;
                counts.official += 1;
            }
            Verdict::Adoptable => {
                readable += 1;
                counts.readable += 1;
                if let Some(draft) = &row.draft {
                    *address_groups
                        .entry((address_key(&draft.base_url), draft.wire.as_str()))
                        .or_default() += 1;
                }
            }
            Verdict::Refused(refusal) => {
                unreadable += 1;
                let slot = match refusal {
                    Refusal::NoReader => &mut counts.no_reader,
                    Refusal::NoStaticKey => &mut counts.no_static_key,
                    Refusal::KeyShapeNotPortable => &mut counts.key_shape_not_portable,
                    Refusal::NoAddress => &mut counts.no_address,
                    Refusal::UnknownWire => &mut counts.unknown_wire,
                    Refusal::BrokenDialect => &mut counts.broken_dialect,
                };
                *slot += 1;
            }
        }
    }

    Ok(Inventory {
        onboarded_at: onboarded_at(conn),
        total_rows: rows.len() as i64,
        projected_rows: projected,
        official_rows: official,
        readable_rows: readable,
        unreadable_rows: unreadable,
        same_address_groups: address_groups.values().filter(|n| **n > 1).count() as i64,
        per_app,
    })
}

/// 收拢候选（`pool_scan_providers` 的实现）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub app_id: String,
    pub source_id: String,
    pub source_key: String,
    pub name: String,
    pub base_url: String,
    pub wire: Wire,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// 掩码后的 Key：只够用户在两条之间认得出"这是同一把 / 不是同一把"
    pub key_mask: String,
    /// 带盐指纹（截断到 16 位）。明文 Key 从不出 Rust 侧（A-5）
    pub key_hash: String,
    /// 这一行里有、但带不进池的键（§4.12 的 `Loses`）
    pub lost: Vec<String>,
    /// 已经收拢过（`provider_pool.source_key` 命中）——界面默认不勾，并标"已在池里"
    pub already_adopted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateGroup {
    /// 分组键 = 归一化地址 + 协议。**同键 ≠ 同一家**，是不是同一家由人确认（FR-8）
    pub address: String,
    pub wire: Wire,
    pub candidates: Vec<Candidate>,
    /// 组内 Key 指纹不止一种 = 有冲突，必须先选一条（AC-18.2）
    pub key_conflict: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub app_id: String,
    pub source_id: String,
    pub name: String,
    pub reason_code: &'static str,
    pub i18n_key: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_rule: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub groups: Vec<CandidateGroup>,
    pub skipped: Vec<Skipped>,
}

/// 扫描候选。会**确保盐存在**（第一次调用写一个随机盐进 settings），所以它必须在写闸门之后。
pub fn scan(conn: &Connection) -> Result<ScanReport, AppError> {
    let salt = ensure_key_salt(conn)?;
    let rows = scan_rows(conn)?;
    let adopted = adopted_source_keys(conn)?;

    let mut groups: Vec<CandidateGroup> = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();

    for row in rows {
        match row.verdict {
            Verdict::Adoptable => {
                let Some(draft) = row.draft else { continue };
                let source_key = format!("{}:{}", row.app_id, row.provider.id);
                let candidate = Candidate {
                    app_id: row.app_id.to_string(),
                    source_id: row.provider.id.clone(),
                    already_adopted: adopted.contains(&source_key),
                    source_key,
                    name: row.provider.name.clone(),
                    base_url: draft.base_url.clone(),
                    wire: draft.wire,
                    model: draft.model.clone(),
                    key_mask: key_mask(&draft.api_key),
                    key_hash: key_hash(&salt, &draft.api_key),
                    lost: draft.lost.clone(),
                };
                match groups
                    .iter_mut()
                    .find(|g| g.address == address_key(&draft.base_url) && g.wire == draft.wire)
                {
                    Some(group) => group.candidates.push(candidate),
                    None => groups.push(CandidateGroup {
                        address: address_key(&draft.base_url),
                        wire: draft.wire,
                        candidates: vec![candidate],
                        key_conflict: false,
                    }),
                }
            }
            Verdict::Projected => {}
            Verdict::Excluded(rule) => skipped.push(Skipped {
                app_id: row.app_id.to_string(),
                source_id: row.provider.id.clone(),
                name: row.provider.name.clone(),
                reason_code: rule.code(),
                i18n_key: rule.i18n_key(),
                official_rule: Some(rule.code()),
            }),
            Verdict::Refused(refusal) => skipped.push(Skipped {
                app_id: row.app_id.to_string(),
                source_id: row.provider.id.clone(),
                name: row.provider.name.clone(),
                reason_code: refusal.code(),
                i18n_key: refusal.i18n_key(),
                official_rule: None,
            }),
        }
    }

    for group in &mut groups {
        let distinct: std::collections::BTreeSet<&str> = group
            .candidates
            .iter()
            .map(|c| c.key_hash.as_str())
            .collect();
        group.key_conflict = distinct.len() > 1;
    }
    groups.sort_by(|a, b| {
        a.address
            .cmp(&b.address)
            .then(a.wire.as_str().cmp(b.wire.as_str()))
    });

    Ok(ScanReport { groups, skipped })
}

/// 已经收拢过的源行（用于幂等：再点一次"重新扫描"不会长出第二批同样的条目）。
///
/// D-23 起"收拢过"有两种落点：`provider_pool.source_key`（条目自己的源行）与
/// `provider_pool_source`（同身份去重并进来的源行）。两者都算，交给 [`dao`] 一处查。
pub fn adopted_source_keys(
    conn: &Connection,
) -> Result<std::collections::HashSet<String>, AppError> {
    dao::collected_source_keys(conn)
}

/// 地址归一化：小写 scheme + host、去默认端口、去尾部 `/`。
///
/// **刻意不复用** [`super::project::normalize_codex_base_url`]：那一个会给纯 origin
/// 补 `/v1`，是 codex 的形状规矩；拿它当"同一家"的判据会把 `https://x` 与
/// `https://x/v1` 之外的差别也一并吞掉。分组宁可**少合并**，不要错合并。
pub fn address_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed;
    };
    let (authority, path) = rest.split_once('/').map_or((rest, ""), |tuple| tuple);
    let authority = authority.trim_end_matches(":443").trim_end_matches(":80");
    if path.is_empty() {
        format!("{scheme}://{authority}")
    } else {
        format!("{scheme}://{authority}/{path}")
    }
}

/// Key 掩码：**只留尾 4 位**。
///
/// 为什么不是"头 3 尾 4"：Anthropic / OpenAI 的 Key 头几位是 `sk-`、`sk-ant-` 这种
/// 所有 Key 都一样的前缀，露出来一点辨识度都不给，只是白白多露形状。尾 4 位足够让用户
/// 在两条候选之间认出"这是同一把 / 不是同一把"（AC-18.2 的界面要的正是这个），
/// 而真正的相等判断走 [`key_hash`]，不靠肉眼。
pub fn key_mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() < 8 {
        return "****".to_string();
    }
    let tail: String = chars
        .iter()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("****{tail}")
}

fn key_hash(salt: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 取盐；没有就生成一把写进去。**只在写闸门后面调用**。
///
/// 盐用 `uuid`（本仓库已有的依赖，[model.rs 的 new_pool_id](super::model::new_pool_id)）
/// 而不是新引一个 `rand`：为一个 32 位十六进制串往 `Cargo.toml` 里加依赖，
/// 等于为一个计数功能去碰上游的依赖清单，不划算。
fn ensure_key_salt(conn: &Connection) -> Result<String, AppError> {
    if let Some(existing) = read_setting(conn, KEY_SALT_KEY)? {
        if !existing.trim().is_empty() {
            return Ok(existing);
        }
    }
    let salt = format!("salt-{}", uuid::Uuid::new_v4().simple());
    write_setting(conn, KEY_SALT_KEY, &salt)?;
    Ok(salt)
}

pub fn onboarded_at(conn: &Connection) -> Option<i64> {
    read_setting(conn, ONBOARDED_KEY)
        .ok()
        .flatten()
        .and_then(|value| value.parse::<i64>().ok())
}

pub fn mark_onboarded(conn: &Connection, at: i64) -> Result<(), AppError> {
    write_setting(conn, ONBOARDED_KEY, &at.to_string())
}

fn read_setting(conn: &Connection, key: &str) -> Result<Option<String>, AppError> {
    Ok(conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten())
}

fn write_setting(conn: &Connection, key: &str, value: &str) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| AppError::Database(format!("setting {key} write failed: {e}")))?;
    Ok(())
}

/// 一次收拢的逐条结果（报告形状与扇出报告同一风格：**逐条，不返回 bool**）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptedOne {
    pub pool_id: String,
    pub source_key: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedOne {
    pub source_key: String,
    /// 失败原因原文（含 codec / 校验的理由）。界面上原样显示，不二次解释
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdoptReport {
    pub created: Vec<AdoptedOne>,
    pub already: Vec<AdoptedOne>,
    pub failed: Vec<FailedOne>,
}

/// 把人勾中的源行收拢进池。
///
/// **Key 在这里重新从源行读一次**，前端从头到尾只见过掩码与指纹（A-5）。
/// 收拢只做一件事：建 `provider_pool` 行。不指派（FR-1）、不动 `providers`
/// 一个字节（§4.11 规矩 1）、不碰生效文件（I-3 因此完全不参与这一步）。
pub fn adopt(conn: &Connection, source_keys: &[String], at: i64) -> Result<AdoptReport, AppError> {
    let rows = scan_rows(conn)?;
    let mut entries = dao::list_entries(conn)?;
    let mut report = AdoptReport {
        created: Vec::new(),
        already: Vec::new(),
        failed: Vec::new(),
    };

    for source_key in source_keys {
        let wanted = source_key.trim();
        let found = rows.iter().find(|row| {
            row.verdict == Verdict::Adoptable
                && format!("{}:{}", row.app_id, row.provider.id) == wanted
        });
        let Some(row) = found else {
            // 源行没了、或者不再可收拢（用户在原版里删了它 / 改成了官方卡）。
            // 报这一条失败，其余照常继续——一条坏候选不该毁掉整次收拢。
            report.failed.push(FailedOne {
                source_key: wanted.to_string(),
                error: "源行已不在可收拢的清单里（可能已被删除或改动）".to_string(),
            });
            continue;
        };
        let Some(draft) = &row.draft else {
            report.failed.push(FailedOne {
                source_key: wanted.to_string(),
                error: "这一行读不出可用的凭据，未收拢".to_string(),
            });
            continue;
        };
        // D-23：与自动收拢同一份身份判据——池里已经有一条 (地址, 协议, Key) 相同的条目时
        // 不再建第二条，把这条源行记进映射并进那条（否则手动收拢会绕过自动收拢的去重）。
        if let Some(pool_id) = find_identity_match(&entries, draft) {
            dao::record_source_mapping(conn, wanted, &pool_id, at)?;
            report.already.push(AdoptedOne {
                pool_id,
                source_key: wanted.to_string(),
                name: row.provider.name.clone(),
            });
            continue;
        }
        let meta = serde_json::json!({
            "source": "adopted",
            "sourceApp": row.app_id,
            "sourceId": row.provider.id,
            "readVia": draft.read_via,
            "lost": draft.lost,
            "model": draft.model,
            "adoptedAt": at,
        });
        match dao::adopt_entry(
            conn,
            dao::AdoptInput {
                source_key: wanted.to_string(),
                name: row.provider.name.clone(),
                base_url: draft.base_url.clone(),
                api_key: draft.api_key.clone(),
                wire: draft.wire,
                meta,
            },
        )? {
            dao::Adopted::Created(entry) => {
                report.created.push(AdoptedOne {
                    pool_id: entry.id.clone(),
                    source_key: wanted.to_string(),
                    name: entry.name.clone(),
                });
                entries.push(*entry);
            }
            dao::Adopted::Already { pool_id } => report.already.push(AdoptedOne {
                pool_id,
                source_key: wanted.to_string(),
                name: row.provider.name.clone(),
            }),
        }
    }

    Ok(report)
}

/// D-23 的"并集"身份：`(归一化地址, 协议, Key)`。三个都一样才算同一家——
/// 同地址但换协议（例如同一个网关的 anthropic 与 openai 两个入口）或换 Key
/// 都是独立条目，不做合并。
fn identity_of_draft(draft: &Draft) -> (String, Wire, String) {
    (
        address_key(&draft.base_url),
        draft.wire,
        draft.api_key.clone(),
    )
}

fn identity_of_entry(entry: &PoolEntry) -> (String, Wire, String) {
    (
        address_key(&entry.base_url),
        entry.wire,
        entry.api_key.clone(),
    )
}

fn find_identity_match(entries: &[PoolEntry], draft: &Draft) -> Option<String> {
    let wanted = identity_of_draft(draft);
    entries
        .iter()
        .find(|entry| identity_of_entry(entry) == wanted)
        .map(|entry| entry.id.clone())
}

/// 这个源行对应的池条目（不论它是不是这条目的"第一条"源行）。
fn source_key_of(row: &Scanned) -> String {
    format!("{}:{}", row.app_id, row.provider.id)
}

/// 一次自动收拢的结果（逐条报告，与 [`AdoptReport`] 同一风格）。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectReport {
    /// 新建了池条目的源行（每个身份的第一条）
    pub created: Vec<AdoptedOne>,
    /// 身份与池里已有条目相同、被并进去的源行（记进 `provider_pool_source`）
    pub merged: Vec<AdoptedOne>,
    /// 之前已经收拢过的源行（幂等重放）
    pub already: Vec<AdoptedOne>,
    pub failed: Vec<FailedOne>,
}

impl CollectReport {
    /// 这次真的往池里加了东西（新建或合并）没有。
    pub fn changed_anything(&self) -> bool {
        !self.created.is_empty() || !self.merged.is_empty()
    }
}

/// 只读：还有没有没被收拢过的可读源行。用来决定自动收拢前要不要先做整库备份，
/// 以及在无事可做时零写入（不建 `provider_pool_source` 行、不碰 settings）。
pub fn has_pending_collection(conn: &Connection) -> Result<bool, AppError> {
    let collected = dao::collected_source_keys(conn)?;
    let rows = scan_rows(conn)?;
    Ok(rows
        .iter()
        .any(|row| row.verdict == Verdict::Adoptable && !collected.contains(&source_key_of(row))))
}

/// D-23：每次运行时把**全部 agent 已有的 provider** 收拢进池，形成一个去重并集。
///
/// 规矩：
/// - 身份 = `(归一化地址, 协议, Key)`。第一条建池条目；后来别的 agent 上出现同一身份，
///   记进 `provider_pool_source` 并进同一条，**不新建第二条**。
/// - 幂等：收过的源行（两张落点并集）直接跳进 `already`，再跑几次都不会长出新行。
/// - 官方卡（[`Verdict::Excluded`]）与读不出的行（[`Verdict::Refused`]）不进并集。
/// - `providers` 源行一个字节都不改（§4.11 规矩 1）；不指派（FR-1）、不碰生效文件。
pub fn auto_collect(conn: &Connection, at: i64) -> Result<CollectReport, AppError> {
    let rows = scan_rows(conn)?;
    let mut collected = dao::collected_source_keys(conn)?;
    let mut entries = dao::list_entries(conn)?;
    let mut report = CollectReport::default();

    for row in &rows {
        if row.verdict != Verdict::Adoptable {
            continue;
        }
        let Some(draft) = &row.draft else { continue };
        let source_key = source_key_of(row);

        if collected.contains(&source_key) {
            report.already.push(AdoptedOne {
                pool_id: dao::source_mapping(conn, &source_key)?.unwrap_or_default(),
                source_key,
                name: row.provider.name.clone(),
            });
            continue;
        }

        if let Some(pool_id) = find_identity_match(&entries, draft) {
            dao::record_source_mapping(conn, &source_key, &pool_id, at)?;
            collected.insert(source_key.clone());
            report.merged.push(AdoptedOne {
                pool_id,
                source_key,
                name: row.provider.name.clone(),
            });
            continue;
        }

        let meta = serde_json::json!({
            "source": "adopted",
            "collectedBy": "auto",
            "sourceApp": row.app_id,
            "sourceId": row.provider.id,
            "readVia": draft.read_via,
            "lost": draft.lost,
            "model": draft.model,
            "adoptedAt": at,
        });
        match dao::adopt_entry(
            conn,
            dao::AdoptInput {
                source_key: source_key.clone(),
                name: row.provider.name.clone(),
                base_url: draft.base_url.clone(),
                api_key: draft.api_key.clone(),
                wire: draft.wire,
                meta,
            },
        ) {
            Ok(dao::Adopted::Created(entry)) => {
                collected.insert(source_key.clone());
                report.created.push(AdoptedOne {
                    pool_id: entry.id.clone(),
                    source_key,
                    name: entry.name.clone(),
                });
                entries.push(*entry);
            }
            Ok(dao::Adopted::Already { pool_id }) => {
                collected.insert(source_key.clone());
                report.already.push(AdoptedOne {
                    pool_id,
                    source_key,
                    name: row.provider.name.clone(),
                });
            }
            Err(err) => report.failed.push(FailedOne {
                source_key,
                error: err.to_string(),
            }),
        }
    }

    if report.changed_anything() {
        mark_onboarded(conn, at)?;
    }
    Ok(report)
}

/// 启动时跑一次自动收拢（D-23）。有活才干（先整库备份，再写池），无事时纯读、零写入。
pub fn auto_collect_on_startup(db: &crate::database::Database) -> Result<CollectReport, AppError> {
    let pending = {
        let conn = db
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        super::schema::ensure(&conn)?;
        has_pending_collection(&conn)?
    };
    if pending && db.backup_database_file()?.is_none() {
        return Err(AppError::Config(
            "数据库文件不存在，未做备份，自动收拢取消".to_string(),
        ));
    }
    let conn = db
        .conn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let at = chrono::Utc::now().timestamp_millis();
    auto_collect(&conn, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const URL: &str = "https://192.0.2.10/v1";
    const KEY: &str = "sk-****fake-not-a-real-key";

    /// 上游 `providers` + `settings` 的最小镜像，自有两张表用真的 `schema::ensure`
    /// 建（NFR-7：只用内存库）。
    fn conn_with_upstream() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE providers (
               id TEXT NOT NULL, app_type TEXT NOT NULL, name TEXT NOT NULL,
               settings_config TEXT NOT NULL, website_url TEXT, category TEXT,
               created_at INTEGER, sort_index INTEGER, notes TEXT, icon TEXT,
               icon_color TEXT, meta TEXT NOT NULL DEFAULT '{}',
               is_current BOOLEAN NOT NULL DEFAULT 0,
               in_failover_queue BOOLEAN NOT NULL DEFAULT 0,
               PRIMARY KEY (id, app_type));",
        )
        .unwrap();
        super::super::schema::ensure(&conn).unwrap();
        conn
    }

    fn insert(
        conn: &Connection,
        app: &str,
        id: &str,
        name: &str,
        settings: serde_json::Value,
        category: Option<&str>,
    ) {
        conn.execute(
            "INSERT INTO providers (app_type, id, name, settings_config, category) VALUES (?1,?2,?3,?4,?5)",
            params![app, id, name, settings.to_string(), category],
        )
        .unwrap();
    }

    fn claude_row(url: &str, key: &str) -> serde_json::Value {
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": key } })
    }

    #[test]
    fn inventory_counts_are_split_by_verdict() {
        let conn = conn_with_upstream();
        // 两条同地址同协议 → 1 组疑似重复
        insert(
            &conn,
            "claude",
            "one",
            "一号",
            claude_row(URL, KEY),
            Some("custom"),
        );
        insert(&conn, "claude", "two", "二号", claude_row(URL, KEY), None);
        // 我们的投影行
        insert(
            &conn,
            "claude",
            "pool-abc",
            "投影",
            claude_row(URL, KEY),
            None,
        );
        // 官方种子
        insert(
            &conn,
            "codex",
            crate::database::CODEX_OFFICIAL_PROVIDER_ID,
            "官方",
            json!({}),
            Some("official"),
        );
        // 读不出的行（D-23 起 kimi 有读取器，空配置拒在 NO_STATIC_KEY）
        insert(&conn, "kimi", "k1", "Kimi", json!({}), None);

        let view = inventory(&conn).unwrap();
        assert_eq!(view.total_rows, 5);
        assert_eq!(view.projected_rows, 1);
        assert_eq!(view.official_rows, 1);
        assert_eq!(view.readable_rows, 2);
        assert_eq!(view.unreadable_rows, 1, "kimi 那行要计入读不出");
        assert_eq!(view.same_address_groups, 1);
        assert_eq!(view.onboarded_at, None);

        let kimi = view.per_app.iter().find(|c| c.app_id == "kimi").unwrap();
        assert_eq!(kimi.no_reader, 0, "D-23 起 kimi 有读取器");
        assert_eq!(kimi.no_static_key, 1);
        assert_eq!(kimi.readable, 0);
    }

    /**
     * 两个新理由码要各自有格子。真库实测这台机器 32 行里就有 2 行的凭据躺在
     * `ANTHROPIC_API_KEY` 里（DEV-PLAN §13.19），把它们混进"没有静态 Key"会让
     * 界面说一句假话——那两行明明填着 Key。这条测试也顺手证明两个码在**数据路径**
     * 上可达，不只是 codec 的单测里能构造出来。
     */
    #[test]
    fn the_two_new_refusals_get_their_own_buckets() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "claude",
            "shape",
            "形状不带走",
            json!({ "env": { "ANTHROPIC_BASE_URL": URL, "ANTHROPIC_API_KEY": KEY } }),
            None,
        );
        insert(
            &conn,
            "claude",
            "noaddr",
            "没有地址",
            json!({ "env": { "ANTHROPIC_AUTH_TOKEN": KEY } }),
            None,
        );

        let view = inventory(&conn).unwrap();
        let claude = view.per_app.iter().find(|c| c.app_id == "claude").unwrap();
        assert_eq!(claude.key_shape_not_portable, 1);
        assert_eq!(claude.no_address, 1);
        assert_eq!(claude.readable, 0);
        assert_eq!(view.readable_rows, 0);
        assert_eq!(view.unreadable_rows, 2);
        // 两条都不许进候选组：没有可搬的事实就没有"同一家"可言
        assert_eq!(view.same_address_groups, 0);
    }

    /// 计数命令必须是纯读：`inventory` 跑完 settings 还是空的；只有 `scan`
    /// （在写闸门后面）允许写它那把盐。
    #[test]
    fn inventory_writes_nothing_and_only_scan_writes_the_salt() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "one", "一号", claude_row(URL, KEY), None);
        let settings_rows = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
                .unwrap()
        };
        let providers = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM providers", [], |r| r.get(0))
                .unwrap()
        };

        assert_eq!(settings_rows(&conn), 1, "helper 的 ensure 写过一次版本号");
        let baseline = settings_rows(&conn);
        let _ = inventory(&conn).unwrap();
        assert_eq!(
            settings_rows(&conn),
            baseline,
            "计数面板要能在池未启用、表未建起来之前问，那次读不许写任何东西"
        );

        let _ = scan(&conn).unwrap();
        assert_eq!(
            settings_rows(&conn),
            baseline + 1,
            "只有 scan 写的那把盐允许出现"
        );
        assert_eq!(providers(&conn), 1, "源行一条都不许多、一条都不许少");
    }

    #[test]
    fn scan_groups_by_address_and_wire_only() {
        let conn = conn_with_upstream();
        // 同地址同协议两条 → 一组
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        insert(
            &conn,
            "claude",
            "b",
            "B",
            claude_row("https://192.0.2.10/v1/", KEY),
            None,
        );
        // 同地址不同协议 → 另一组（不合并）
        insert(
            &conn,
            "codex",
            "c",
            "C",
            json!({
                "auth": { "OPENAI_API_KEY": KEY },
                "config": "model_provider = \"p\"\n\n[model_providers.p]\nbase_url = \"https://192.0.2.10/v1\"\nwire_api = \"responses\"\n",
            }),
            None,
        );

        let report = scan(&conn).unwrap();
        assert_eq!(report.groups.len(), 2, "协议不同的两组不该合并");
        let anthropic = report
            .groups
            .iter()
            .find(|g| g.wire == Wire::Anthropic)
            .unwrap();
        assert_eq!(anthropic.candidates.len(), 2);
        assert_eq!(
            anthropic.candidates[0].key_hash, anthropic.candidates[1].key_hash,
            "同一把 Key 的指纹要相等，界面才敢说'一致'"
        );
        assert!(!anthropic.key_conflict);
    }

    /// AC-18.2：同地址不同 Key → 组上打冲突标记。
    #[test]
    fn scan_flags_key_conflict() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        insert(
            &conn,
            "claude",
            "b",
            "B",
            claude_row(URL, "sk-****another-fake-key"),
            None,
        );
        let report = scan(&conn).unwrap();
        assert_eq!(report.groups.len(), 1);
        assert!(report.groups[0].key_conflict);
    }

    /// 明文 Key 不许出现在候选里（A-5）：只有掩码与指纹。
    #[test]
    fn candidates_never_carry_the_plaintext_key() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        let json = serde_json::to_string(&scan(&conn).unwrap()).unwrap();
        assert!(!json.contains(KEY), "候选 JSON 里出现明文 Key");
        assert!(!json.contains("sk-"), "连 Key 的前缀都不该出现：{:?}", json);
    }

    #[test]
    fn mask_keeps_only_the_tail() {
        assert_eq!(key_mask("sk-abcdefgh-1234-5678"), "****5678");
        assert_eq!(key_mask("short"), "****");
        // 掩码里除了尾巴不许出现别的原文
        assert!(!key_mask("sk-abcdefgh-1234-5678").contains("sk"));
        assert!(!key_mask("sk-abcdefgh-1234-5678").contains("abcd"));
    }

    #[test]
    fn address_key_normalizes_case_trailing_slash_and_default_port_but_not_paths() {
        assert_eq!(
            address_key("HTTPS://Example.COM:443/v1/"),
            "https://example.com/v1"
        );
        assert_eq!(address_key("https://example.com"), "https://example.com");
        // 路径差别**不**吞：/v1 与 /compat 是两条不同的地址
        assert_ne!(
            address_key("https://example.com/v1"),
            address_key("https://example.com/compat")
        );
    }

    #[test]
    fn already_adopted_rows_are_flagged_not_hidden() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        conn.execute(
            "INSERT INTO provider_pool (id, name, base_url, api_key, wire_protocol, source_key)
             VALUES ('pool-x','A','https://192.0.2.10/v1','sk-****fake','anthropic','claude:a')",
            [],
        )
        .unwrap();
        let report = scan(&conn).unwrap();
        assert!(report.groups[0].candidates[0].already_adopted);
    }

    /// 官方卡逐条报出**命中了哪条规则**。claude 那种"多家都认"的行只断言"是官方"，
    /// 因为多家谓词都可能先命中（本模块不猜哪条先，只保证不会当成候选）。
    #[test]
    fn official_rules_are_reported_per_row_with_codes() {
        let conn = conn_with_upstream();
        // 有专门谓词的家：报某条官方规则即可
        insert(
            &conn,
            "claude",
            "card-1",
            "订阅卡",
            json!({ "env": { "ANTHROPIC_BASE_URL": URL, "ANTHROPIC_AUTH_TOKEN": KEY } }),
            Some("official"),
        );
        // 只有 category 可依据的家：必须精确报 OFFICIAL_CATEGORY
        insert(
            &conn,
            "kimi",
            "card-2",
            "Kimi 官方",
            json!({}),
            Some("official"),
        );
        // 种子 id：精确报 OFFICIAL_SEED_ID
        insert(
            &conn,
            "codex",
            crate::database::CODEX_OFFICIAL_PROVIDER_ID,
            "Codex 官方",
            json!({}),
            None,
        );

        let report = scan(&conn).unwrap();
        let by_id: std::collections::BTreeMap<&str, &str> = report
            .skipped
            .iter()
            .map(|s| (s.source_id.as_str(), s.reason_code))
            .collect();
        assert_eq!(by_id.len(), 3, "三条都该被跳过：{:?}", report.skipped);
        assert!(
            by_id["card-1"].starts_with("OFFICIAL"),
            "{}",
            by_id["card-1"]
        );
        assert_eq!(by_id["card-2"], "OFFICIAL_CATEGORY");
        assert_eq!(
            by_id[crate::database::CODEX_OFFICIAL_PROVIDER_ID],
            "OFFICIAL_SEED_ID"
        );
        // 候选里一条官方卡都不许有
        assert!(report.groups.iter().all(|g| g.candidates.is_empty()));
    }

    /// 官方判据是**并**，但顺序稳定：种子 id 先于 category，免得同一行在不同机器上报不同码。
    #[test]
    fn seed_id_wins_over_category() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "codex",
            crate::database::CODEX_OFFICIAL_PROVIDER_ID,
            "既种又标官方",
            json!({}),
            Some("official"),
        );
        let report = scan(&conn).unwrap();
        assert_eq!(report.skipped[0].reason_code, "OFFICIAL_SEED_ID");
    }

    #[test]
    fn onboarding_marker_round_trips_and_defaults_to_none() {
        let conn = conn_with_upstream();
        assert_eq!(onboarded_at(&conn), None);
        mark_onboarded(&conn, 1700000000).unwrap();
        assert_eq!(onboarded_at(&conn), Some(1700000000));
        // 再写一次是覆盖，不是新增一行（settings 是 UPSERT）
        mark_onboarded(&conn, 1700000001).unwrap();
        let rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key = ?1",
                params![ONBOARDED_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// 不认识的 app_type 整行跳过：宁可少数，也不猜一个家。
    #[test]
    fn unknown_app_type_rows_are_skipped_not_guessed() {
        let conn = conn_with_upstream();
        conn.execute(
            "INSERT INTO providers (app_type, id, name, settings_config) VALUES ('from-the-future','x','未来','{}')",
            [],
        )
        .unwrap();
        let view = inventory(&conn).unwrap();
        assert!(view.per_app.iter().all(|c| c.app_id != "from-the-future"));
    }

    fn snapshot(conn: &Connection) -> Vec<(String, String, String)> {
        let mut stmt = conn
            .prepare("SELECT app_type, id, settings_config FROM providers ORDER BY app_type, id")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect()
    }

    /// 只建我们自己的行：勾中的源行进了池，`providers` 一个字节都没变（§4.11 规矩 1）。
    #[test]
    fn adopt_creates_pool_rows_and_leaves_the_source_rows_untouched() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        insert(
            &conn,
            "claude",
            "b",
            "B",
            claude_row("https://198.51.100.9/v1", KEY),
            None,
        );
        insert(&conn, "kimi", "k", "没读取器", json!({}), None);
        let before = snapshot(&conn);

        let report = adopt(
            &conn,
            &["claude:a".to_string(), "claude:b".to_string()],
            1700000000,
        )
        .unwrap();
        assert_eq!(report.created.len(), 2);
        assert!(report.failed.is_empty());
        assert_eq!(snapshot(&conn), before, "源行必须逐字节不变");

        let stored: String = conn
            .query_row(
                "SELECT meta FROM provider_pool WHERE source_key = 'claude:a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let meta: serde_json::Value = serde_json::from_str(&stored).unwrap();
        assert_eq!(meta["source"], "adopted");
        assert_eq!(meta["sourceApp"], "claude");
        assert_eq!(meta["adoptedAt"], 1700000000);
    }

    /// 只建池条目，**不建接线**（FR-1）：收拢完的东西没指派给任何 agent，
    /// 因此生效文件与 `providers` 都不该有任何新行。
    #[test]
    fn adopt_does_not_assign_anything() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        adopt(&conn, &["claude:a".to_string()], 1700000000).unwrap();
        let assignments: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_assignment", [], |r| r.get(0))
            .unwrap();
        assert_eq!(assignments, 0);
    }

    /// AC-18.1 的幂等那半句：再收一次不产生第二批。
    #[test]
    fn adopting_twice_reports_already_and_creates_nothing_new() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        let first = adopt(&conn, &["claude:a".to_string()], 1700000000).unwrap();
        let second = adopt(&conn, &["claude:a".to_string()], 1700000001).unwrap();
        assert_eq!(first.created.len(), 1);
        assert_eq!(second.created.len(), 0);
        assert_eq!(second.already.len(), 1);
        assert_eq!(second.already[0].pool_id, first.created[0].pool_id);
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// 一条候选消失了（用户在原版里删了它）只让那一条失败，其余照常入库。
    #[test]
    fn a_missing_source_row_fails_only_itself() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "a", "A", claude_row(URL, KEY), None);
        let report = adopt(
            &conn,
            &["claude:gone".to_string(), "claude:a".to_string()],
            1700000000,
        )
        .unwrap();
        assert_eq!(report.created.len(), 1);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].source_key, "claude:gone");
    }

    /// 读不出的行即使被点名也不该进池（前端理论上勾不到它，这里补后端这一半）。
    #[test]
    fn a_refused_row_cannot_be_adopted_even_if_named() {
        let conn = conn_with_upstream();
        insert(&conn, "kimi", "k", "空配置", json!({}), None);
        let report = adopt(&conn, &["kimi:k".to_string()], 1700000000).unwrap();
        assert!(report.created.is_empty());
        assert_eq!(report.failed.len(), 1);
    }

    fn kimi_row(url: &str, key: &str) -> serde_json::Value {
        json!({ "provider": { "type": "anthropic", "base_url": url, "api_key": key } })
    }

    /// D-23：不同 agent 上同一身份（地址 + 协议 + Key）只进池一条，其余记进映射；
    /// 不同身份各自成条——这就是"去重并集"。
    #[test]
    fn auto_collect_builds_a_deduped_union_across_agents() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "claude",
            "c1",
            "Claude 上的 A",
            claude_row(URL, KEY),
            None,
        );
        insert(&conn, "kimi", "k1", "Kimi 上的 A", kimi_row(URL, KEY), None);
        insert(
            &conn,
            "kimi",
            "k2",
            "Kimi 上的 B",
            kimi_row("https://198.51.100.9/v1", KEY),
            None,
        );
        // 官方卡不进并集
        insert(
            &conn,
            "claude",
            "card-1",
            "订阅卡",
            claude_row("https://203.0.113.5/v1", KEY),
            Some("official"),
        );
        let before = snapshot(&conn);

        let first = auto_collect(&conn, 1700000000).unwrap();
        assert_eq!(first.created.len(), 2, "两种身份 → 两条池条目");
        assert_eq!(first.merged.len(), 1, "kimi 的 A 并进 claude 的 A");
        assert!(first.failed.is_empty());
        assert_eq!(
            first.merged[0].pool_id,
            first
                .created
                .iter()
                .find(|c| c.source_key == "claude:c1")
                .unwrap()
                .pool_id
        );
        let pool: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pool, 2, "去重并集：三个可读源行只长出两条池条目");
        assert_eq!(snapshot(&conn), before, "源行逐字节不变");
        assert_eq!(onboarded_at(&conn), Some(1700000000));

        // 幂等：再跑一次不新建、不重复合并
        let second = auto_collect(&conn, 1700000001).unwrap();
        assert!(second.created.is_empty() && second.merged.is_empty());
        assert_eq!(second.already.len(), 3);
        let pool: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pool, 2);

        // 扫描里映射过的源行也标成"已在池里"
        let report = scan(&conn).unwrap();
        let mapped = report
            .groups
            .iter()
            .flat_map(|g| &g.candidates)
            .find(|c| c.source_key == "kimi:k1")
            .unwrap();
        assert!(mapped.already_adopted);
    }

    /// 同地址不同协议（或不同 Key）是不同身份，不合并。
    #[test]
    fn auto_collect_keeps_same_address_with_another_wire_or_key_apart() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "claude",
            "a",
            "Anthropic 入口",
            claude_row(URL, KEY),
            None,
        );
        insert(
            &conn,
            "kimi",
            "b",
            "Chat 入口",
            json!({ "provider": { "type": "openai", "base_url": URL, "api_key": KEY } }),
            None,
        );
        insert(
            &conn,
            "kimi",
            "c",
            "另一把 Key",
            kimi_row(URL, "sk-****another-fake-key"),
            None,
        );
        let report = auto_collect(&conn, 1700000000).unwrap();
        assert_eq!(report.created.len(), 3);
        assert!(report.merged.is_empty());
    }

    /// 删掉池条目时它的映射跟着走（不留悬空映射），下一次运行重新收拢得到同一个并集。
    #[test]
    fn deleting_a_pool_entry_drops_its_mappings_and_next_run_rebuilds_the_union() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "claude",
            "c1",
            "Claude 上的 A",
            claude_row(URL, KEY),
            None,
        );
        insert(&conn, "kimi", "k1", "Kimi 上的 A", kimi_row(URL, KEY), None);
        auto_collect(&conn, 1700000000).unwrap();
        let pool_id: String = conn
            .query_row("SELECT id FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        super::super::dao::delete_entry(&conn, &pool_id, true).unwrap();
        let mappings: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool_source", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(mappings, 0, "条目的映射要跟着删");

        let again = auto_collect(&conn, 1700000001).unwrap();
        assert_eq!(again.created.len(), 1);
        assert_eq!(again.merged.len(), 1);
        let pool: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pool, 1);
    }

    /// 手动收拢也走去重：池里已有同身份条目时并进去而不是再建一条。
    #[test]
    fn manual_adopt_dedupes_by_identity_too() {
        let conn = conn_with_upstream();
        insert(
            &conn,
            "claude",
            "c1",
            "Claude 上的 A",
            claude_row(URL, KEY),
            None,
        );
        insert(&conn, "kimi", "k1", "Kimi 上的 A", kimi_row(URL, KEY), None);
        auto_collect(&conn, 1700000000).unwrap();
        // 把 kimi 的映射清掉，模拟"自动收拢没跑过、只有 claude 那条在池里"
        conn.execute("DELETE FROM provider_pool_source", [])
            .unwrap();
        let report = adopt(&conn, &["kimi:k1".to_string()], 1700000001).unwrap();
        assert!(report.created.is_empty());
        assert_eq!(report.already.len(), 1);
        let pool: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pool, 1);
    }

    /// 无事可做时预览/自动收拢都零写入：不备份、不建表行、不碰 settings。
    #[test]
    fn pending_check_is_read_only_and_false_once_everything_is_collected() {
        let conn = conn_with_upstream();
        insert(&conn, "claude", "c1", "A", claude_row(URL, KEY), None);
        assert!(has_pending_collection(&conn).unwrap());
        auto_collect(&conn, 1700000000).unwrap();
        assert!(!has_pending_collection(&conn).unwrap());
        let settings_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        let pool_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert!(!has_pending_collection(&conn).unwrap());
        let settings_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        let pool_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM provider_pool", [], |r| r.get(0))
            .unwrap();
        assert_eq!(settings_after, settings_before);
        assert_eq!(pool_after, pool_before);
    }
}
