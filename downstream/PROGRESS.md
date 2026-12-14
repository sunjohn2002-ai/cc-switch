# 实现进度 / Progress

一句话：**后端 + 数据层 + M0 守卫立住了，M1 四条出口条件凑齐了，前端那批"抖动"查清楚并解决了；T-25 读到底——判定层补上了，接管那一半（T-25b）故意没做。右栏一个像素都还没画，那条 workflow 也还没真跑过一次。**

写给两类读者：给你（早上看），也给以后想接手的社区成员。文末英文摘要。

---

## 1. 现在能用什么，不能用什么

| | 状态 |
| --- | --- |
| Rust 后端（两张自有表、判定、投影、扇出、11 条 `pool_*` 命令） | **可用，但默认关闭**，且没有界面入口 |
| 前端数据层（`types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`，17 个测试） | **可用**，但**没有任何组件调用它**——右栏挂载才会是第一次真调用 |
| 右栏 UI / 组件 | **未开始**（DEV-PLAN T-30..T-36） |
| M0 守卫（`scripts/downstream-guards.mjs` + 28 条测试 + `downstream-guards.yml`） | 判断逻辑**本地全绿**；那条 workflow **一次也没跑过**（未推送，本机无 `act`） |
| 你机器上的 `~/.cc-switch/cc-switch.db` | **一个字节都没被这条分支改过**（见 §4） |
| 远端 fork | 已建，但今晚的提交**还没推送**（A-10：推送要你点头） |
| M1 出口四条（属性测试 / 临时 HOME 集成 / NFR-1 核算 / I-5 守卫） | **凑齐**，逐条对号见 DEV-PLAN §13.10 |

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
| `downstream/integration_tests.rs`（4 条，临时 HOME + 内存库，读磁盘）+ `project.rs` 的 81 组属性测试 | M1 出口（NFR-7 / I-2 / I-7） | 端到端证明：投影行经 `sync_current_to_live` 真能落成一个合法的 claude `settings.json`；删条目后两份生效文件字节相等 |
| `scripts/downstream-guards.mjs` + `tests/config/downstreamGuards.test.ts` + `.github/workflows/downstream-guards.yml` | **T-02** | I-4 / I-5 / NFR-1 触点预算 / I-6 占比 / §13.8 横幅规则，判断逻辑只有一份，测试 import 的就是 CI 跑的那份 |
| `downstream/router.rs`：路由器"这一对协议转不转"的登记表 + 第五个理由码 `ROUTER_CANNOT_CONVERT` | T-25 前半 |
| `DEV-PLAN.md` §13 实现回写 | —— | 规格落后于实现的地方全部写进 §13，§4 只留指路句（§10 口径） |

## 3. 验证（本地结果，不是 CI 结果）

| 命令 | 结果 |
| --- | --- |
| `cargo test --lib downstream::` | **79 passed / 0 failed**（T-25 前半加了 7 条：登记表 6 + 判定 1） |
| `cargo test --lib`（全量） | **5662 passed / 10 failed**：2 条 Windows 符号链接特权缺失（os error 1314，单跑也红，本机没开开发者模式）；其余 8 条全是 `proxy::server`——它们自己起本地监听再连，满载并发下 `ConnectionRefused`，`--test-threads=1` 单跑 **14/14 全绿**。跟前端那批是同一个病（见下一行与 §13.11 末段）：本地这条命令的红不能读成回归。CI 用 nextest（逐测试进程 + 超时），本机没装 nextest，也没替你装 |
| `cargo clippy --lib --tests` | `src/downstream` 零告警 |
| `cargo fmt --check` | 干净（只重排了我们自己的文件） |
| `pnpm typecheck` | 干净 |
| `pnpm knip` | 干净（新数据层的每个导出都有人用；那"有人"目前是测试） |
| `pnpm format:check` | 干净 |
| `node scripts/downstream-guards.mjs` | 基线 `upstream/main`（merge-base `f89bd58e6`）· 改动 23 个文件 = 自有 21 + 触点 **2/5**（`README.md`、`src-tauri/src/lib.rs`）· 新增行自有 6769 / 上游 29 → **99.6%**（I-6 门槛 90%） |
| `tests/config/downstreamGuards.test.ts` | **28 passed** |
| `pnpm test:unit`（全量，默认排程） | 5325/8（横幅红 7）→ 修好后 **5331/2** → 加守卫文件后 **5350/11**。红的始终是同一批：`IconPicker`、`integration/App`、`AppsPage.*`、`PiProviderForm.*`，单跑合跑 156 条全绿——**病因见下一行，已解决** |
| `pnpm test:unit --minWorkers=1 --maxWorkers=50%` | **5361 passed / 0 failed，194s**（两跑复现，不比默认慢）。红的不是断言错，是 `findBy*` 那 1 秒预算被 15 个 jsdom 进程互抢挤爆；自有 job 从此带这两个 flag，守卫测试盯着它们别被删（DEV-PLAN §13.11） |

所以本文件早先那句"本批未跑 pnpm：这批没有前端改动"是错的：跑起来才发现两个上游守卫已经被我先前的提交弄红了（§5.4、§5.5）。**"CI 也绿"这句话现在还是不能说** —— M0 的自有 CI 守卫 workflow（T-5x）还没写，见 §6。

## 4. 为什么你的库是安全的

DEV-PLAN §4.8 原写"首次启动建表（关闭状态）"。实现改成了**第一次真正调用 `pool_*` 写命令时才建表**：

- `lib.rs` 里没有 `setup` 钩子、启动序列里不跑我们任何东西；
- kill switch 缺键即关闭（默认关闭），关闭时读命令返回空、写命令拒绝；
- 前端的 `poolApi` / `usePool*` 已经写好（守卫要求它们存在，§5.4），但**没有任何组件调用**——右栏挂载才会是第一次真调用。

净效果：今晚这批代码即使编译进应用，对你真实的 `~/.cc-switch/cc-switch.db` 也是零写入。回滚还是那句：关开关 + 删两张表，`providers` 从未被改形，所以没有反向迁移。

## 5. 读码与跑门禁读出来的七件事（1–3 → DEV-PLAN §13.1–13.7；4–5 → §13.8；6 → §13.9 与 §12；7 → §13.12）

1. **四态不够用**。判定表在写之前就会拒两类（要路由器 / 不可指派），塞进 `SkippedDrift` 等于撒谎 —— 那个状态专指"没覆盖你，因为你的手改更值钱"。补成六态，每条非成功结局带机器码 `reason` + 人读 `detail`。**界面扇出条因此要多两格**（符号预算还剩余额）。
2. **一条池条目今天最多只有一个 agent 能直连**。三个已登记 agent 各说一种原生协议，而条目只有一个 `wire`。所以 AC-11.1 的"多 agent 同时收到"必然要等 **T-25 路由投影** —— T-25 从"增强"升为那条场景的前置条件。有个测试专门钉住这个登记表形状。
3. **`db.get_current_provider()` 是缓存**（`read_cache` 的 `get_or_load`），写完立刻读可能拿到旧值，失效时机不由我们掌握。改成直接读刚写那一行的 `is_current` 列。
4. **注册命令必须连调用点一起交**。上游守卫 `tests/lib/registeredCommands.test.ts` 要求每条注册过的 `pool_*` 都有前端够得着的调用点——`06b9391d1` 只注册就收工，这条全红。补了 `types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`（纯加性新文件，没花受控触点）。
5. **README 横幅只能用 Markdown 图片**。`tests/config/readmeParity.test.ts` 逐个比对八份 README 里每个 `href=` / `src=`，`ccd43e10c` 给英文版加的那张 `<img src>` 让其余七份各红一条。改成 `![…](…)` 后 39/39 绿。细节写进 DEV-PLAN §13.8。

6. **文档里那条"守卫"指向一个不存在的文件**。DEV-PLAN §12 原本写着 `git diff --quiet -- src-tauri/src/database/schema.rs`——本仓库没有这个文件，版本梯在 `src-tauri/src/database/mod.rs:61`。`git diff --quiet -- <不存在的路径>` 永远返回 0，于是那条 I-4 "守卫"永远绿。写 T-02 时才对上仓库。教训已写进 §13.9：**静默跳过的守卫比没有守卫更糟**，现在基线取不到就 `exit 2`。

7. **`proxy_config` 不是路由表**。T-25 原本设想"写 `proxy_config` 行把条目投给第二个 agent"——那张表其实是每个 app 一行的代理开关与超时/熔断参数。真正的路由指针在**设备本地** `live-state.json`（`ModeState.proxy_route`），由 `mode::controller` 带写前意图与崩溃前滚地维护；路由模式下 agent 的生效文件里写的是 `http://127.0.0.1:15721`，真上游存在 DB 那一行里。**两个连带后果**：I-3 要限定（路由模式下那个文件归控制器写，不归 `sync_current_to_live`），而 `route_mode == true` 不等于"这一对转得动"——`GeminiAdapter` 用的是恒等默认转换器，codex 那个枚举也没有 Gemini 值，所以老判定表一直在替 gemini 许诺一个永远不来的路由器。现在报 `blocked` + `ROUTER_CANNOT_CONVERT`。

4 和 5 都不是实现 bug，是**我先提交了、后来才跑全量**才看见的红——所以 §3 那张表现在才是完整的。

## 6. 明确没做的（不是遗漏，是排期）

| 没做 | 为什么 |
| --- | --- |
| 前端右栏**组件**（T-30..T-36） | 数据层已就位（§2），组件还没画；受控触点 2（`App.tsx` 挂载）留到有东西可看时再花 |
| T-25b：把 agent **接到**本地路由 | 判定层已就位（`downstream/router.rs`）。接管要动的是设备本地模式状态、而且会换掉用户自己选的路由指针（那上面还挂着他自己的故障转移队列）——这一步得是用户点的一下，跟"中心列不许有删除标记"是同一条规矩。剩下三步的形状已经读到底，写在 §13.12 |
| `pool_retry_apply` / `pool_detect_duplicates` / `pool_consolidate` | 依赖前端与 T-25；单独一条命令挂上去也测不出真东西 |
| T-24b：删掉"当前项"时上游怎么收拾 live 文件 | 还没逐支读完 `delete_inner` 的分支；收回路径里那处留了 TODO 注释指向 T-24b |
| workflow 真跑一次 | 文件写好了、逻辑测了，但 Actions 一次没跑（未推送，本机无 `act`）。T-02 的验收"改一份 locale 就红"现在是本地证明的 |
| 其余 16 个 agent 的登记 | 逐个核实写入语义才登记（DEV-PLAN §4.3 把这里列为最大风险点）。今天拒得多，但拒得有理由码 |

## 7. 你早上可能要做的三个决定

1. **推不推**：本地领先 `origin/downstream` 一批提交，全貌跑这条看（不写死条数，写完就过期）：

   ```bash
   git log --oneline origin/downstream..HEAD
   ```

   远端 `upstream` 的 push URL 仍是 `DISABLED-never-push-to-upstream`，只有 `origin`（你的 fork）能推。
2. **默认分支**：fork 的默认分支还是 `main`，README 横幅与界面稿在落地页仍看不见（详见 `d401b060b` 提交说明）。这一步只能在 web 上做。
3. **下一步方向**：你定了 ③ → ② → ①。**③ 做完了**（病因与解法：DEV-PLAN §13.11）；**② 也做到了能安全做到的那一层**——路由器的判断补进判定表了，多 agent 扇出还差"接管"那一半 T-25b，我没有替你按下那个权力（§13.12 末尾三条就是它的全部形状，谁接都够）。现在进 **① T-30 右栏**，那是唯一还没兑现的"看得见"。剩下要你拍的还是只有推送与默认分支两条。

## 8. 环境记录

这台机器原本没有 Rust。已在用户目录装 rustup + rustc（`%USERPROFILE%\.cargo\bin`），用 `--no-modify-path` 装的，**PATH 未改**，所以跑测试要显式带路径：

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test --lib downstream::
```

VS 2022 Community 与 Windows SDK 本来就有，链接器不缺东西。要卸载：删用户目录下的 `.cargo` 与 `rustup` 两个文件夹即可，没有其他残留。

---

## English summary

The backend is implemented and green, off by default. The frontend now has its **data layer** — `src/types/pool.ts`, `src/lib/api/pool.ts`, `src/lib/query/pool.ts` with 17 tests — added because the repo's own guard treats a registered command with no frontend call site as a defect; **no component imports it yet**, so the rail is still unbuilt and the real `~/.cc-switch/cc-switch.db` still sees zero pool writes (tables are created on the first real `pool_*` write, not at startup).

M0's guards landed as three additive files: `scripts/downstream-guards.mjs` (NFR-1 touch budget, I-4 both forms, I-5, I-6 own-code share, the §13.8 banner rule), `tests/config/downstreamGuards.test.ts` (28 tests feeding synthetic input into the same module CI executes), and `.github/workflows/downstream-guards.yml`. Measured today against `upstream/main`: 23 changed files = 21 ours + **2 of 5** controlled touches; 6769 added lines of our own versus 29 upstream → **99.6% own code**, against the ≥90% bar. Two honest limits: **the workflow has never executed** (nothing pushed, no `act` on this machine) — T-02's "edit a locale file and CI goes red" is proven locally by a test, not by a red Actions run; and the frontend suite's apparent flakiness (`IconPicker`, `integration/App`, `AppsPage.*`, `PiProviderForm.*`) turned out to be scheduling, not instability: those failures are `findBy*`'s 1-second budget expiring while 15 jsdom forks compete, and `pnpm test:unit --minWorkers=1 --maxWorkers=50%` runs all 5361 tests green in 194 s — measured twice, no slower than the default. Our job now passes those two flags (no `--retry`, no skipped tests, no snapshot edits), with a guard test watching that nobody removes them (§13.11).

T-25 turned out to be a read, not a write: `proxy_config` is not the routing table (routing lives in device-local `live-state.json`, and in route mode the *controller* — not `sync_current_to_live` — owns that agent's live file), and `route_mode == true` does not mean the router converts *this* pair: `GeminiAdapter` has no transformer at all, so the old decision table promised gemini users a router that will never arrive. `downstream/router.rs` is now the pair-level registry (claude can be served from openai_chat / openai_responses / gemini_native, codex from anthropic / openai_chat, gemini from nothing), checked against upstream's own predicate instead of mirrored, with a fifth reason code `ROUTER_CANNOT_CONVERT`. What it deliberately does **not** do is hand an agent to the router: `set_route` in direct mode only records a preference and touches no file, while `enter_with_route` would also replace a pointer that carries the user's own failover queue — that one needs a click, same principle as "no delete marker in the centre column". The remaining half (T-25b) is spelled out in §13.12.

Findings written back into the spec: six outcome states, not four (§13.1); at most one agent can hold an entry directly under today's registry, so AC-11.1's multi-agent case is gated on T-25 (§13.3); `get_current_provider()` is a cache (§13.4); both upstream call-site guards went red on our own commits and only a *full* test run shows them (§13.8); and DEV-PLAN §12's own I-4 guard pointed at a file that does not exist, so it had been green forever (§13.9). Not done by choice: the rail components, T-25 routed projection, three deferred commands, T-24b's read of upstream's delete path. Nothing was pushed; pushing needs an explicit yes.
