//! NFR-7 的集成测试：**临时 HOME + 内存库**，断言磁盘上那份生效文件。
//!
//! 单元测试只能证明 L1（`providers` 表里的投影行长什么样）。但用户与 PLAN 的验收
//! 说的是另一层："我改了地址，正在用的那个 agent 的配置文件真的变了"（AC-11.1 的 L2）、
//! "没在用的那个一个字节都没动"、"删掉池条目不会碰任何 agent 的生效文件"（I-7）。
//! 这三条只能靠读磁盘证明——所以有本文件。
//!
//! 三条纪律：
//! 1. **绝不让测试碰到真实用户目录**。用的是仓库自己的 `TempUserHome`（同时改
//!    `HOME` / `USERPROFILE` / `CC_SWITCH_TEST_HOME`），并且每个测试开头都断言
//!    `config::get_home_dir()` 就等于那个临时目录：隔离一旦没生效，先红在这里，
//!    而不是把 `~/.claude`、`~/.codex` 写花了才发现。
//! 2. 环境改动是**进程级**的，所以每个测试都挂 `#[serial]`（agy_config 写文件的测试
//!    用的就是同一个机制），彼此不并发。
//! 3. 只用被批准的那条写文件路径：本模块不直接写生效文件，一律经
//!    `service::apply_entry_with_live` → `ProviderService::sync_current_to_live`（I-3）。

use std::sync::{Arc, MutexGuard};

use serde_json::Value;
use serial_test::serial;

use crate::app_config::AppType;
use crate::codex_config::get_codex_config_path;
use crate::config::get_claude_settings_path;
use crate::database::Database;
use crate::downstream::dao::{self, PoolEntryInput};
use crate::downstream::model::Wire;
use crate::downstream::{schema, service};
use crate::settings;
use crate::store::AppState;
use crate::test_support::TempUserHome;

/// 夹具一律手写假 Key（A-5）：真实 Key 不进代码、fixture、提交或对话。
const FAKE_KEY: &str = "sk-****fake-not-a-real-key";
const OLD_URL: &str = "https://192.0.2.10";
const NEW_URL: &str = "https://192.0.2.99";
/// RFC5737 文档地址段，永远不会解析到真服务。
const OTHER_URL: &str = "https://198.51.100.7";

fn isolated_home() -> TempUserHome {
    let home = TempUserHome::new();
    settings::reload_settings().expect("reload settings for the temp home");
    assert_eq!(
        crate::config::get_home_dir(),
        home.path(),
        "HOME 隔离没生效——再往下跑就会写真实用户目录。这条断言是刹车。"
    );
    home
}

fn conn_of(db: &Database) -> MutexGuard<'_, rusqlite::Connection> {
    db.conn
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 上游真表结构（`Database::memory()` 建）+ 我们两张表，全在内存里。
fn test_state() -> (Arc<Database>, AppState) {
    let db = Arc::new(Database::memory().expect("in-memory database"));
    {
        let conn = conn_of(&db);
        schema::ensure(&conn).expect("downstream schema");
    }
    let state = AppState::new(db.clone());
    (db, state)
}

fn input(id: &str, name: &str, base_url: &str, wire: Wire) -> PoolEntryInput {
    PoolEntryInput {
        id: Some(id.to_string()),
        name: name.to_string(),
        base_url: base_url.to_string(),
        api_key: FAKE_KEY.to_string(),
        wire,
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

fn create(db: &Database, entry: PoolEntryInput) -> crate::downstream::model::PoolEntry {
    let conn = conn_of(db);
    dao::create_entry(&conn, entry).expect("create pool entry")
}

fn assign(db: &Database, pool_id: &str, app_id: &str) {
    let conn = conn_of(db);
    dao::assign(&conn, pool_id, app_id).expect("assign");
}

fn read_json(path: &std::path::Path) -> Value {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读不到 {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} 不是合法 JSON: {e}", path.display()))
}

/// AC-11.1 的 L2：**编辑一次，正在用的那个 agent 的生效文件跟着变，没在用的那个不变**。
///
/// 今天一条池条目最多只有一个 agent 能直连（DEV-PLAN §13.3），所以这里用两条条目、
/// 两个 agent：claude 拿 A 且是当前项，codex 拿 B 且是当前项。改 A 之后——
/// claude 的 `settings.json` 里是新地址；codex 的 `config.toml` 里还是 B 的地址，
/// **并且不含 A 的地址**。这就是"没有连带损伤"的实物证据。
#[test]
#[serial]
fn editing_an_entry_reaches_the_live_file_of_the_agent_that_uses_it() {
    let _home = isolated_home();
    let (db, state) = test_state();

    let entry_a = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    let entry_b = create(
        &db,
        input("pool-b", "Vendor B", OTHER_URL, Wire::OpenAiResponses),
    );
    assign(&db, &entry_a.id, "claude");
    assign(&db, &entry_b.id, "codex");

    let outcome_a =
        service::apply_to_one_app(&state, &entry_a.id, "claude").expect("assign claude");
    assert!(
        matches!(
            outcome_a.state,
            crate::downstream::service::ApplyState::WaitsUntilSwitch
        ),
        "写入了行就应该是 waitsUntilSwitch，拿到 {:?}",
        outcome_a.state
    );
    service::apply_to_one_app(&state, &entry_b.id, "codex").expect("assign codex");

    db.set_current_provider(&AppType::Claude, &entry_a.id)
        .expect("claude current = A");
    db.set_current_provider(&AppType::Codex, &entry_b.id)
        .expect("codex current = B");

    // 改 A，并让 L2 跑一次
    let edited = {
        let conn = conn_of(&db);
        dao::update_entry(&conn, input("pool-a", "Vendor A", NEW_URL, Wire::Anthropic))
            .expect("update entry A")
    };
    let report = service::apply_entry_with_live(&state, &edited).expect("fan out with live sync");
    assert_eq!(
        report.outcomes.len(),
        1,
        "A 只有一个持有者，报告就该只有一条：{:?}",
        report.outcomes
    );

    let claude_live = get_claude_settings_path();
    let env = &read_json(&claude_live)["env"];
    assert_eq!(
        env["ANTHROPIC_BASE_URL"].as_str(),
        Some(NEW_URL),
        "L2 没落到 claude 的生效文件里"
    );
    assert_eq!(
        env["ANTHROPIC_AUTH_TOKEN"].as_str(),
        Some(FAKE_KEY),
        "Key 也要一起落到生效文件"
    );

    let codex_live = get_codex_config_path();
    let codex_text = std::fs::read_to_string(&codex_live)
        .unwrap_or_else(|e| panic!("读不到 {}: {e}", codex_live.display()));
    assert!(
        codex_text.contains(OTHER_URL),
        "codex 的生效文件里应该还是 B 的地址：\n{codex_text}"
    );
    assert!(
        !codex_text.contains(NEW_URL) && !codex_text.contains(OLD_URL),
        "改 A 却漏进了 codex 的生效文件——连带损伤：\n{codex_text}"
    );
}

/// 漂移保护（§4.3）：行被人手改过之后，池的编辑**不覆盖它**，生效文件跟着手改的内容走。
///
/// 这条测的是优先级，不是错误处理：用户手写的配置比"让池的值生效"更值钱。
#[test]
#[serial]
fn a_hand_edited_copy_is_not_overwritten_and_its_live_file_keeps_the_hands_on_edit() {
    let _home = isolated_home();
    let (db, state) = test_state();

    let entry = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    assign(&db, &entry.id, "claude");
    service::apply_to_one_app(&state, &entry.id, "claude").expect("project once");
    db.set_current_provider(&AppType::Claude, &entry.id)
        .expect("claude current");

    // 模拟用户在 agent 页面上手改这个副本的模型名
    let row = db
        .read_provider(&AppType::Claude, &entry.id)
        .ok()
        .flatten()
        .and_then(|r| r.ok())
        .expect("projected row exists");
    let mut hand_edited = row.clone();
    hand_edited.settings_config["env"]["ANTHROPIC_MODEL"] = Value::from("my-own-model");
    db.save_provider(&AppType::Claude, &hand_edited)
        .expect("save hand edit");

    let edited = {
        let conn = conn_of(&db);
        dao::update_entry(&conn, input("pool-a", "Vendor A", NEW_URL, Wire::Anthropic))
            .expect("update entry")
    };
    let report = service::apply_entry_with_live(&state, &edited).expect("fan out");
    let outcome = &report.outcomes[0];
    assert_eq!(
        outcome.state,
        crate::downstream::service::ApplyState::SkippedDrift,
        "手改过的副本必须走 skippedDrift，拿到 {:?}",
        outcome.state
    );
    assert_eq!(
        outcome.reason,
        Some(crate::downstream::service::reason::DRIFT),
        "理由码要让前端拿得到，不能只有一段中文"
    );

    let after = db
        .read_provider(&AppType::Claude, &entry.id)
        .ok()
        .flatten()
        .and_then(|r| r.ok())
        .expect("row still there");
    assert_eq!(
        after.settings_config["env"]["ANTHROPIC_MODEL"].as_str(),
        Some("my-own-model"),
        "手改的模型名被池覆盖了"
    );
    assert_ne!(
        after.settings_config["env"]["ANTHROPIC_BASE_URL"].as_str(),
        Some(NEW_URL),
        "整行被重写=手改也一起没了"
    );
}

/// I-7：删掉一个池条目**不会级联**到任何 agent 的生效文件。
///
/// 这里断的是字节相等（不是"内容看起来还行"）：删除之后两份生效文件与删除前
/// 一模一样。用户此刻的损失上限是"这一行没了，重新指派即可恢复"，
/// 配置文件不会被改成第三种状态。
#[test]
#[serial]
fn deleting_a_pool_entry_leaves_every_live_file_byte_identical() {
    let _home = isolated_home();
    let (db, state) = test_state();

    let entry_a = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    let entry_b = create(
        &db,
        input("pool-b", "Vendor B", OTHER_URL, Wire::OpenAiResponses),
    );
    assign(&db, &entry_a.id, "claude");
    assign(&db, &entry_b.id, "codex");
    service::apply_to_one_app(&state, &entry_a.id, "claude").expect("project claude");
    service::apply_to_one_app(&state, &entry_b.id, "codex").expect("project codex");
    db.set_current_provider(&AppType::Claude, &entry_a.id)
        .expect("claude current");
    db.set_current_provider(&AppType::Codex, &entry_b.id)
        .expect("codex current");
    crate::services::ProviderService::sync_current_to_live(&state).expect("seed live files");

    let claude_path = get_claude_settings_path();
    let codex_path = get_codex_config_path();
    let before_claude = std::fs::read(&claude_path).expect("claude live file exists");
    let before_codex = std::fs::read(&codex_path).expect("codex live file exists");

    let conn = conn_of(&db);
    let report = dao::delete_entry(&conn, &entry_a.id, true).expect("delete with unassign_all");
    assert_eq!(report.removed, entry_a.id);
    assert_eq!(report.unassigned_from, vec!["claude".to_string()]);
    assert!(
        dao::assignments_for_entry(&conn, &entry_a.id)
            .expect("assignments cleared")
            .is_empty(),
        "条目删了但接线还在——残留接线会让下一次扇出去找一个不存在的条目"
    );
    assert!(
        dao::get_entry(&conn, &entry_a.id).expect("query").is_none(),
        "条目没被真删掉"
    );
    assert!(
        dao::get_entry(&conn, &entry_b.id).expect("query").is_some(),
        "删 A 不该把 B 也带走"
    );
    drop(conn);

    assert_eq!(
        std::fs::read(&claude_path).expect("claude live file still there"),
        before_claude,
        "删池条目把 claude 的生效文件改了——I-7 破坏"
    );
    assert_eq!(
        std::fs::read(&codex_path).expect("codex live file still there"),
        before_codex,
        "删 A 却动了 codex 的生效文件——连带损伤"
    );

    // 删掉的条目不能再被指派出去：宁可报错，也不能凭空造出一行投影。
    match service::apply_to_one_app(&state, &entry_a.id, "claude") {
        Ok(outcome) => panic!("条目已删，却仍能把它指派出去：{outcome:?}"),
        Err(err) => log::debug!("expected refusal: {err}"),
    }
}

/// 上游自己建库时**不会**顺手建出我们的两张表：建表发生在第一次真的用到它们的时候
/// （§13.5 的懒建表）。这条测的是"这条分支对真实库做了什么"——答案是：启动路径上
/// 什么都没做，表是我们第一条 pool_* 命令被调用时才出现的。
///
/// 读命令现在也算"用到"（池没有开关，右栏一挂载就查条目）。钉住那一半的不是这条
/// ——是 `commands.rs` 里 `every_command_touching_our_tables_goes_through_ready`
/// 与 `the_write_free_overview_never_touches_our_tables` 那一对源码核对。
#[test]
#[serial]
fn a_fresh_database_has_our_tables_nowhere_until_we_use_them() {
    let _home = isolated_home();
    let db = Database::memory().expect("in-memory database");
    {
        let conn = conn_of(&db);
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' \
                 AND name IN ('provider_pool','provider_assignment')",
                [],
                |r| r.get(0),
            )
            .expect("count tables");
        assert_eq!(
            count, 0,
            "上游建表顺手建了我们的表？§13.5 的懒建表承诺就没了"
        );

        assert_eq!(
            schema::installed_version(&conn),
            None,
            "我们的版本键不该在第一次用到之前就存在"
        );
    }
}

/// 真机跑出来的那个洞（T-70）：**上游的删除只删它自己那张卡**。
///
/// 我们的接线（`provider_assignment`）毫发无损地留在原地，于是右栏一直画着
/// "已指派"，中栏却什么也没有——一个点得动却什么也不发生的开关。这条测试把三件事
/// 钉在一起：①那一行没了要**报得出来**（`projected=false`）；②重新投影真的把行
/// 写回来；③中间那一步**不自动补**（没人替用户决定要不要这一行）。
#[test]
#[serial]
fn a_deleted_projected_row_is_reported_and_re_projection_heals_it() {
    let _home = isolated_home();
    let (db, state) = test_state();
    let entry = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    assign(&db, &entry.id, "claude");
    service::apply_to_one_app(&state, &entry.id, "claude").expect("project once");
    assert_eq!(
        projected_for(&db, "claude", &entry.id),
        Some(true),
        "投影过一次，行就该在"
    );

    // 这一步**故意绕过上游的删除函数**：我们要证的正是"上游删它的卡时，不知道有
    // 接线这回事"。走上游删除路径反而测不到（它有自己的 is_referenced 守卫）。
    {
        let conn = conn_of(&db);
        let removed = conn
            .execute(
                "DELETE FROM providers WHERE id = ?1 AND app_type = ?2",
                rusqlite::params![entry.id, "claude"],
            )
            .expect("simulate upstream's delete");
        assert_eq!(removed, 1, "夹具没删到东西，后面断言无意义");
    }
    assert_eq!(
        projected_for(&db, "claude", &entry.id),
        Some(false),
        "行没了、接线还在——这就是右栏必须说出口的那个不一致"
    );

    // 右栏那颗「重新投影」= 再走一次 assign（幂等：接线行 ON CONFLICT，行重新写出来）
    service::apply_to_one_app(&state, &entry.id, "claude").expect("re-project");
    assert_eq!(
        projected_for(&db, "claude", &entry.id),
        Some(true),
        "重新投影应当把那一行写回来"
    );
}

/// D-14：右栏读的是**全部**接线（与选中哪个 agent 无关），每一行带自己的 `projected`。
///
/// `projected` 是逐 agent 的事实：`providers` 主键是 `(id, app_type)`，所以这里只删 claude
/// 那张卡，claude 那行要是 `false`、codex 那行仍要是 `true`——把两边收成一张集合就错了。
#[test]
#[serial]
fn the_rail_reads_every_assignment_with_its_own_projected_flag() {
    let _home = isolated_home();
    let (db, state) = test_state();
    let a = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    let b = create(
        &db,
        // codex 原生说的是 `openai_responses`：写成 `openai_chat` 会被判成 NeedsRouter，
        // 那样它本来就没有投影行，`projected` 这个逐 agent 的事实就测不出来了。
        input("pool-b", "Vendor B", OTHER_URL, Wire::OpenAiResponses),
    );
    assign(&db, &a.id, "claude");
    assign(&db, &b.id, "codex");
    service::apply_to_one_app(&state, &a.id, "claude").expect("project claude");
    service::apply_to_one_app(&state, &b.id, "codex").expect("project codex");

    {
        let conn = conn_of(&db);
        let removed = conn
            .execute(
                "DELETE FROM providers WHERE id = ?1 AND app_type = ?2",
                rusqlite::params![a.id, "claude"],
            )
            .expect("simulate upstream's delete");
        assert_eq!(removed, 1, "夹具没删到东西，后面断言无意义");
    }

    let views = crate::downstream::commands::all_assignment_views(&conn_of(&db))
        .expect("read every assignment");
    let seen: Vec<(String, String, bool)> = views
        .iter()
        .map(|view| {
            (
                view.assignment.pool_id.clone(),
                view.assignment.app_id.clone(),
                view.projected,
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            ("pool-a".to_string(), "claude".to_string(), false),
            ("pool-b".to_string(), "codex".to_string(), true),
        ],
        "顺序按 (pool_id, app_id)；projected 逐 agent 算"
    );
}

/// 接线在不在，逐条回答（`pool_providers_for_app` 的读法，剥掉 Tauri 外壳）。
fn projected_for(db: &Database, app_id: &str, pool_id: &str) -> Option<bool> {
    let conn = conn_of(db);
    let alive: std::collections::HashSet<String> = dao::projected_ids_for_app(&conn, app_id)
        .expect("projected ids")
        .into_iter()
        .collect();
    dao::assignments_for_app(&conn, app_id)
        .expect("assignments")
        .into_iter()
        .find(|assignment| assignment.pool_id == pool_id)
        .map(|assignment| crate::downstream::commands::projected_flag(assignment, &alive).projected)
}

/// **没指派也要能打开编辑器**（D-11 / T-69）：新建条目只入池（FR-1），那时没有接线行，
/// 而"添加到池之后立刻改一下"是最正常的动作。没有接线就用 [`Assignment::probe`]，
/// 它是投影的一条假接线，**一次库都不写**——这条测试的后半段证的正是这个"不写"。
#[test]
#[serial]
fn an_unassigned_entry_still_translates_into_the_agent_dialect() {
    let _home = isolated_home();
    let (db, _state) = test_state();
    let entry = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));

    {
        let conn = conn_of(&db);
        let out = crate::downstream::commands::translate_out(&conn, &AppType::Claude, &entry.id)
            .expect("没有接线行也要能回填表单");
        assert_eq!(
            out["settingsConfig"]["env"]["ANTHROPIC_BASE_URL"],
            Value::from(OLD_URL),
            "回填里得带着地址，否则编辑=重写"
        );
        assert_eq!(out["name"], Value::from("Vendor A"));
        assert_eq!(out["wire"], Value::from("anthropic"));

        assert!(
            dao::assignments_for_app(&conn, "claude")
                .expect("assignments")
                .is_empty(),
            "翻译是读操作：探针不许变成一条真接线"
        );
        assert!(
            dao::projected_ids_for_app(&conn, "claude")
                .expect("projected ids")
                .is_empty(),
            "翻译不许顺手投影出一行来"
        );
    }
}

/// 说不出这个 agent 的方言时要**拒在理由码上**，不要给半张表单。
///
/// 前端因此有一段退路（`PoolEntryDialog` 的 `dialectApp`）：19 家里今天只有 3 家有
/// 方言，其余窗口打开的是"老家人"的表单，并在上方那句话里说清楚。
#[test]
#[serial]
fn translating_for_an_agent_without_a_dialect_refuses_with_a_reason_code() {
    let _home = isolated_home();
    let (db, _state) = test_state();
    let entry = create(&db, input("pool-a", "Vendor A", OLD_URL, Wire::Anthropic));
    let conn = conn_of(&db);
    let err = crate::downstream::commands::translate_out(&conn, &AppType::Kimi, &entry.id)
        .expect_err("kimi 的方言今天没有登记，必须拒");
    assert!(
        err.starts_with("CAPABILITY_UNKNOWN:"),
        "拒绝码要在最前面：{err}"
    );
}
