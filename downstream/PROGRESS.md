# 实现进度 / Progress

一句话：**后端 + 数据层 + M0 守卫立住了，M1 四条出口条件凑齐了，前端"抖动"查清楚并解决了；T-25 读到底——判定层补上了，接管那一半（T-25b）故意没做。右栏画出来了，而且真在窗口里跑过一遍：五态截图入库，跑这一趟还揪出一个测试结构上永远看不见的中文文案缺陷。**

第四批开始写代码了：前三批立的方案里最小那块（**读得出 + 收得进**）落了地，见 §2 最后六行与 DEV-PLAN §13.18。再往前数，第三批同样不写代码，是把"原版填过的 provider 本 fork 要能读出来"这句话**拆成三个问题**并给出方案（[DEV-PLAN §4.11](DEV-PLAN.md)）——其中第一个的答案已经成立：**读得到**，因为两个 app 本来就共用同一份库。缺的是"收进池"那一步，以及一个新决定要你拍（D-5：要不要独立数据目录）。紧接着的第二批也一样不写代码：把"各方言抽成统一语言、指派时自动翻回去"落成了 §4.12（盘点出**六份方言知识副本**，方案是把语义 IR 坐在上游投影层**之上**，M5 八条任务，0 受控触点）。第三批还是方案（§4.13）：**首次安装把所有方言提出来并成去重并集、指派时翻成该族方言写进原版的文件**——顺手抓到两处要命的东西（累加式 13 家"行存在 = 已在文件里"，我们的扇出报告照切换式画错了族；`project.rs` 手抄的模型默认值是第六份会漂的副本），并把"最大限度匹配原版"落成一条待你点头的候选不变量 **I-10「与原版同形」**（D-7）。

写给两类读者：给你（早上看），也给以后想接手的社区成员。文末英文摘要。

---

## 1. 现在能用什么，不能用什么

| | 状态 |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rust 后端（两张自有表、判定、投影、扇出、14 条 `pool_*` 命令） | **可用，但默认关闭**；开关在右栏标题行上（也可以继续用控制台） |
| 前端数据层（`types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`，17 个测试） | **可用**，右栏已经在用它 |
| 右栏 UI / 组件（T-30 / T-31 / T-34 / T-35）                                        | **能看了，而且在真窗口里看过**：五态截图在 [`screenshots/`](screenshots/)，复现脚本在 [`tools/`](tools/)。池头那颗「添加供应商」就是上游那颗（同一个对话框），右栏挂在页头下面那一层；指派另外两档（拾取-点选 / 拖放）与扇出呈现（T-36）没做 |
| M0 守卫（`scripts/downstream-guards.mjs` + 29 条测试 + `downstream-guards.yml`） | 判断逻辑全绿，而且推送后**第一次在 CI 真跑了一次**（run 49569649509）：脚本本体绿、前端门禁在 Linux 全绿；两处红——那个 job 没装依赖（127），以及 Clippy（本机复现不出来，未定论）。逐条在 §13.16 |
| 你机器上的 `~/.cc-switch/cc-switch.db` | **一个字节都没被这条分支改过**（见 §4） |
| 原版填过的那些 provider（本机实测 32 行 / 9 个 agent） | **读得出来，也收得进池了**：`pool_inventory` 报家数、`pool_scan_providers` 出候选、预览里勾完 `pool_adopt_providers` 收进池（源行一条不动，收拢前整库备份）。**今天能读的是 claude / codex / gemini 三家**，全部走上游现成的读法；另外 16 家给理由码 `NO_READER`，不猜形状。还没收的是 `provider_endpoints` 的备用地址、`universal_providers` 那坨 JSON、累加式 13 家**只在 agent 自己文件里**的条目（DEV-PLAN §4.13-A 那四样，今天只做了 `providers` 表这一样） |
| 远端 fork | `downstream` 分支**已推送**到 `9b7bdc799`（那 4 个文档提交是人点头推的，A-10 一次授权只管一次）；今晚新写的**两个提交在本地**——代码 `6597513c9` 与改这两份文档的那一个——按同一条规矩等你一句话再推。`upstream` 的 push URL 仍是 `DISABLED-never-push-to-upstream`，只有 `origin` 能推 |
| M1 出口四条（属性测试 / 临时 HOME 集成 / NFR-1 核算 / I-5 守卫） | **凑齐**，逐条对号见 DEV-PLAN §13.10 |

功能怎么开：任何一个 agent 页，右栏标题行那个开关就是（它写的就是 `pool_set_enabled`）。想用控制台也一样：

```js
await __TAURI__.core.invoke("pool_status");            // 先看当前状态，读命令不挡 kill switch
await __TAURI__.core.invoke("pool_create_entry", {
  input: {
    name: "Demo Vendor",
    baseUrl: "https://192.0.2.10",
    apiKey: "sk-****fake-not-a-real-key",
    wire: "anthropic",
  },
});
await __TAURI__.core.invoke("pool_assign", {
  poolId: "<返回的 id>",
  appType: "claude",
});
```

界面上今天能做的就这些：建条目、指派 / 收回、看判定理由。**归并（M4）与"接到本地路由"（T-25b）没有按钮**——后端也还没有那条路，不给一个点了没反应的按钮。

## 2. 这批做了什么（对应 DEV-PLAN 的任务号）

| 落地 | 任务号 | 守的规矩 |
| --------------------------------------------------------------------------------------------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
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
| `downstream/router.rs`：路由器"这一对协议转不转"的登记表 + 第五个理由码 `ROUTER_CANNOT_CONVERT` | T-25 前半 | 不复制上游判断：测试拿上游自己的谓词（`should_convert_codex_responses_to_anthropic`、`UpstreamWire::from_claude_api_format`）复核我们登记的每一格，上游改触发条件就会红 |
| `src/components/pool/`：`poolState.ts`（五态与计数的唯一算法）+ `PoolEntryRow` + `PoolRail` + `PoolAssignedView` | **T-30 / T-35** | §4.6 的五态与"任何计数同源于一次查询"；`⊕/⊖` 动作槽位置固定、不靠 hover、判定没回来之前禁用；补集行只承载"指派"一个动作 |
| `src/i18n/pool/`（`en.json` + `zh.json` + `index.ts`）+ `poolBundle.test.ts` | **T-34** | I-5：八份上游 locale 零 diff，文案走 `addResourceBundle`；键取裸 `i18next` 单例（§5.8）；en/zh 键树对齐由测试钉住 |
| `src/App.tsx` 挂载右栏 + 中栏包层 | **T-31（受控触点 2）** | 右栏挂在 `renderAppPage()` 里正文那一行、**页头下面**（不是 `</main>` 之后，§13.15），设置页不挂；池开着时页头那颗「添加供应商」让位给池头那颗（点开同一个 `AddProviderDialog`）；`ProviderList.tsx` 依旧零改动 |
| `tests/msw/handlers.ts` 加 11 条 `pool_*` 的惰性默认答案 | T-31 的账单 | 默认"未启用 + 空池"= 真实安装没人开过时的样子，所以已有 App 断言看见的界面不变 |
| `tests/config/localeParity.test.ts` 的 `exists()` 认我们的 bundle | T-34 的账单（**受控触点 6**） | 只加一支"也查我们那份"；没并进 `reference`，否则等于要求另外七语翻译一份它们不发的 bundle（+13 行） |
| `downstream/codec.rs`：把原版填过的行**读成语义 Draft**（地址 / Key / 协议 / 模型）+ `Loses` 清单 + 四个拒绝理由码 | **T-44 的前半** | 不抄第七份方言知识：claude / gemini 走上游 `ClaudeProjection::of` / `GeminiProjection::of`，codex 走 `extract_codex_api_key` + `active_provider_str`；另外 16 家 `NO_READER`，不猜。一条 `parse(render(ir)) == ir` 回环测试钉住方向 |
| `downstream/inventory.rs`：只读计数 + 候选清点 + 收拢 + 官方卡过滤 + 每安装盐 | **T-60 / T-61 / T-45 / T-46** | 官方种子与订阅卡 import 上游常量与 `is_official_for_app`，不手抄名单；去重键 = 归一化地址 + 协议 + 带盐 `keyHash`；**明文 Key 不过 IPC**（界面只拿尾四位与指纹，提交只回 `sourceKey`，凭据由后端回库里再读） |
| `downstream/schema.rs` 升到 v2：`provider_pool.source_key` + 唯一索引 | T-46 的幂等那一半 | 加列 → 回填 → **最后**才建唯一索引；两条测试分别钉「升级不丢行」与「没有来源键的行仍可多条共存」（I-4：仍走自有版本键） |
| `downstream/model.rs`：模型默认值改为**调用上游构造器** + 一条漂移报警测试 | T-65 前半 | `project.rs` 手抄的 `claude-sonnet-4-20250514` 那类默认值是第六份会漂的副本；现在兜底值由 `upstream_shell_row()` 现问 `to_*_provider`，测试盯着「我们的兜底仍是上游的默认」 |
| `src/components/pool/PoolImportDialog.tsx` + 右栏两处入口（关闭态那张卡 / 空池那条链接） | **T-45 的壳 / T-64** | 默认一条不勾（FR-8）；同地址不同 Key 的组单选，不选出一条就不给提交（AC-18.2）；没进候选的行连理由码一起列出来；收拢完那句「备份已做、源行未动」 |
| 三条命令 + `poolInventory/Scan/Adopt` 前端三件 + zh/en 文案 + MSW 默认答案 | T-60 / T-45 / T-64 的接线 | 前两条**不受 kill switch 挡**（理由与 `pool_status` 同一条：开关要画得出来就得先有东西可问），第三条受挡且有写前备份；`tests/lib/poolApi.test.ts` 钉住命令名与「载荷里没有凭据形状的东西」 |
| `DEV-PLAN.md` §13 实现回写 | —— | 规格落后于实现的地方全部写进 §13，§4 只留指路句（§10 口径） |

## 3. 验证（本地结果，不是 CI 结果）

| 命令 | 结果 |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo test --lib downstream::` | **118 passed / 0 failed**（本批重跑；`downstream::codec` 13 条 + `downstream::inventory` 17 条是新写的两家读取器与三步命令，其余为既有模块） |
| `cargo test --lib`（全量） | 本批连跑四次同一对结果：**5709 passed / 2 failed / 14 ignored**。那 2 条红是本机缺符号链接特权（`os error 1314`，未开开发者模式）的上游测试，与本批无关；第一次满载跑还见过 3 条没留下名字的并发红，后三次都没复现（本批没抓它，是个记录缺口）。上一版这里写的 **5662 passed / 10 failed**：2 条 Windows 符号链接特权缺失（os error 1314，单跑也红，本机没开开发者模式）；其余 8 条全是 `proxy::server`——它们自己起本地监听再连，满载并发下 `ConnectionRefused`，`--test-threads=1` 单跑 **14/14 全绿**。跟前端那批是同一个病（见下一行与 §13.11 末段）：本地这条命令的红不能读成回归。CI 用 nextest（逐测试进程 + 超时），本机没装 nextest，也没替你装 |
| `cargo clippy --lib --tests` | `src/downstream` 零告警 |
| `cargo fmt --check` | 干净（只重排了我们自己的文件） |
| `pnpm typecheck` | 干净 |
| `pnpm knip` | 干净（右栏挂上之后仍然干净：数据层的导出现在真的被组件用着，不再只有测试用） |
| `pnpm format:check` | 干净 |
| `node scripts/downstream-guards.mjs` | 基线 `upstream/main`（merge-base `f89bd58e6`）· 改动 **56 个文件 = 自有 51 + 触点 5/6**（`lib.rs`、`README.md`、`App.tsx`、`tests/config/localeParity.test.ts`、`tests/msw/handlers.ts`）· 新增行自有 14484 / 上游 199 → **98.6%**（I-6 门槛 90%。上游那一栏从 174 涨到 199，本批只动了 `tests/msw/handlers.ts` 那一格——三条惰性默认答案，一行上游运行时代码没碰。注意这脚本读的是 `mergeBase..HEAD`，**只看已提交的树**：工作区里没提交的东西不计，所以跑它之前要先提交（上一版这里写 41 个文件 / 98.4%，就是代码还没提交时量的；自有那一栏也还是个当天快照——改这两份文档本身就会挪它，上游那一栏才是稳定的那半）。**NFR-1 的 ≤5 已按 DEV-PLAN §4.1 第 7 条的书面流程显式提到 ≤6** —— 那是上一批唯一一次改自家规约，多出来的两格都是测试替身与上游测试，一行运行时代码没多碰，本批没有再动预算 |
| `tests/config/downstreamGuards.test.ts` | **29 passed**（跑在 jsdom 那个 project 里：它不在 node-unisolated 的 include 名单上，单跑别带 `--project=node-unisolated`，会得到"No test files found"） |
| `pnpm test:unit`（全量，默认排程） | 5325/8（横幅红 7）→ 修好后 **5331/2** → 加守卫文件后 **5350/11**。红的始终是同一批：`IconPicker`、`integration/App`、`AppsPage.*`、`PiProviderForm.*`，单跑合跑 156 条全绿——**病因见下一行，已解决** |
| `pnpm test:unit --minWorkers=1 --maxWorkers=50%` | **5361 passed / 0 failed，194s**（两跑复现，不比默认慢）。红的不是断言错，是 `findBy*` 那 1 秒预算被 15 个 jsdom 进程互抢挤爆；自有 job 从此带这两个 flag，守卫测试盯着它们别被删（DEV-PLAN §13.11） |
| `pnpm test:unit --project=jsdom tests/components/pool`            | **30 passed**（`poolState` 7 + `PoolRail` 13 + `poolBundle` 10；后者含新加的那条**每种语言里五态句子两两不同**，英文与中文各一条）。这批唯一"红了再修"的一条在动作槽：判定没回来之前它是禁用的，测试原来直接 `fireEvent.click` 等于点了个寂寞——**修的是测试，不是那个禁用**                                                                                                                                                                                                                                                                          |
| `pnpm test:unit --minWorkers=1 --maxWorkers=50%`（挂上右栏之后） | **5392 passed / 0 failed**（389 个文件，223s；换按钮之后重跑，仍 0 红）。挂载当天它先红过 15 条，四条账单逐条对上号 → §5.8 |
| 本批：`npx vitest run`（全量） | **390 个文件 / 5407 条 = 5406 passed / 1 failed**。唯一那条红是 `IconPicker`「lists library icons」在满载时 1.8s 超时；单独跑 10 条全绿，与 `integration/App` + `tests/components/pool` 并跑 78 条也全绿 → 就是 §13.11 那个排程病，不是回归（自有 job 已带 `--minWorkers/--maxWorkers`）。MSW 那边先红过一批（20 条 `App integration`）：新增的 `pool_inventory` 在默认答案表里没有条目，setup 里那条"没处理过的请求就报错"把它抓出来了——**这是那条守卫在替我们干活**，补三条惰性默认答案即全绿（§5.4 同一笔账） |
| 本批：`npx vitest run tests/components/pool tests/lib/poolApi.test.ts tests/hooks/poolQueries.test.tsx` | **6 个文件 / 62 条全绿**（`PoolImportDialog` 7 条是新的：默认不勾、勾了才提交、提交只带 `sourceKey`、冲突组不选不给解锁、已收拢的行灰着不计入、收拢完给条数、没东西可收拢时不画空列表）。外加守卫那 29 条一起跑 = 7 文件 / 91 条 |
| `pnpm tauri dev`（临时 HOME + 换 identifier）+ UI Automation 驱动 | **五态全部在真窗口拍到**（[`screenshots/`](screenshots/)），跑法与四个坑写在 [`tools/README.md`](tools/README.md)。这趟的产出不是截图，是**三个测试结构上看不见的缺陷**：中文里 `allAssigned` 与 `partial` 是同一句话（§5.9）、开关标签不对称、加号出现两次。顺带真验了一次漂移：手改投影行 → 收回 → 再指派，界面报漂移，**库里那串手改标记还在**                                                                                                                                                                                                  |

所以本文件早先那句"本批未跑 pnpm：这批没有前端改动"是错的：跑起来才发现两个上游守卫已经被我先前的提交弄红了（§5.4、§5.5）。**"CI 也绿"这句话现在还是不能说** —— M0 的自有 CI 守卫 workflow（T-5x）还没写，见 §6。

## 4. 为什么你的库是安全的

DEV-PLAN §4.8 原写"首次启动建表（关闭状态）"。实现改成了**第一次真正调用 `pool_*` 写命令时才建表**：

- `lib.rs` 里没有 `setup` 钩子、启动序列里不跑我们任何东西；
- kill switch 缺键即关闭（默认关闭），关闭时读命令返回空、写命令拒绝；
- 前端的 `poolApi` / `usePool*` 已被右栏调用，但**右栏本身在 `pool_status.enabled=false` 时只画一块说明板**，中栏包层更是零 DOM 插入；唯一会写的那一下是用户去碰标题行那个开关。

净效果：今晚这批代码即使编译进应用，对你真实的 `~/.cc-switch/cc-switch.db` 也是零写入。回滚还是那句：关开关 + 删两张表，`providers` 从未被改形，所以没有反向迁移。

## 5. 读码、跑门禁、跑真应用读出来的十三件事（1–3 → DEV-PLAN §13.1–13.7；4–5 → §13.8；6 → §13.9 与 §12；7 → §13.12；8 → §13.13；10 → §13.15；11 → §4.11 与 §13.17；12 → §4.12；13 → §4.13）

1. **四态不够用**。判定表在写之前就会拒两类（要路由器 / 不可指派），塞进 `SkippedDrift` 等于撒谎 —— 那个状态专指"没覆盖你，因为你的手改更值钱"。补成六态，每条非成功结局带机器码 `reason` + 人读 `detail`。**界面扇出条因此要多两格**（符号预算还剩余额）。
2. **一条池条目今天最多只有一个 agent 能直连**。三个已登记 agent 各说一种原生协议，而条目只有一个 `wire`。所以 AC-11.1 的"多 agent 同时收到"必然要等 **T-25 路由投影** —— T-25 从"增强"升为那条场景的前置条件。有个测试专门钉住这个登记表形状。
3. **`db.get_current_provider()` 是缓存**（`read_cache` 的 `get_or_load`），写完立刻读可能拿到旧值，失效时机不由我们掌握。改成直接读刚写那一行的 `is_current` 列。
4. **注册命令必须连调用点一起交**。上游守卫 `tests/lib/registeredCommands.test.ts` 要求每条注册过的 `pool_*` 都有前端够得着的调用点——`06b9391d1` 只注册就收工，这条全红。补了 `types/pool.ts` + `lib/api/pool.ts` + `lib/query/pool.ts`（纯加性新文件，没花受控触点）。
5. **README 横幅只能用 Markdown 图片**。`tests/config/readmeParity.test.ts` 逐个比对八份 README 里每个 `href=` / `src=`，`ccd43e10c` 给英文版加的那张 `<img src>` 让其余七份各红一条。改成 `![…](…)` 后 39/39 绿。细节写进 DEV-PLAN §13.8。

6. **文档里那条"守卫"指向一个不存在的文件**。DEV-PLAN §12 原本写着 `git diff --quiet -- src-tauri/src/database/schema.rs`——本仓库没有这个文件，版本梯在 `src-tauri/src/database/mod.rs:61`。`git diff --quiet -- <不存在的路径>` 永远返回 0，于是那条 I-4 "守卫"永远绿。写 T-02 时才对上仓库。教训已写进 §13.9：**静默跳过的守卫比没有守卫更糟**，现在基线取不到就 `exit 2`。

7. **`proxy_config` 不是路由表**。T-25 原本设想"写 `proxy_config` 行把条目投给第二个 agent"——那张表其实是每个 app 一行的代理开关与超时/熔断参数。真正的路由指针在**设备本地** `live-state.json`（`ModeState.proxy_route`），由 `mode::controller` 带写前意图与崩溃前滚地维护；路由模式下 agent 的生效文件里写的是 `http://127.0.0.1:15721`，真上游存在 DB 那一行里。**两个连带后果**：I-3 要限定（路由模式下那个文件归控制器写，不归 `sync_current_to_live`），而 `route_mode == true` 不等于"这一对转得动"——`GeminiAdapter` 用的是恒等默认转换器，codex 那个枚举也没有 Gemini 值，所以老判定表一直在替 gemini 许诺一个永远不来的路由器。现在报 `blocked` + `ROUTER_CANNOT_CONVERT`。

8. **"加一个右栏"的真实账单不是 19 行 `App.tsx`。** 组件自己 21 条测试三次全绿，挂上之后全量前端红了 15 条，四条都不是组件的断言在闹：① 自有 bundle 那条 `import i18n from "@/i18n"` 把**应用自己的语言包加载**拽进了 `App.tsx` 的静态 import 图（上游没有一条这样的 import），13 条依赖"那时还没加载完"的断言从 `nav.usage` 变成 `Usage`——改成取裸 `i18next` 单例，同一个对象、不动那张图；② 注册自有 bundle 必须等 `initialized`，否则 `hasLoadedNamespace("translation")` 提前为真；③ `tests/setupTests.ts` 把"没 handler 的 Tauri 命令"判失败，11 条 `pool_*` 得在 `tests/msw/handlers.ts` 里给惰性默认答案；④ 上游那条"每个字面 `t()` 键都要在 `en.json` 里"不认识自有 bundle，得给它认。**谁 import 一个带启动副作用的模块，谁就替全应用按下了按钮**——这条最贵，因为写的时候完全看不见。四条的完整版与钉子测试在 DEV-PLAN §13.13。

9. **中文里"全部已分派"和"分派了一半"曾是同一句话。** `pool.state.allAssigned_other` 与 `partial_other` 字面相同，中文界面上五态塌成三态，而当时那 21 条组件测试全绿——它们渲染的是**英文**，英文那两条本来就不同。**只测一种语言的文案，测不出某个状态在另一种语言里消失了。** 补的守卫按每种语言断言五态句子两两不同，并当场把旧文案喂回去验过它真会红。同一趟还看见开关标签不对称（`启用 Provider 池` / `关闭`，害我把刚启用的池又关了）与 `＋ 添加` 里加号出现两次。细节与另外三件事（单实例锁、DPI 让截图只拍到 2/3、drift 在真应用上验通）在 DEV-PLAN §13.14。

10. **两颗「添加」是同一个动作的两个名字，不是一个动作。** 用户的话是「请直接用原版黄色的『添加供应商』按钮」——连同它打开的那个页面。于是池头那颗复用上游的 `variant`、上游的文案键、上游的对话框，我们自造的三字段小表单降级成它下面一条次级链接（那条才是唯一写 `pool_create_entry` 的入口，而`registeredCommands` 守卫不许一条注册命令没有调用点）。改名过程中「添加到池」在**英文里**与表单提交键撞成同一个名字，中文不撞——§13.14 那条病的反向症状，守卫已补并验红。

11. **"原版填的 provider 读不出来"这句话里其实有三个问题，其中一个今天已经成立。** 只读跑了一遍真库：fork 与原版本来就共用 `~/.cc-switch/cc-switch.db`（那个路径**不由 bundle identifier 派生**），所以"看得见"不用写一行代码——看着读不出来的是 dev 跑在 `CC_SWITCH_TEST_HOME` 的空库里（副本喂法见 [`tools/README.md`](tools/README.md) 第 5 节）。真库给出四条只有码里读不到的约束：`providers` 有 4 列不在建表 DDL 里（外来库必须按 `table_info` 取列交集）、备用 URL 在 `provider_endpoints` 那张表里、`universal_providers` 是 `settings` 里的一坨 JSON 而不是表（这类卡入池是**无损**的）、以及 `providers.id` 有三个命名空间（`pool-*` / `universal-{app}-*` / 其余）——来源光看前缀就能判，不必碰 `providers.meta`。顺手读出一个真风险：**上游那三条"整库换镜像"的路径（导入 SQL / 恢复备份 / WebDAV 同步）结果 = 镜像里有什么就是什么**——从原版同步或导入一次，我们那两张表连同开关键一起消失，界面只是回到关闭态，看不出用户的条目是被换掉的；反过来，从**本 fork** 做的备份恢复则池跟着一起回来（所以搬测试机拷 `cc-switch.db` 就连池一起搬）。方案在 §4.11，测量与那个风险在 §13.17。

12. **"各方言抽成统一语言"这件事，上游已经走了一半，而缺的那一半不在它缺的地方。** 盘出来的事实：方言存在三层（库内 `settings_config`、agent 自己的生效文件、`meta` / `provider_endpoints` / `provider_health` / `settings.universal_providers` 那一堆附属），但**方言知识有六份副本**——`live/floor.rs` 的关键字段清单、`live/project/*` 那五个 `*Projection`（`of` 读 / `direct_patch` 写文件 / `store_into_row` 写回行，三个方向都在）、`{agent}_editor.rs`、`{agent}_direct.rs` + `proxy/providers/*`、前端 ~15 份表单，加上**我们自己的 `native_wires()` 与 `project.rs` 的 match**。它们不一致时不会红：`decide` 说能指派、`project` 说没模板、router 说挖不出 Key 是三件互不知情的事。所以方案（§4.12）不是"再造一个统一格式"，而是**把语义 IR 坐在上游投影层之上**：`render` 交现成的 `*Projection` + 保序 patch 引擎（那句"解析不了就报错，绝不退回空文档"正是我们要的失败方向），`parse` 就是 §4.11 那个读取器（同一模块的两个方向，做两份必漂）。两个设计支点：**未建模的键走信封**（`provider_dialect.patch_json`，codex 那种"JSON 里塞 TOML 字符串"用 `live::patch::toml` 打补丁，不 `format!` 重排）；**codec 按字段声明 `Owns/Preserves/Loses`**，于是门禁从"整张模板没登记就拒"降成字段级（`FIELD_NOT_RENDERABLE`）——codex 今天就能安全指派，因为 `web_search` 那类是 `Preserves` 不是 `Loses`。验收要两条判据，第二条才是用户感知的：`render(parse(row))` 在我方键上逐字节相等、**非我方键一字节不变**。守卫 `codec.owns ⊆ 上游 floor` 用 import 谓词而不是复制清单（`router.rs` 那招），而漏掉的键的失败方向是安全的——floor 的注释原话："漏掉的键会被当作用户键原样保留"。

13. **"首次安装提取原版所有方言"里的"所有"，今天没有任何一份清单盘在一起过。** 要提的是四样：`providers` 全部 19 家的行（**必须先扣掉官方种子与订阅卡**——`providers_seed.rs` 那 3 个 id + `-official-acct-` 中缀，本机那 32 行里就混着它们，不扣的话首次迁移第一批就惹恼人）、`universal_providers` 那坨 JSON、`provider_endpoints` 的备用地址、以及**累加式 13 家 agent 文件里、库里根本没有的条目**（现成方向是上游的 `import_*_providers_from_live`）。家族判据也不用手抄：[`AppSpec.additive`](../src-tauri/src/app_config.rs#L358) 逐条读出来是 6 家 false / 13 家 true。**"去重并集"的真语义是逐字段合并 + 冲突显式**——claude 行贡献 headers、codex 行贡献 `reasoningEffort`、备用地址来自 `provider_endpoints`；同字段两个值就摆两个候选让人选，不 last-write-wins；而**这套数据里没有任何跨 agent 的厂商身份**（`PRESET_FAMILIES` 上游注释自陈"只是显示用的分组"且稀疏），所以"同一家"是推导出来的，只能保守 + 可确认 + 可撤销。**这轮最要紧的新发现是扇出报告画错了族**：[`sync_all_providers_to_live`](../src-tauri/src/services/provider/live.rs#L861) 对累加式 app 是**把每一行都写进那个文件**（只有 `meta.live_config_managed == false` 能豁免）——对这 13 家来说**行存在 = 已经在 agent 的文件里**，`◌ 切换时生效` 这一族根本不存在，而我们那串 `⌁◌⚠✗` 是照切换式画的（T-66 按 `additive` 分岔）。用户那句"最大限度匹配原版"我落成一条候选不变量 **I-10「与原版同形」**（D-7 请你点头）：投影行的方言形状、被改的键、所有权边界都要等于原版自己会写的东西——落地是"用上游自己的构造器造投影行"（`store_into_row` / `to_*_provider` / preset 模板）+ golden 逐字节钉住，**我们 `project.rs` 现在手抄的 `claude-sonnet-4-20250514` 那类默认值就是又一份会漂的副本**。代价写白：同形是双向的门，**原版也看得见我们**（那边改 = 漂移检测接，那边删 = 行不存在 → 第四态重写）；而 §13.17 那个整库镜像风险是同形**管不到**的。首次运行入口不碰启动路径：一条不受挡的只读计数 `pool_inventory`（无 Key 无 URL，不受挡的理由与 `pool_status` 同一条——开关要画得出来就得先有东西可问）+ 关闭态那块说明板当落地页 + `settings.downstream_onboarded_at` 当幂等标记。

4、5、8 都不是实现 bug，是**我先提交了、后来才跑全量**才看见的红——所以 §3 那张表现在才是完整的。8 的第四条还顶出了今晚唯一一次规约变更：NFR-1 的 ≤5 → ≤6（DEV-PLAN §4.1 第 7 条写了书面理由，也写了怎么否决它）。

## 6. 明确没做的（不是遗漏，是排期）

| 没做 | 为什么 |
| ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ~~五态截图~~（已还）                                                          | 五张都在 [`screenshots/`](screenshots/)，跑法与踩到的四个坑写在 [`tools/README.md`](tools/README.md)。跑出来不是白跑的：中文文案有个塌态缺陷（§5.9），jsdom 结构上看不见                                                                      |
| 指派三档里的另两档（拾取-点选 / 拖放）+ agent 弹层（T-32） | 今天只交了 `⊕/⊖` 固定动作槽这一档：它能纯键盘用、能显示理由码，就够把"指派"这件事接通。另两档是输入方式，不是新能力，且都落在自有文件里 |
| 扇出确认对话框（T-33）与扇出呈现（T-36：保存预览 / 逐 agent 结局 / 行内 `↻`） | 后端 `pool_update_entry` 已经回整份扇出报告，界面今天只用它认"有没有漂移"，没画 `⌁+◌+⚠+✗` 那一串——M3 出口还要求 `⌁+◌+⚠+✗` 之和 = 指派数，那条得连 T-36 一起做 |
| T-37：删除入口收归池 | 要动最后一格预留触点 `ProviderCardActions.tsx`；触点预算已满（§5.8），动它之前不需要再抬 NFR-1，但也**没有多余格子给 AppSpec 加位**了 |
| T-25b：把 agent **接到**本地路由 | 判定层已就位（`downstream/router.rs`）。接管要动的是设备本地模式状态、而且会换掉用户自己选的路由指针（那上面还挂着他自己的故障转移队列）——这一步得是用户点的一下，跟"中心列不许有删除标记"是同一条规矩。剩下三步的形状已经读到底，写在 §13.12 |
| `pool_retry_apply` / `pool_detect_duplicates` / `pool_consolidate` | 依赖前端与 T-25；单独一条命令挂上去也测不出真东西 |
| T-24b：删掉"当前项"时上游怎么收拾 live 文件 | 还没逐支读完 `delete_inner` 的分支；收回路径里那处留了 TODO 注释指向 T-24b |
| ~~workflow 真跑一次~~（已还） | 推送后真跑了一次（§13.16）：脚本本体绿，前端门禁在 Linux 绿；两处红里那个缺依赖的已修。Clippy 那条**还没归属**——本机 Windows 复现不出来，日志匿名取不到（403），需要你从 Actions 页面贴那几行 |
| 把 CI 那两个红按归属修掉 | 缺依赖那个改完待推；Clippy 那个在等日志：归属是上游 Linux-only 代码，就是我们不该碰上游文件（改 job 问的问题或同步上游），归属是我们自己，就直接修 |
| ~~把原版填的 provider 收进池~~（**已交**：T-44 前半 + T-45 + T-60 + T-61 + T-64） | 交的是 `providers` 表这一样、能读的三家（claude / codex / gemini，全走上游读法）、以及预览勾选那层壳。**留下的缺口**：`provider_endpoints` 的备用地址、`universal_providers` 那坨 JSON、累加式 13 家**只在 agent 自己文件里**的条目（§4.13-A 列了四样，今天一样半）；另外 T-47（外来库）仍受 D-5 门，没排 |
| 统一方言层 M5：IR + 每 agent 一个 codec（T-50..T-57） | 方案见 §4.12；`downstream/codec.rs` 是那层的**读方向第一块砖**（三家），`render` 方向今天仍走 `project.rs` 那条现成路。剩下的：它不着急动手有两个原因：一是 T-51 的 claude codec 就能把双判据与 `owns ⊆ floor` 守卫跑通，值得先只做那一家拿证据；二是"哪些字段真的进不了某一族方言"（`Loses` 清单）必须逐家拿真库核实，猜出来的 grade 比没有 grade 更危险 |
| 首次运行收拢迁移里**还没做的那半**（M5b：T-62 / T-63 / T-66 / T-67；T-60 / T-61 / T-64 已交，T-65 交了一半） | 今天的"并集"只到**行级**：同地址同协议成一组、Key 不一致就单选，**字段级合并（T-62/T-63）没做**——claude 行的 headers 与 codex 行的 `reasoningEffort` 合不成一条，因为那要先有 IR 与 `grade`。T-66（累加式家族不再报 `waitsUntilSwitch`）是今天这批**直接暴露**的错：收拢进来的累加式条目会被报成"切换时生效"，而那一家根本没有这一态。T-67（golden 逐字节钉住同形）与 T-65 是一对，只做一半等于没做 |
| 源行后来被改了，今天判不出来 | 入池的幂等靠 `provider_pool.source_key`（重复收拢只补差额），但 §4.11 原本压在 `rowHash` 上那件事——"收进来之后源行又被人改了"——**没做**：它要的是把 §4.3 那套指纹复用到入池侧，是独立一小块，别顺手糊在收拢里（DEV-PLAN §13.18 第 2 条） |
| 其余 16 个 agent 的登记 | 逐个核实写入语义才登记（DEV-PLAN §4.3 把这里列为最大风险点）。今天拒得多，但拒得有理由码 |

## 7. 你早上可能要做的七个决定

1. **CI 那两个红的归属**（推送之后第一次真跑出来的，逐条在 DEV-PLAN §13.16）：缺依赖那个我已经修好，**等你点头再推**；Clippy 那条本机复现不出来（Windows 上同一条命令 exit 0），日志匿名 403——要从 Actions 页面贴那几行才能定归属。全貌跑这条看（不写死条数，写完就过期）：

   ```bash
   git log --oneline origin/downstream..HEAD
   ```

   远端 `upstream` 的 push URL 仍是 `DISABLED-never-push-to-upstream`，只有 `origin`（你的 fork）能推。

2. **默认分支**：fork 的默认分支还是 `main`，README 横幅与界面稿在落地页仍看不见（详见 `d401b060b` 提交说明）。这一步只能在 web 上做。
3. **NFR-1 被我抬了一格（≤5 → ≤6）**：多出来的是 `tests/msw/handlers.ts` 与 `tests/config/localeParity.test.ts` 两个上游测试侧文件，运行时代码一行没多碰。书面理由在 DEV-PLAN §4.1 第 7 条，那里也写了怎么否决它：把 `scripts/downstream-guards.mjs` 的 `TOUCH_BUDGET` 改回 5，守卫立刻把这两处 diff 报成违规——那时该改的是实现（例如让右栏在关闭状态下干脆不问后端），不是那行注释。**这是今晚唯一一次改自家规约， 值得你一眼。**
4. **下一步方向**：你定的 ③ → ② → ① **三条都到了各自能到的地方**——③ 病因与解法（DEV-PLAN §13.11）；② 判定层补上了，多 agent 扇出还差"接管"那一半 T-25b，我没有替你按下那个权力（§13.12 末尾三条就是它的全部形状，谁接都够）；① 右栏已经在屏幕上（本节开头那几行）。现在最欠的三条，按"离能看见的距离"排：**a)** 五态截图已入 [`screenshots/`](screenshots/)——没退出你正在用的那个应用：改用 `--config` 塞一份只换 identifier 的 fragment 就有自己的实例锁（[`tools/README.md`](tools/README.md) 第 1 节）。**剩下的视觉活**是 T-36 扇出呈现那条 `⌁N ◌N ⚠N ✗N`，那才是右栏还没兑现的一半；**b)** T-36 扇出呈现——后端早就在回那份报告，界面只用了它的十分之一；**c)** T-25b 接管那一步，它需要你先同意"界面上出现一个会改用户路由指针的按钮"这件事本身。

5. **D-5：这个 fork 要不要一个自己的数据目录？**（你问"原版填的 provider 要能读出来"，答案的形状挂在它上面）今天 fork 与原版共用 `~/.cc-switch`，所以**"读得出来"已经成立，缺的只是"收进池"**（T-44..T-46，零受控触点，随时可做）。两条路各自的代价：
   - **维持共用**：什么都不用改，两个 app 看同一份凭据；代价是 §13.17 那条一直成立——**从原版做的镜像**（同步一次 / 导一份 SQL / 恢复一份原版的备份）会把我们那两张表连同开关键一起换掉，而且界面无声；反过来本 fork 自己做的镜像会把池带回来（搬测试机拷 `cc-switch.db` 就连池一起搬）。真正会痛的是两边混着用的人。零触点的治法是"警告 + 写前备份"，一格触点的治法是往上游 `SYNC_PRESERVE_TABLES` 加两行（只覆盖同步那一支）。
   - **换独立目录**（跟原版彻底分开装）：那"读原版"就变成首次运行的迁移向导（T-47，L，只读打开 + 版本门 + 列交集），而且要顺手回答"两份能不能同时开"（同一份 WAL 库、`busy_timeout = 5000`）与"跨设备同步时谁保护我们的两张表"——后者最省的做法是往上游 `SYNC_PRESERVE_TABLES` 里加两行，**那要花掉最后一格受控触点**（现在留给 T-37）。
   
   我没有替你选，也没先写代码：这一步选错，改的是安装形态而不是一个函数。完整表在 DEV-PLAN §11 D-5。另有一格小的（**D-6**）：§4.12 那套 IR + codec 要不要反向输出给上游（现假设否，只把形状写成"一家一文件 + 一张登记表"，将来提 PR 不必重写）——不急，但 M5 做完就该有人答一句。

6. **D-7：要不要把「与原版同形」登记成不变量 I-10**（§4.13-E）。它约束的是此后每一条投影：不许手抄默认值、不许自造文件写法、不许绕过 `sync_current_to_live`。**我建议接受**——"fork 能和原版共存"这件事的全部前提就是这一条；代价也要认：同形是双向的门，原版那边改我们的投影行是常态输入（漂移检测接得住），删掉它是行不存在（第四态重写）。它管不到的是 §13.17 那个整库镜像风险。新增不变量按 §10 要书面理由 + 冲突估算，那句我已经写进 D-7 那一格了。

7. **D-8（今晚新加的，因为今晚的代码让它从"边角"变成"会撞"）：fork 要不要跟原版共用同一个 bundle identifier 与 `ccswitch://` 协议？** `tauri.conf.json` 里写的还是上游的 `com.ccswitch.desktop` 与 scheme `ccswitch`，而 `tauri_plugin_single_instance` 的锁**就是按 identifier 建的**——同一台机器装两份时，点后启动的那一份会把深链接转交给**先启动的那一份**，用户点 fork 的链接弹出的是原版窗口；Windows 的协议注册表项也是后装者赢。今晚加的首次运行收拢让"两份都开着"变成常态。**我的建议：换 identifier 与 scheme，数据目录维持共用直到 D-5 有结论**（换 identifier 之后单实例锁、协议注册、安装元数据分家，但 `~/.cc-switch` 还是同一份——那正好把"两份同时写一份 WAL 库"这个问题摆到台面上，就是 §13.17 第 4 条）。代价与改法在 DEV-PLAN §11 D-8 那一格。

## 8. 环境记录

这台机器原本没有 Rust。已在用户目录装 rustup + rustc（`%USERPROFILE%\.cargo\bin`），用 `--no-modify-path` 装的，**PATH 未改**，所以跑测试要显式带路径：

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test --lib downstream::
```

VS 2022 Community 与 Windows SDK 本来就有，链接器不缺东西。要卸载：删用户目录下的 `.cargo` 与 `rustup` 两个文件夹即可，没有其他残留。

跑真应用（`pnpm dev` = `pnpm tauri dev`）在这台机器上**编得动、也起得来**：热缓存下 `cargo` 4m53s 编完，`target\debug\cc-switch.exe` 起来了，Vite 在 3000。但它**立刻退出、退出码 0**，临时目录里连 `.cc-switch/` 都没建——原因是上游无条件注册了 `tauri_plugin_single_instance`（[lib.rs:518](../src-tauri/src/lib.rs#L518)，Windows 那一支）：桌面上已经装着并在跑的 CC Switch 持着实例锁，第二个实例把参数递过去就自我退出。**副作用要说清**：递过去那一下会让正在运行的那个实例重建 / 前置它的主窗口（托盘可能自己弹出来一次）——那是上游 `handle_second_instance` 的行为，不是我们写的。**你的库仍然一个字节没动**：临时目录是空的，你真实库文件的修改时间也早于这次运行。

绕过去的办法不是退出你的应用，而是换一把锁：`pnpm tauri dev --config` 塞一份只写 `identifier` 的 fragment（锁名取自 bundle identifier）。这样两个实例互不相干，五态截图就是这么拍出来的，全程在 `CC_SWITCH_TEST_HOME` 的临时目录里。

```bash
PATH="$HOME/.cargo/bin:$PATH" CC_SWITCH_TEST_HOME="$TEMP/ccswitch-devhome" pnpm dev
```

完整跑法、四个坑（单实例锁 / DPI 截图 / TogglePattern / 控制台代码页把中文打成乱码）与 drift 那张图怎么造，都收在 [`downstream/tools/README.md`](tools/README.md)。

---

## English summary

The backend is implemented and green, off by default. **The rail is on screen now** (T-30 / T-31 / T-34 / T-35): five states, a fixed-position action slot that stays disabled until the real decision arrives, per-row reason copy, our own en/zh copy bundle, and a centre-column wrapper that inserts zero DOM while the switch is off. It sits on the data layer (`src/types/pool.ts`, `src/lib/api/pool.ts`, `src/lib/query/pool.ts`, 17 tests), which exists because the repo's own guard treats a registered command with no frontend call site as a defect. Nothing is enabled by default, and the real `~/.cc-switch/cc-switch.db` still sees zero pool writes (tables are created on the first real `pool_*` write, not at startup): while the switch is off the rail asks one read (`pool_status`) and draws an explanation card.

M0's guards landed as three additive files: `scripts/downstream-guards.mjs` (NFR-1 touch budget, I-4 both forms, I-5, I-6 own-code share, the §13.8 banner rule), `tests/config/downstreamGuards.test.ts` (29 tests feeding synthetic input into the same module CI executes), and `.github/workflows/downstream-guards.yml`. Measured today against `upstream/main`: 41 changed files = 36 ours + **5 of 6** controlled touches; 10039 added lines of our own versus 162 upstream → **98.4% own code**, against the ≥90% bar. The 1.2-point drop is two upstream *test* files (§13.13) — and it is also the one place where tonight's work raised one of our own invariants: NFR-1's ≤5 upstream files became ≤6 through the written process §4.1 defines (item 7 states the reason and how to veto it). Two honest limits: **the workflow has never executed** (nothing pushed, no `act` on this machine) — T-02's "edit a locale file and CI goes red" is proven locally by a test, not by a red Actions run; and the frontend suite's apparent flakiness (`IconPicker`, `integration/App`, `AppsPage.*`, `PiProviderForm.*`) turned out to be scheduling, not instability: those failures are `findBy*`'s 1-second budget expiring while 15 jsdom forks compete, and `pnpm test:unit --minWorkers=1 --maxWorkers=50%` runs all 5361 tests green in 194 s — measured twice, no slower than the default. Our job now passes those two flags (no `--retry`, no skipped tests, no snapshot edits), with a guard test watching that nobody removes them (§13.11).

T-25 turned out to be a read, not a write: `proxy_config` is not the routing table (routing lives in device-local `live-state.json`, and in route mode the *controller* — not `sync_current_to_live` — owns that agent's live file), and `route_mode == true` does not mean the router converts *this* pair: `GeminiAdapter` has no transformer at all, so the old decision table promised gemini users a router that will never arrive. `downstream/router.rs` is now the pair-level registry (claude can be served from openai_chat / openai_responses / gemini_native, codex from anthropic / openai_chat, gemini from nothing), checked against upstream's own predicate instead of mirrored, with a fifth reason code `ROUTER_CANNOT_CONVERT`. What it deliberately does **not** do is hand an agent to the router: `set_route` in direct mode only records a preference and touches no file, while `enter_with_route` would also replace a pointer that carries the user's own failover queue — that one needs a click, same principle as "no delete marker in the centre column". The remaining half (T-25b) is spelled out in §13.12.

Mounting the rail is the lesson worth reading twice (§13.13): our bundle module's `import i18n from "@/i18n"` dragged the *app's own* i18n boot — and its locale fetch — into `App.tsx`'s static import graph, which no upstream import touches, and 13 assertions in `tests/integration/App.test.tsx` that depend on that fetch not having resolved yet flipped from `nav.usage` to `Usage`. Taking the bare `i18next` singleton is the same object without editing the app's boot graph; a test now reads our source and forbids that import. The other three bills were registering only after `initialized`, giving the eleven `pool_*` commands inert answers in `tests/msw/handlers.ts` (upstream fails any test whose command has no handler), and teaching upstream's "every literal `t()` key must exist in en.json" check that we ship our own bundle. All four were invisible until a *full* run: our own 21 rail tests were green three times in a row.

We then ran the real app, and it paid for itself. `CC_SWITCH_TEST_HOME` pointed at a throwaway directory, and `--config` swapped the bundle identifier — upstream registers `tauri_plugin_single_instance` unconditionally, so while the installed app is running the dev build hands over its arguments and exits, **with code 0**, looking exactly like "it started and then quietly died". A different identifier is a different lock, so nobody had to close the app you were using. All five states were then captured in a real window ([`screenshots/`](screenshots/), reproducible via [`tools/`](tools/)), and three defects showed up that the test suite structurally cannot see: in Chinese, `pool.state.allAssigned_other` and `partial_other` were literally the same sentence, so two of five states looked identical to a Chinese user while all 21 component tests stayed green — they render **English**, where those two strings do differ (a guard now asserts per language that the five state sentences are pairwise distinct, and it was shown going red on the old copy); the switch's accessible name was asymmetric (`启用 Provider 池` / `关闭`), colliding with a dialog's own close button; and the add button rendered its plus sign twice. The drift shot demonstrated the guard rather than asserting it: after hand-editing the projected row, de-assigning and re-assigning from the UI, the rail reported the drift **and the hand-edited string was still byte-for-byte in the database**.

The rail then moved, and the add button got swapped (both from looking at the real window, §13.15): mounting it level with `<main>` made it cover the page header row, so it now sits beside the body, under the header, and the toolbar spans the full width again. And "just use the original yellow Add Provider button" — including what it opens: the pool head reuses upstream's `variant`, upstream's `provider.addProvider` key and the same `AddProviderDialog` (the dialog stays in `App`; the rail takes one callback), while our three-field mini-form is demoted to a secondary link, because it is the only UI call site for `pool_create_entry` and the repo's guard treats a registered command with no call site as a defect. The stated cost: while the pool is on, that primary button adds a provider for the current agent, not an entry to the pool — having upstream's form emit pool entries is T-32's job. Renaming our button to "Add to pool" then collided with the form's submit label in English only (Chinese said 加入池), the mirror image of the one-language collapse above; the per-language guard now covers same-screen labels and was shown red on the old value.

Findings written back into the spec: six outcome states, not four (§13.1); at most one agent can hold an entry directly under today's registry, so AC-11.1's multi-agent case is gated on T-25 (§13.3); `get_current_provider()` is a cache (§13.4); both upstream call-site guards went red on our own commits and only a _full_ test run shows them (§13.8); and DEV-PLAN §12's own I-4 guard pointed at a file that does not exist, so it had been green forever (§13.9). Not done by choice: T-25b (handing an agent to the local router — it would replace a pointer the user chose), the other two assignment tiers, the fan-out presentation (T-36), the delete consolidation (T-37), three deferred commands, T-24b's read of upstream's delete path. The last outstanding M3 exit item — "the five states have never been seen in a real window" — is now closed: they have, and the run found a copy defect jsdom could not (§13.14). On pushing: that sentence used to read "nothing was pushed" — the 16-commit batch is now on the fork (`32b8f09ec..a0213b09e`) after an explicit yes, which is also the first real execution of our own workflow (§13.16); anything after that still waits for its own yes.

The question "the fork must be able to read the providers the original CC Switch already filled in" turned out to be three questions, and the answer to the first is that it already does: the database path is `get_app_config_dir()/cc-switch.db`, which is *not* derived from the bundle identifier, so both apps read one file — what looks like a failure to read is a dev run under `CC_SWITCH_TEST_HOME` (an empty throwaway home); §tools/README has the recipe that feeds dev a **copy** of the real database. Measuring that database read-only (counts and column names only, per A-5) produced four constraints you cannot get from the code, plus one hazard: `providers` has four columns the create-table DDL never mentions, candidate URLs live in a separate `provider_endpoints` table, `universal_providers` is a JSON blob inside `settings` rather than a table (those cards are *lossless* to pool), `providers.id` carries three namespaces so provenance is readable from the prefix, and the three whole-database image paths decide the pool's fate by whoever made the image — an image from the original app takes our two tables and our kill-switch key with it, silently, while an image made by this fork carries the pool along (which is also why copying `cc-switch.db` to a test machine moves the pool too). The design write-up is DEV-PLAN §4.11 (three agent shape signatures that *import* upstream's `extract_*` helpers instead of mirroring them, copy-never-delete because extraction is lossy, the loss list shown before anything is written, provenance in our own `provider_pool.meta`, `READ_UNSUPPORTED` reason codes for the six agents we have not verified, zero controlled touches because the entry point is a secondary link in the pool head), the measurements are §13.17, and whether cross-install import is even needed hangs on a new gate, **D-5: does this fork want its own data directory** — which is a separate question from the bundle identifier, and I did not pre-answer it in code.

Then the same question asked one level down — "extract every dialect into one canonical language and translate back on assignment" — turned into an inventory before a design (§4.12). Dialect *data* lives in three layers (the free-form `settings_config` per `(id, app_type)`, the agent's own config file, plus `meta` / `provider_endpoints` / `provider_health` / the `universal_providers` blob), but dialect *knowledge* is copied six times: upstream's floor list of key fields, its five `*Projection` modules (which already implement read, write-file and write-row), the per-agent `*_editor.rs`, the `{agent}_direct.rs` + `proxy/providers/*` pair that digs the upstream URL and key out for the local router, ~15 frontend form sets, and **two of our own** (`native_wires()` and `project.rs`'s `match`). Copies that disagree do not fail — `decide` can say "assignable", `project` can say "no template" and the router can say "no key" without any of them knowing. So the design does not invent a third format; it puts the semantic IR **above** upstream's projection layer: `render` hands values to the existing `*Projection` + order-preserving patch engine (whose contract — "error rather than start from an empty document" — is exactly the failure direction we want), and `parse` *is* §4.11's reader, one module per agent rather than two implementations guaranteed to drift. Two load-bearing moves: unmodelled native keys go into an **envelope** that gets laid back down before the IR is stamped on top (codex's TOML-in-a-string is patched with `live::patch::toml`, never re-emitted with `format!`), and each codec grades every IR field `Owns / Preserves / Loses`, which turns the blanket "no template → refuse" into a field-level gate — codex becomes assignable today because `web_search` and `model_context_window` are `Preserves`, not `Loses`. Acceptance is two bars, and the second is the one users feel: `parse(render(ir)) == ir`, and `render(parse(row))` byte-identical on owned keys with **every foreign key untouched**. The guard imports upstream's own predicates (`owns ⊆ floor`) instead of mirroring its list, and missing a key fails the safe way — in upstream's own words, a key we don't claim is treated as a user key and preserved. Zero controlled touches, eight tasks (T-50..T-57), and no code yet on purpose: the `Loses` lists have to be verified against a real database per agent, and a guessed grade is worse than no grade.

A third ask closed the loop: the first install has to extract **all** of the original's dialects and merge them into a deduplicated union, and assigning an entry must write the agent's own dialect into the original's own files. "All" turned out to be a list nobody had written down — 19 agents' `providers` rows (minus the seeded official/subscription cards, which the 32 rows on this machine do include), the `universal_providers` blob, `provider_endpoints`, and for the additive agents the entries that exist **only in the agent's file** — while the family split is already a registry bit (`AppSpec.additive`: 6 false / 13 true, read spec by spec) rather than something to hand-copy. "Deduplicated union" means field-level merge with explicit conflicts (a claude row contributes headers, a codex row contributes `reasoningEffort`; two values for one field become two candidates for a human to choose between), because **there is no cross-agent vendor identity in the data model at all** and sameness therefore has to be derived, conservatively and reversibly. The most useful thing this pass found is a mistake in our own UI: `sync_all_providers_to_live` writes **every** row of an additive app into that file, so for those 13 agents a row existing already means it is live, the "waits until you switch" state does not exist for them, and our `deployed / pending / stale / failed` set was drawn from the switch-style family alone (T-66 forks it on `additive`). The user's phrase "match the original as closely as possible" became a proposed invariant rather than a vibe: **I-10, projections must be byte-shaped like what upstream itself would write**, enforced by building projected rows with upstream's own constructors and pinning them with byte-exact goldens (the model defaults `project.rs` currently hand-copies are just another copy that will drift), with the cost named out loud — being byte-shaped means the original sees us too, so edits and deletes made there are ordinary input rather than an anomaly, and it does not cover §13.17's whole-image-import hazard. It is registered as decision **D-7** (my recommendation: accept) instead of being quietly added to the invariant table, and it lands as `M5b` (T-60..T-67) after `M5`, deliberately: merging by field presupposes the IR and its grades, otherwise "merge" degrades back into "pick a representative row". Still no code for `M5`/`M5b` — the first-run entry point needs a `Loses`-backed preview to show anything honest, and until then the honest UI is the explanation card.


The fourth batch is code, and it is the smallest of the three plans: **read them, then adopt them**. `downstream/codec.rs` turns a row the original wrote into a semantic Draft — address, key, wire, model — plus the list of keys that cannot cross over, and `downstream/inventory.rs` does the three steps around it: an ungated read-only count (`pool_inventory`), a candidate scan (`pool_scan_providers`), and an adopt (`pool_adopt_providers`, gated, with a whole-database backup taken first). The design rule that shaped all of it is **do not write a seventh copy of dialect knowledge**: the three agents we can read are read through upstream's own accessors — `ClaudeProjection::of`, `GeminiProjection::of`, `extract_codex_api_key` + `active_provider_str` — and the other sixteen get a refusal code (`NO_READER`) instead of a guess, which is a sentence the UI says out loud rather than a panic. No plaintext credential crosses the IPC boundary anywhere: the preview carries a tail-four mask and a salted digest (salt = a one-time UUID in `settings.pool.key_salt`), and the adopt call carries only `sourceKeys`, with Rust re-reading the credential from the row — so A-5 is structural here, not a promise. Adoption copies into our own `provider_pool` (with a new `source_key` column and a unique index built *after* the backfill) and **never touches a `providers` row**, and the first-run entry point sits on that one ungated read: the pool-off explanation card can say "N providers found" while the feature is still switched off, and one click means enable + preview. Nothing runs on startup. The UI keeps two disciplines the tests are the real reason for: **nothing is ticked by default**, and a same-address / different-key group cannot be submitted until the human picks exactly one of it — last-write-wins would quietly swap one vendor's key for another's and nobody would know which. Verification: 118 `downstream::` tests green; the full Rust suite is 5709 passed / 2 failed on this machine across four consecutive runs, those two being upstream's symlink tests that need a privilege this box does not have (`os error 1314`, no Developer Mode); the frontend is 5406 / 5407 with the one failure an `IconPicker` timeout under full load that passes standalone and next to the heaviest suites. One silent failure is worth everyone's time: **i18next picks plural forms from a variable literally named `count`** — pass `{groups: n}` and it silently falls back to the inline default text, which put Chinese copy on the English screen with nothing going red anywhere. What landed is committed locally (`6597513c9` plus this docs commit) and **not pushed**: one approval covers one push (A-10). What this batch exposed is now a task, not a surprise: T-66 — the 13 additive agents must stop being reported as `waitsUntilSwitch`, because for them a row existing already means it is in the agent's file (§4.13-D).
