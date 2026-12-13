# 实现进度 / Progress

一句话：**Provider Pool 的后端跑起来了（默认关闭，67 个测试全绿）；前端只落了数据层，右栏一个像素都还没画。**

写给两类读者：给你（早上看），也给以后想接手的社区成员。文末英文摘要。

---

## 1. 现在能用什么，不能用什么

| | 状态 |
| --- | --- |
| Rust 后端（两张自有表、判定、投影、扇出、11 条 `pool_*` 命令） | **可用，但默认关闭**，且没有界面入口 |
| 前端数据层（`types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`，17 个测试） | **可用**，但**没有任何组件调用它**——右栏挂载才会是第一次真调用 |
| 右栏 UI / 组件 | **未开始**（DEV-PLAN T-30..T-36） |
| 你机器上的 `~/.cc-switch/cc-switch.db` | **一个字节都没被这条分支改过**（见 §4） |
| 远端 fork | 已建，但今晚的提交**还没推送**（A-10：推送要你点头） |

功能怎么开（等你想试的时候，在 devtools 控制台里）：

```js
await __TAURI__.core.invoke("pool_set_enabled", { enabled: true });
await __TAURI__.core.invoke("pool_create_entry", { input: {
  name: "Demo Vendor", baseUrl: "https://192.0.2.10",
  apiKey: "sk-****fake-not-a-real-key", wire: "anthropic" } });
await __TAURI__.core.invoke("pool_assign", { poolId: "<返回的 id>", appType: "claude" });
```

没有界面是正常的：T-30 起才有。

## 2. 这批做了什么（对应 DEV-PLAN 的任务号）

| 落地 | 任务号 | 守的规矩 |
| --- | --- | --- |
| `downstream/schema.rs`：两张表 + 版本写进 `settings.downstream_schema_version` | T-20 | NFR-2：不碰 `SCHEMA_VERSION` / `PRAGMA user_version`，有测试钉住 |
| `downstream/model.rs`：投影行**复用池条目 id** | T-21 | 链接不写进 `providers.meta` —— `ProviderMeta` 是强类型结构，上游一次写回就把不认识的键静默丢掉 |
| `downstream/decide.rs`：纯函数判定 + 四个理由码 | T-22 / T-23 | I-8 只读既有 `AppSpec` 位；`native_wires()` 只登记有仓库内证据的三个 agent，其余 16 个显式留空并有守卫测试 |
| `downstream/project.rs`：三个 agent 的配置模板 + 漂移指纹 | T-24 | codex 走 `toml::Value`（上游那条 `format!` 路径会被用户给的 name 写坏）；指纹 = 关键内容 canonical JSON 的 sha256 |
| `downstream/dao.rs`：两张表读写 + 删除事务 | T-26, T-37 后端 | 删除用 SAVEPOINT；仍被指派时默认拒绝（`POOL_STILL_ASSIGNED: <名单>`） |
| `downstream/service.rs`：L1 扇出 + L2 一次同步 + 漂移感知的收回 | T-27, T-28 | I-3：生效文件只有 `ProviderService::sync_current_to_live` 一个出口，本模块不自己写文件 |
| `downstream/commands.rs` + `lib.rs` 注册 | T-29 | 受控触点 1 的两半；11 条命令全部挡 kill switch |
| `src/types/pool.ts` + `src/lib/api/pool.ts` + `src/lib/query/pool.ts` | T-29 的另一半 | 上游守卫 `tests/lib/registeredCommands.test.ts` 把"注册了但前端没人调"当缺陷（见 §5.4）；这一层是加性文件，**没花受控触点** |
| `DEV-PLAN.md` §13 实现回写 | —— | 规格落后于实现的地方全部写进 §13，§4 只留指路句（§10 口径） |

## 3. 验证（本地结果，不是 CI 结果）

| 命令 | 结果 |
| --- | --- |
| `cargo test --lib downstream::` | **67 passed / 0 failed** |
| `cargo test --lib`（全量） | **5658 passed / 2 failed** —— 两个失败是本机 Windows 符号链接特权缺失（os error 1314），单跑同样失败，与本分支无关 |
| `cargo clippy --lib --tests` | `src/downstream` 零告警 |
| `cargo fmt --check` | 干净（只重排了我们自己的文件） |
| `pnpm typecheck` | 干净 |
| `pnpm knip` | 干净（新数据层的每个导出都有人用；那"有人"目前是测试） |
| `pnpm format:check` | 干净 |
| `pnpm test:unit`（全量） | **5325 passed / 8 failed** —— 7 条是我们自己的 README 横幅撞了上游 `readmeParity` 守卫（已修，修后该文件 39/39 绿），1 条 `IconPicker` 在全量并发下抖，单跑 10/10 绿（§5.5） |

所以本文件早先那句"本批未跑 pnpm：这批没有前端改动"是错的：跑起来才发现两个上游守卫已经被我先前的提交弄红了（§5.4、§5.5）。**"CI 也绿"这句话现在还是不能说** —— M0 的自有 CI 守卫 workflow（T-5x）还没写，见 §6。

## 4. 为什么你的库是安全的

DEV-PLAN §4.8 原写"首次启动建表（关闭状态）"。实现改成了**第一次真正调用 `pool_*` 写命令时才建表**：

- `lib.rs` 里没有 `setup` 钩子、启动序列里不跑我们任何东西；
- kill switch 缺键即关闭（默认关闭），关闭时读命令返回空、写命令拒绝；
- 前端的 `poolApi` / `usePool*` 已经写好（守卫要求它们存在，§5.4），但**没有任何组件调用**——右栏挂载才会是第一次真调用。

净效果：今晚这批代码即使编译进应用，对你真实的 `~/.cc-switch/cc-switch.db` 也是零写入。回滚还是那句：关开关 + 删两张表，`providers` 从未被改形，所以没有反向迁移。

## 5. 读码与跑门禁读出来的五件事（1–3 已回写 DEV-PLAN §13，4–5 见 §13.8）

1. **四态不够用**。判定表在写之前就会拒两类（要路由器 / 不可指派），塞进 `SkippedDrift` 等于撒谎 —— 那个状态专指"没覆盖你，因为你的手改更值钱"。补成六态，每条非成功结局带机器码 `reason` + 人读 `detail`。**界面扇出条因此要多两格**（符号预算还剩余额）。
2. **一条池条目今天最多只有一个 agent 能直连**。三个已登记 agent 各说一种原生协议，而条目只有一个 `wire`。所以 AC-11.1 的"多 agent 同时收到"必然要等 **T-25 路由投影** —— T-25 从"增强"升为那条场景的前置条件。有个测试专门钉住这个登记表形状。
3. **`db.get_current_provider()` 是缓存**（`read_cache` 的 `get_or_load`），写完立刻读可能拿到旧值，失效时机不由我们掌握。改成直接读刚写那一行的 `is_current` 列。
4. **注册命令必须连调用点一起交**。上游守卫 `tests/lib/registeredCommands.test.ts` 要求每条注册过的 `pool_*` 都有前端够得着的调用点——`06b9391d1` 只注册就收工，这条全红。补了 `types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`（纯加性新文件，没花受控触点）。
5. **README 横幅只能用 Markdown 图片**。`tests/config/readmeParity.test.ts` 逐个比对八份 README 里每个 `href=` / `src=`，`ccd43e10c` 给英文版加的那张 `<img src>` 让其余七份各红一条。改成 `![…](…)` 后 39/39 绿。细节写进 DEV-PLAN §13.8。

4 和 5 都不是实现 bug，是**我先提交了、后来才跑全量**才看见的红——所以 §3 那张表现在才是完整的。

## 6. 明确没做的（不是遗漏，是排期）

| 没做 | 为什么 |
| --- | --- |
| 前端右栏**组件**（T-30..T-36） | 数据层已就位（§2），组件还没画；受控触点 2（`App.tsx` 挂载）留到有东西可看时再花 |
| T-25 路由投影 | 需要先读懂上游本地路由器怎么写 `proxy_config` 行；写半套配置比不写更坏（判定表今天就是为此而拒） |
| `pool_retry_apply` / `pool_detect_duplicates` / `pool_consolidate` | 依赖前端与 T-25；单独一条命令挂上去也测不出真东西 |
| T-24b：删掉"当前项"时上游怎么收拾 live 文件 | 还没逐支读完 `delete_inner` 的分支；收回路径里那处留了 TODO 注释指向 T-24b |
| M0 CI 守卫（I-4/I-5 不变量 workflow） | 还没写；在这之前所有验证都只是本地验证。写的时候必须跑**全量** `pnpm test:unit`——§5.4 / §5.5 两次红都只有全量才看得见 |
| 其余 16 个 agent 的登记 | 逐个核实写入语义才登记（DEV-PLAN §4.3 把这里列为最大风险点）。今天拒得多，但拒得有理由码 |

## 7. 你早上可能要做的三个决定

1. **推不推**：本地领先 `origin/downstream` 一批提交，全貌跑这条看（不写死条数，写完就过期）：

   ```bash
   git log --oneline origin/downstream..HEAD
   ```

   远端 `upstream` 的 push URL 仍是 `DISABLED-never-push-to-upstream`，只有 `origin`（你的 fork）能推。
2. **默认分支**：fork 的默认分支还是 `main`，README 横幅与界面稿在落地页仍看不见（详见 `d401b060b` 提交说明）。这一步只能在 web 上做。
3. **下一步方向**：三条都合理，我建议 ①。
   - ① 先把 M0 的 CI 守卫 + `pnpm` 门禁跑起来，让"绿"这个字有资格说；
   - ② 直接开 T-30 前端（看得见东西，但会撞受控触点 2）；
   - ③ 先做 T-25 路由投影（把"一次编辑扇出到多 agent"真跑通，价值最高但风险也最高）。

## 8. 环境记录

这台机器原本没有 Rust。已在用户目录装 rustup + rustc（`%USERPROFILE%\.cargo\bin`），用 `--no-modify-path` 装的，**PATH 未改**，所以跑测试要显式带路径：

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test --lib downstream::
```

VS 2022 Community 与 Windows SDK 本来就有，链接器不缺东西。要卸载：删用户目录下的 `.cargo` 与 `rustup` 两个文件夹即可，没有其他残留。

---

## English summary

The Provider Pool backend is implemented and green, off by default; no frontend work was done. Nine new files under `src-tauri/src/downstream/` plus 16 purely additive lines in `lib.rs` (the two halves of controlled touch 1: `mod downstream;` and 11 `pool_*` commands). Verification is **local only**: 67/67 module tests, 5658 crate-wide tests passing with two pre-existing Windows symlink-privilege failures, clippy and rustfmt clean on our directory. Our tables are created on the first real pool write rather than at startup, so this branch performs zero writes to the user's real `~/.cc-switch/cc-switch.db` while the rail does not exist yet.

Three findings from reading the code were written back into DEV-PLAN §13: the per-agent outcome needs six states, not four (refusals raised before any write are not drift); with today's `native_wires()` registry at most one agent can hold an entry directly, so multi-holder fan-out is gated on T-25; and `get_current_provider()` is a cache, so `is_current` must be read from the row just written.

Not done, by choice: the frontend rail, T-25 routed projection, three deferred commands, the T-24b verification of upstream's delete path, and the M0 CI guards — until the workflow exists, "CI is green" is not a claim anyone should make from this document. Nothing was pushed; pushing needs an explicit yes.
