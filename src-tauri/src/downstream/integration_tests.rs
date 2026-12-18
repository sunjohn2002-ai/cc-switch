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
        .map(|assignment| {
            crate::downstream::commands::projected_flag(assignment, &alive, false).projected
        })
}

/// **判定拒掉的指派，接线也不写**（§13.1："被拒的组合在任何写入发生之前就被拒"）。
///
/// 这是真机跑出来的洞：早先的指派先写接线、再投影，投影被判定拒掉之后接线还留着，
/// 于是界面画的是"这一份被删掉了 · 重新投影"——而"重新投影"会再撞一次同样的墙。
/// 现在被拒的组合**一个字节都不写**：库里既没有接线，也没有那一行。
#[test]
#[serial]
fn a_refused_assignment_writes_no_wiring_at_all() {
    let _home = isolated_home();
    let (db, state) = test_state();

    // gemini 原生说的是 gemini_native，路由器也转不动 anthropic → 判定表拒
    let entry = create(
        &db,
        input("pool-refused", "Vendor", OLD_URL, Wire::Anthropic),
    );

    let outcome = service::assign(&state, &entry.id, "gemini").expect("assign returns an outcome");
    assert_eq!(outcome.state, service::ApplyState::Blocked);
    assert_eq!(outcome.reason, Some("ROUTER_CANNOT_CONVERT"));

    let conn = conn_of(&db);
    let wired: Vec<String> = dao::assignments_for_app(&conn, "gemini")
        .expect("assignments")
        .into_iter()
        .map(|a| a.pool_id)
        .collect();
    assert!(wired.is_empty(), "被拒的指派不该留下接线：{wired:?}");
}

/// **路由投影写出的那一行，就是中栏里那张卡**（T-25b）。
///
/// codex 原生说的是 openai_responses，这条是 anthropic → 判定为 Routed。以前这一格
/// 什么都不写（"路由投影尚未实现"），于是指派完中栏里什么都没有；现在它写出一行
/// 描述**真上游**的卡，带协议标记，让上游那条路（本地路由）去改写协议。
#[test]
#[serial]
fn a_routed_assignment_writes_the_row_the_centre_column_shows() {
    let _home = isolated_home();
    let (db, state) = test_state();

    let entry = create(
        &db,
        input("pool-routed", "Vendor", OLD_URL, Wire::Anthropic),
    );

    let outcome = service::assign(&state, &entry.id, "codex").expect("assign returns an outcome");
    assert_eq!(outcome.state, service::ApplyState::NeedsRouter);
    assert_eq!(outcome.reason, Some("PROTOCOL_VIA_ROUTER"));

    {
        let conn = conn_of(&db);
        let projected = dao::projected_ids_for_app(&conn, "codex").expect("projected ids");
        assert_eq!(
            projected,
            vec![entry.id.clone()],
            "路由投影的那一行要真的落在 providers 表里——中栏读的就是那张表"
        );
    }

    // read_provider 返回 Option<Result<Provider, Unreadable>>：读不出来的行
    // 在我们这里等同于"没有可用行"。（它自己要拿连接，所以上面那把锁必须先放开。）
    let row = db
        .read_provider(&AppType::Codex, &entry.id)
        .ok()
        .flatten()
        .and_then(|r| r.ok())
        .expect("codex row exists");
    assert_eq!(
        row.meta.as_ref().and_then(|m| m.api_format.as_deref()),
        Some("anthropic"),
        "标记就是上游协议串：上游靠它决定路由怎么改写协议"
    );
    let written = serde_json::to_string(&row.settings_config).unwrap();
    assert!(
        !written.contains("127.0.0.1"),
        "行里不该有路由器地址：路由器地址是设备本地状态，不进这一行"
    );
}

/// **"行不在"分两种，界面说的话不一样**（T-70 的误诊）。
///
/// - 投影出来过、后来那一行没了 → `ever_projected = true` → 界面说"被删掉了 · 重新投影"。
/// - 一次都没投影出来过 → `ever_projected = false` → 说"被删掉了"是撒谎。
#[test]
#[serial]
fn a_wiring_that_was_never_projected_is_not_reported_as_deleted() {
    let _home = isolated_home();
    let (db, _state) = test_state();

    let entry = create(&db, input("pool-never", "Vendor", OLD_URL, Wire::Anthropic));
    // 只写接线，不投影：投影被拒之后接线还留着的那个形状
    assign(&db, &entry.id, "claude");

    {
        let conn = conn_of(&db);
        let views = crate::downstream::commands::all_assignment_views(&conn).expect("views");
        let view = views
            .iter()
            .find(|v| v.assignment.pool_id == entry.id)
            .expect("the wiring is there");
        assert!(!view.projected, "那一行确实不在");
        assert!(
            !view.ever_projected,
            "从来没投影过（接线行上没有指纹）——不能报成'被删掉了'"
        );
    }

    // 投影过一次再删掉那一行：这次才是"被删掉了"
    {
        let conn = conn_of(&db);
        dao::set_projected_hash(&conn, &entry.id, "claude", "sha256:fake").expect("hash");
    }
    let conn = conn_of(&db);
    let views = crate::downstream::commands::all_assignment_views(&conn).expect("views");
    let view = views
        .iter()
        .find(|v| v.assignment.pool_id == entry.id)
        .expect("the wiring is there");
    assert!(!view.projected, "那一行确实不在");
    assert!(
        view.ever_projected,
        "投影过（接线行上有指纹）——这才叫'被删掉了'"
    );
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
    let err = crate::downstream::commands::translate_out(&conn, &AppType::WorkBuddy, &entry.id)
        .expect_err("workbuddy 只走 chat，anthropic 条目在这一门方言里表达不出来，必须拒");
    assert!(
        err.starts_with("PROTOCOL_UNSUPPORTED_NO_ROUTER:"),
        "拒绝码要在最前面：{err}"
    );
}

/// Hermes 是累加式应用：指派（投影）写进 `providers` 表的同时，立刻同步到
/// `~/.hermes/config.yaml` 的 `custom_providers`；收回时两处一起摘掉。
#[test]
#[serial]
fn hermes_assignment_reaches_and_leaves_the_live_yaml() {
    let _home = isolated_home();
    let (db, state) = test_state();
    let entry = create(
        &db,
        input("pool-h", "Hermes Vendor", OLD_URL, Wire::Anthropic),
    );

    let outcome = service::assign(&state, &entry.id, "hermes").expect("assign hermes");
    assert_eq!(
        outcome.state,
        crate::downstream::service::ApplyState::AppliedLive,
        "累加式应用没有当前项：投影出来就是 live，拿到 {:?}",
        outcome.state
    );

    let providers = crate::hermes_config::get_providers().expect("read hermes providers");
    let provider = providers
        .get("pool-h")
        .expect("hermes 的 custom_providers 里有它");
    assert_eq!(provider["base_url"], OLD_URL);
    assert_eq!(provider["api_key"], FAKE_KEY);
    assert_eq!(provider["api_mode"], "anthropic_messages");

    let unassigned = service::unassign(&state, &entry.id, "hermes").expect("unassign hermes");
    assert_eq!(
        unassigned.state,
        crate::downstream::service::ApplyState::AppliedLive,
        "累加式应用收回也要把 live 同步掉，拿到 {:?}",
        unassigned.state
    );
    let providers = crate::hermes_config::get_providers().expect("read hermes providers");
    assert!(
        providers.get("pool-h").is_none(),
        "收回要从 live 摘掉：{providers:?}"
    );
    assert!(
        db.read_provider(&AppType::Hermes, &entry.id)
            .ok()
            .flatten()
            .is_none(),
        "库里那行也一起删掉"
    );
}

/// Pi 不走 `sync_current_to_live`（上游那条总同步跳过它）：指派后要经池自己的直写路径把行
/// 落进 `~/.pi/agent/models.json`，收回时再摘掉（D-20）。
#[test]
#[serial]
fn pi_assignment_reaches_and_leaves_the_live_models_json() {
    let _home = isolated_home();
    let (db, state) = test_state();
    let entry = create(&db, input("pool-pi", "Pi Vendor", OLD_URL, Wire::Anthropic));

    let outcome = service::assign(&state, &entry.id, "pi").expect("assign pi");
    assert_eq!(
        outcome.state,
        crate::downstream::service::ApplyState::AppliedLive,
        "累加式应用投影出来就是 live，拿到 {:?}",
        outcome.state
    );
    let providers = crate::pi_config::read_pi_native_providers().expect("read pi providers");
    let provider = providers.get("pool-pi").expect("pi 的 models.json 里有它");
    assert_eq!(provider["baseUrl"], OLD_URL);
    assert_eq!(provider["apiKey"], FAKE_KEY);
    assert_eq!(provider["api"], "anthropic-messages");

    let unassigned = service::unassign(&state, &entry.id, "pi").expect("unassign pi");
    assert_eq!(
        unassigned.state,
        crate::downstream::service::ApplyState::AppliedLive
    );
    let providers = crate::pi_config::read_pi_native_providers().expect("read pi providers");
    assert!(providers.get("pool-pi").is_none(), "收回要从 live 摘掉");
    assert!(db
        .read_provider(&AppType::Pi, &entry.id)
        .ok()
        .flatten()
        .is_none());
}

/// Mcode 的行要过 `mcode_config::validate_provider`（至少一个模型），所以它验证的是
/// "模型必填的方言也能指派"：池条目没有模型名时用协议默认名占位。
#[test]
#[serial]
fn mcode_assignment_reaches_and_leaves_the_live_config() {
    let _home = isolated_home();
    let (db, state) = test_state();
    let entry = create(
        &db,
        input("pool-mc", "Mcode Vendor", OLD_URL, Wire::Anthropic),
    );

    let outcome = service::assign(&state, &entry.id, "mcode").expect("assign mcode");
    assert_eq!(
        outcome.state,
        crate::downstream::service::ApplyState::AppliedLive,
        "拿到 {:?} / {:?}",
        outcome.state,
        outcome.detail
    );
    let providers = crate::mcode_config::get_providers().expect("read mcode providers");
    let provider = providers.get("pool-mc").expect("mcode live 里有它");
    assert_eq!(provider["options"]["baseURL"], OLD_URL);
    assert_eq!(provider["api"], "anthropic-messages");
    assert!(provider["models"]
        .as_object()
        .is_some_and(|m| !m.is_empty()));

    let unassigned = service::unassign(&state, &entry.id, "mcode").expect("unassign mcode");
    assert_eq!(
        unassigned.state,
        crate::downstream::service::ApplyState::AppliedLive
    );
    let providers = crate::mcode_config::get_providers().expect("read mcode providers");
    assert!(providers.get("pool-mc").is_none(), "收回要从 live 摘掉");
}

/// 该 agent 的原生配置文件里现在有没有这家（读法走各应用自己的 `get_providers`）。
fn live_contains(app: &AppType, id: &str) -> bool {
    match app {
        AppType::OpenCode => crate::opencode_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::OpenClaw => crate::openclaw_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Hermes => crate::hermes_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Pi => crate::pi_config::read_pi_native_providers()
            .unwrap()
            .contains_key(id),
        AppType::Mcode => crate::mcode_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Kimi => crate::kimi_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Dsh => crate::dsh_config::get_providers().unwrap().contains_key(id),
        AppType::Omp => crate::omp_config::get_providers().unwrap().contains_key(id),
        AppType::Copilot => crate::copilot_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::WorkBuddy => crate::workbuddy_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Codebuddy => crate::codebuddy_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::ZCode => crate::zcode_config::get_providers()
            .unwrap()
            .contains_key(id),
        AppType::Qoder => crate::qoder_models::providers(crate::qoder_config::current_edition())
            .unwrap()
            .contains_key(id),
        other => panic!("{other:?} 不是累加式应用，live_contains 不适用"),
    }
}

/// 真实使用路径上，指派之后中栏会读一次 `ProviderService::list`——累加式应用的 list 会把
/// 原生文件里的形状**回写** DB 行（Kimi 补 `provider`、Copilot 展开成文件条目……）；启动时
/// 上游的 `import_*_providers_from_live` 也会把 live 读回的条目写回库（Hermes 补 `name` 与
/// `_cc_source`）。如果回写的形状和我们投影的指纹对不上，收回就会被当成"被手改过"而留下
/// 副本与 live 条目。这一条把 13 家累加式应用逐个走完
/// assign → list → import_from_live → unassign。
#[test]
#[serial]
fn every_additive_agent_survives_a_list_round_trip_before_unassign() {
    use crate::downstream::service::ApplyState;

    let _home = isolated_home();
    let (db, state) = test_state();
    let cases: &[(&str, AppType, Wire)] = &[
        ("opencode", AppType::OpenCode, Wire::Anthropic),
        ("openclaw", AppType::OpenClaw, Wire::Anthropic),
        ("hermes", AppType::Hermes, Wire::Anthropic),
        ("pi", AppType::Pi, Wire::Anthropic),
        ("mcode", AppType::Mcode, Wire::Anthropic),
        ("kimi", AppType::Kimi, Wire::Anthropic),
        ("dsh", AppType::Dsh, Wire::Anthropic),
        ("omp", AppType::Omp, Wire::Anthropic),
        ("copilot", AppType::Copilot, Wire::Anthropic),
        ("workbuddy", AppType::WorkBuddy, Wire::OpenAiChat),
        ("codebuddy", AppType::Codebuddy, Wire::OpenAiChat),
        ("zcode", AppType::ZCode, Wire::Anthropic),
        ("qoder", AppType::Qoder, Wire::Anthropic),
    ];
    for (app_id, app, wire) in cases {
        let id = format!("pool-{app_id}");
        let entry = create(&db, input(&id, &format!("{app_id} vendor"), OLD_URL, *wire));
        let outcome = service::assign(&state, &entry.id, app_id)
            .unwrap_or_else(|e| panic!("{app_id} assign: {e}"));
        assert_eq!(
            outcome.state,
            ApplyState::AppliedLive,
            "{app_id} assign 没到 live：{:?} / {:?}",
            outcome.state,
            outcome.detail
        );
        assert!(live_contains(app, &id), "{app_id} 的 live 里没写进这家");

        crate::services::ProviderService::list(&state, app.clone())
            .unwrap_or_else(|e| panic!("{app_id} list: {e}"));
        // 启动时上游还会把 live 里的原生条目导回库里（`lib.rs` 的 import_*_providers_from_live）。
        // 它们在已有 id 上会更新 settings_config——投影的形状必须是读回的固定点，否则
        // 指纹对不上，收回会被当成"被手改过"而留下副本与 live 条目（真机在 Hermes 上撞到过）。
        let imported = match app {
            AppType::OpenCode => {
                crate::services::provider::import_opencode_providers_from_live(&state)
            }
            AppType::OpenClaw => {
                crate::services::provider::import_openclaw_providers_from_live(&state)
            }
            AppType::Hermes => crate::services::provider::import_hermes_providers_from_live(&state),
            AppType::Pi => crate::services::provider::import_pi_providers_from_live(&state),
            AppType::Omp => crate::services::provider::import_omp_providers_from_live(&state),
            AppType::ZCode => crate::services::provider::import_zcode_providers_from_live(&state),
            _ => Ok(0),
        };
        imported.unwrap_or_else(|e| panic!("{app_id} import_from_live: {e}"));

        if *app_id == "kimi" {
            // 上游不变量：Kimi config.toml 里 `default_model` 所属的那家不能被摘掉。
            // 真实用户的 Kimi 里总有另一家（官方登录或别的配置）；这里补上一家，
            // 让收回走"先把默认交出去、再摘掉"的那条路（见 `yield_kimi_default`）。
            crate::kimi_config::set_provider("kimi-self", kimi_provider_config("kimi-self"))
                .expect("seed another kimi provider");
        }

        let un = service::unassign(&state, &entry.id, app_id)
            .unwrap_or_else(|e| panic!("{app_id} unassign: {e}"));
        assert!(
            db.read_provider(app, &id).ok().flatten().is_none(),
            "{app_id} 收回后库里那行还在（list 回写让指纹对不上 → 被当成手改？）"
        );
        assert!(
            !live_contains(app, &id),
            "{app_id} 收回后 live 里那家还在（{:?}）",
            un.state
        );
        if *app_id == "kimi" {
            assert_eq!(
                crate::kimi_config::current_provider().expect("read kimi default"),
                "kimi-self",
                "收回后 Kimi 的默认模型要交回另一家（否则上游不让摘）"
            );
            assert!(live_contains(app, "kimi-self"), "接过去的那家还在");
        }
    }
}

/// 一份能过 `kimi_config::validate_provider` 的供应商（假 Key · RFC5737 地址）。
fn kimi_provider_config(id: &str) -> Value {
    let mut models = serde_json::Map::new();
    models.insert(
        format!("{id}/m"),
        serde_json::json!({"model": "m", "max_context_size": 128000}),
    );
    serde_json::json!({
        "provider": {"type": "anthropic", "base_url": OTHER_URL, "api_key": FAKE_KEY},
        "models": models,
    })
}

/// Kimi 收回的两条路（D-22）：默认模型正归池条目时——
/// - Kimi 里还有别家：先经上游 `switch_and_commit` 把默认交过去，再摘掉池条目；
/// - Kimi 里只剩这一家：上游没有"清空 config"的写口，如实报 `KIMI_DEFAULT_IN_USE`，
///   库里的行与接线一个字节都不动（不留下"库里说没指派、Kimi 却还在用"的两边不一致）。
#[test]
#[serial]
fn kimi_unassign_hands_the_default_over_or_reports_it_cleanly() {
    use crate::downstream::service::{reason, ApplyState};

    let _home = isolated_home();
    let (db, state) = test_state();
    let entry = create(
        &db,
        input("pool-kimi", "Kimi Vendor", OLD_URL, Wire::Anthropic),
    );

    let assigned = service::assign(&state, &entry.id, "kimi").expect("assign kimi");
    assert_eq!(assigned.state, ApplyState::AppliedLive);
    assert_eq!(
        crate::kimi_config::current_provider().expect("read kimi default"),
        entry.id,
        "空 config 里写进第一家时上游会把它设为默认（这正是下面那条守卫的来源）"
    );

    // 只剩这一家：如实报原因，什么都不动。
    let un = service::unassign(&state, &entry.id, "kimi").expect("unassign returns an outcome");
    assert_eq!(un.state, ApplyState::Failed);
    assert_eq!(un.reason, Some(reason::KIMI_DEFAULT_IN_USE));
    assert!(live_contains(&AppType::Kimi, &entry.id), "live 里那家还在");
    assert!(
        db.read_provider(&AppType::Kimi, &entry.id)
            .ok()
            .flatten()
            .is_some(),
        "live 没摘掉，库里那行也不能删"
    );
    assert_eq!(
        dao::assignments_for_app(&conn_of(&db), "kimi")
            .expect("assignments")
            .len(),
        1,
        "接线也要留着（两边一致）"
    );

    // 来了另一家（真实用户的官方登录）：收回把默认交过去，再把这家的行摘掉。
    crate::kimi_config::set_provider("kimi-self", kimi_provider_config("kimi-self"))
        .expect("seed another kimi provider");
    let un = service::unassign(&state, &entry.id, "kimi").expect("unassign kimi");
    assert_eq!(un.state, ApplyState::AppliedLive, "{:?}", un.detail);
    assert!(!live_contains(&AppType::Kimi, &entry.id), "live 里摘掉了");
    assert!(db
        .read_provider(&AppType::Kimi, &entry.id)
        .ok()
        .flatten()
        .is_none());
    assert!(dao::assignments_for_app(&conn_of(&db), "kimi")
        .expect("assignments")
        .is_empty());
    assert_eq!(
        crate::kimi_config::current_provider().expect("read kimi default"),
        "kimi-self"
    );
}
