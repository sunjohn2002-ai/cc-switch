# CC Switch 下游 · 开发方案与实施计划 / Development Approach & Implementation Plan

> **文档定位 / Positioning**
> 本文是**执行层**文档：把 [PLAN.md](./PLAN.md) 已确立的决策与方案，拆成可分派、可验收、可追溯的工作。
> 决策与理由（**为什么**这样做）见 PLAN.md；本文只讲**做什么、按什么顺序、做到什么程度算完**。
> 冲突时以 PLAN.md 的不变量为准，本文不得静默推翻它。
>
> **状态 / Status**：草案 v0.1。依赖 4 个未决决策（[§11](#11-决策门与假设--decision-gates--assumptions)），其中 D-1 未定则 M3 不可启动。
> **约定 / Convention**：散文中英各一段；表格、DDL、伪码、命令面只写一次（内容基本语言中立）。引用他人/文件行号处均已 grep 核实，规范见 [§8 A-8](#8-ai-协作开发规范--ai-assisted-development-norms)。

---

## 目录

1. [范围与非目标](#1-范围与非目标--scope--non-goals)
2. [需求与追溯](#2-需求与追溯--requirements--traceability)
3. [不变量](#3-不变量--invariants)
4. [开发方案](#4-开发方案--development-approach)
5. [工作分解 WBS](#5-工作分解-wbs--work-breakdown)
6. [里程碑与退出判据](#6-里程碑与退出判据--milestones--exit-criteria)
7. [工程规范](#7-工程规范--engineering-conventions)
8. [AI 协作开发规范](#8-ai-协作开发规范--ai-assisted-development-norms)
9. [风险登记册](#9-风险登记册--risk-register)
10. [变更控制](#10-变更控制--change-control)
11. [决策门与假设](#11-决策门与假设--decision-gates--assumptions)
12. [附录：验证命令与术语](#12-附录verification-命令与术语--appendix-commands--glossary)
13. [实现回写](#13-实现回写m1m2-后端落地后--implementation-write-back)

---

## 1. 范围与非目标 / Scope & non-goals

**中文**

**范围内**：PLAN.md [§7](./PLAN.md) 的 P0–P3 —— Provider Pool 数据层、指派服务层、右侧栏 UI、存量收拢与凭据安全。

**非目标（明确不做，违反者视为缺陷）**

| # | 非目标 | 理由 |
| --- | --------------------------------------------------------- | ----------------------------------------------------- |
| N-1 | 不修改 `services/provider/` 下 19 个 editor / direct 模块 | 改动面 = fork 的合并地狱（PLAN §6） |
| N-2 | 不修改 `providers` / `provider_endpoints` 表结构 | 投影层的前提 |
| N-3 | 不进入 `SCHEMA_VERSION` 编号梯（当前 31） | 上游把版本号视为维护者专属（PLAN §10） |
| N-4 | 不修改 `src/i18n/locales/*.json` 八份文件 | 18.8% 命中率，最贵热区（PLAN §5） |
| N-5 | 不实现协议转换 | 上游本地路由已实现四向转换，重复实现即双倍维护 |
| N-6 | 不实现系统 keyring 集成 | 推迟到 Pool 稳定后；v1 沿用现状（明文 SQLite） |
| N-7 | 不实现多用户 / 并发写 / 远程协作 | 桌面单用户应用 |
| N-8 | 不修改上游 `UniversalProvider` 结构体 | 只退役其 UI 入口，结构体留待上游自行处理（线 A 素材） |
| N-9 | 不把 Pool 作为整体 PR 提交上游 | PLAN §10 |

**English**

**In scope**: P0–P3 of PLAN §7 — Provider Pool data layer, assignment service, right-rail UI, consolidation and credential safety.

**Non-goals (explicitly not doing; doing them is a defect)**: N-1 do not touch the 19 editor/direct modules under `services/provider/` (that diff *is* the merge hell); N-2 do not change `providers` / `provider_endpoints` schema (the projection premise); N-3 stay out of the `SCHEMA_VERSION` ladder (currently 31 — a maintainer-only resource); N-4 do not touch the 9 locale files (18.8% hit rate, the costliest hot zone); N-5 do not implement protocol translation (upstream's router already does four-way); N-6 no OS keyring in v1, keep today's plaintext SQLite; N-7 no multi-user/concurrency/remote collaboration (single-user desktop app); N-8 do not modify upstream's `UniversalProvider` struct (retire only its UI entry; the struct is Line-A upstream material); N-9 never submit the Pool as a single upstream PR.

---

## 2. 需求与追溯 / Requirements & traceability

**中文**

每条需求有 ID、来源、验收判据。代码 / PR 描述必须引用 FR/NFR ID，无 ID 不写代码（[§8 A-1](#8-ai-协作开发规范--ai-assisted-development-norms)）。

### 功能需求

| ID | 需求 | 来源 | 验收判据（摘要） |
| ----- | ------------------------------------------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| FR-1 | 池条目 CRUD（与 agent 无关的一份凭据） | PLAN §6 | 创建/编辑/删除后 `provider_pool` 与 UI 一致；删除不级联（FR-6） |
| FR-2 | 把池条目指派给任意 agent | PLAN §6 | 同一池条目同时生效于 ≥3 个 agent，Key 只存一份（FR-10） |
| FR-3 | 协议不匹配时自动经该 agent 的本地路由 | PLAN §6 | 判定表全覆盖，见 §4.4；有表驱动单测 |
| FR-4 | 不可指派时置灰并说明原因 | PLAN §6 | 理由码枚举齐备，每种有 i18n key 与测试 |
| FR-5 | 扇出可见 + 修改 Key/URL 前显示受影响 agent 清单 | PLAN §6 安全语义 2 | 改动前必须出现"正被 N 个 agent 使用"确认，可取消 |
| FR-6 | 撤销指派不删凭据 | PLAN §6 安全语义 1 | 撤销后 `provider_pool` 行仍在，重新指派即恢复 |
| FR-7 | 右栏=池、中栏=池的子集视图；指派三档（图标点击 / 拾取-点选 / 拖放）与收回 | PLAN §6 · mockup v0.2 | 三档均可纯键盘完成；收回不删凭据；`＋ Add` 只存在于池头 |
| FR-8 | 存量重复配置收拢向导（不自动） | PLAN §6 | 默认不勾选；逐组确认；收拢前自动 `create_db_backup` |
| FR-9 | 导出脱敏 | PLAN §6 凭据集中 | 导出文件默认不含 pool key，需显式勾选 |
| FR-10 | 单一事实源 | 用户原始需求 | 同一供应商跨 agent 的 key/URL 在库中只有一份权威值 |
| FR-11 | 编辑池条目后，**已指派的 agent 实时获得更新** | 用户追加需求 · mockup v0.3 | 保存即一次原子操作：全部指派行同事务更新（L1）；该条目为其当前项的 agent 同次写入 live 文件（L2）；逐 agent 给出 `⌁/◌/⚠/✗` 结局，失败可逐项 `↻` |
| FR-12 | 指派与收回是**固定槽位的符号动作**，不依赖 hover 发现 | mockup v0.3 | 每个池行右端恒有一枚动作槽：未指派显示 `⊕`、已指派显示 `⊖`；纯键盘可达且有 `aria-label`；符号集合 ≤12 枚受变更控制 |
| FR-13 | **删除动词只属于池**：中栏对池条目不提供删除，只提供 `⊖ unassign` | 用户追加需求 · mockup v0.4 | 中栏池行的 `⋯` 菜单里没有 Delete 项；删除只在池行的 `⋯` 里，且以文字 `Delete from pool` 出现（不进符号集合）并带指派名单；非池条目保留上游自己的 Delete |
| FR-14 | **存量供应商读得出、进得了池**：原版（或本机既有）`providers` 行可被读出、预览、按行勾选入池 | 用户追加需求 · [§4.11](#411-读取存量供应商原版填过的-provider-要能读出来--reading-the-providers-the-original-cc-switch-already-created) | 默认全不勾；逐行显示"进不了池的字段名"；Key 只回掩码；入池不删源行；来源写自有 `meta` |
| FR-15 | **跨安装读取**（外来 `cc-switch.db`）：只读、版本门、列交集 | 同上 · 受 D-5 门 | 只读 flag + 先拷副本；`user_version` 更高就拒绝；外来 `settings` 里的路径类键一律不采用 |
| FR-16 | **各方言抽成一份统一语言（IR），指派时自动翻回该 agent 的方言** | 用户追加需求 · [§4.12](#412-provider-方言的统一表示与双向翻译ir--codec--a-canonical-form-for-provider-dialects-and-translating-both-ways) | 每 agent 一个 codec（`parse` / `render` / `grade`）；`parse(render(ir)) == ir`；render 交上游 `*Projection` + patch 引擎，不渲染整文件；`owns ⊆ 上游 floor` 守卫绿 |
| FR-17 | **方言无损**：IR 不建模的键原样保留；损失按字段声明、可计算 | 同上 | `render(parse(row))` 在我方键上逐字节相等、非我方键一字节不变；门禁是字段级（`FIELD_NOT_RENDERABLE`）而非整模板；"会丢什么"由 grade 生成 |
| FR-18 | **首次运行把原版所有方言收拢成去重并集**（逐字段合并、冲突显式、要人点） | 用户追加需求 · [§4.13](#413-首次运行的收拢迁移与和原版同形这条兼容不变量--first-run-consolidation-and-the-byte-shaped-like-upstream-invariant) | 关闭态就能看见计数（无凭据）；官方种子/订阅卡被扣掉；默认全不勾；有未决冲突的组不给提交；只建池行，不动 `providers` |
| FR-19 | **与原版同形**：投影行与生效文件的字节形态 = 原版自己写出来的形态；两族语义分别呈现 | 同上 | 同一 IR 经我们 vs 经上游构造器逐字节相等（golden）；投影行只经 `sync_current_to_live` 落盘；累加式永不报 `◌` |

### 关键验收场景（Given / When / Then）

```
AC-2.1  Given 池条目 P(wire=openai_chat, key=K) 已指派给 Claude Code 与 Codex
        When   在 Codex 页面编辑 P 的 apiKey 为 K'
        Then   弹出扇出确认（列出 Claude Code、Codex）
        And    确认后两个 agent 的后续请求都用 K'，provider_pool 仍只有 1 行

AC-4.1  Given agent X 的 AppSpec.route_mode=false 且 P.wire=X 不原生支持的格式
        When   尝试把 P 指派给 X
        Then   该 agent 图标置灰，理由码 PROTOCOL_UNSUPPORTED_NO_ROUTER

AC-6.1  Given P 已指派给 Claude Code
        When   撤销指派
        Then   assignment 行消失，provider_pool 行保留，Claude Code 的配置回到撤销前状态
        And    重新指派后无需重填 Key

AC-8.1  Given 库中存在同一 URL+Key 在 3 个 agent 下的 3 行 providers
        When   运行收拢向导
        Then   默认全不勾选；用户只勾其中 2 行 → 生成 1 池条目 + 2 指派，未勾选行原样保留

AC-10.1 【2026-12-16 作废 · 见 §11 D-9】这条的前提是"池可以被关掉"。人定了池常驻，
        开关与它背后的两条命令（`pool_status` / `pool_set_enabled`）已整块删除。
        取代它的三条判据，条条可测：① 没被点的动作不写——启动路径零自动行为（§13.5）；
        ② 只写我们自己的两张表与三个带命名空间的 settings 键，`providers` 行永不被我们
        直接改（收拢是拷贝，§4.11 规矩 1）；③ 生效文件永远走 I-3 那一个出口。
        "19 个 editor 与切换行为不变"仍然要成立，但证明它的是上游自己的测试套件与
        AC-19.1 / AC-19.2 的同形断言，不再是一颗开关。

AC-11.1 Given P 已指派给 A（P 是 A 的当前项）、B（P 不是 B 的当前项）、C（C 的投影行已漂移）
        When   在池中把 P.apiKey 由 K 改为 K' 并保存（一次 Save）
        Then   A/B/C 三行 providers 在同一事务内都是 K'（L1）
        And    仅 A 的 live 配置文件被写入 K'，返回 ⌁（L2）；B 返回 ◌"切换时生效"，文件未被写
        And    C 返回 ⚠ 且其手改内容字节不变（未被覆盖）
        And    UI 逐 agent 显示上述三种结局，不把结果折叠成一句"已保存"

AC-11.2 Given 扇出中 B 的 live 写入失败（文件被占用）
        When   保存返回
        Then   已成功的 A 不回滚；B 标 ✗ 并给出错误原因，提供仅针对 B 的 ↻ 重试
        And    重试成功后 B 转 ⌁/◌，其余 agent 不被再次写入（幂等，NFR-3）

AC-13.1 Given 池条目 P 已指派给 A（A 的中栏显示 P 的投影行）
        When   打开该行的 ⋯ 菜单
        Then   菜单内没有 Delete 项（Duplicate / Connectivity check / Configure usage 照旧在）
        And    行上的 ◈ pool · N agents 徽章把"编辑与删除"指回 Provider Pool
        And    中栏不存在任何可删除池条目的路径：拖拽、⊖、键盘与右键菜单都不能
        And    非池条目（agent-local、库里读不出来的行）仍保留上游自己的 Delete

AC-13.2 Given P 仍被 2 个 agent 指派
        When   在池中点 Delete from pool
        Then   确认框逐名列出这 2 个 agent，并说明这一个是"先解除这 2 个指派、再删条目"的两步合一
        And    确认之前不写任何东西；取消之后数据库字节不变
        And    确认后返回 FanoutReport，逐 agent 报告它已失去该条目（不返回 bool）
        And    未指派任何 agent 的条目直接删除，不弹确认

AC-14.1 Given 库里有 4 行 providers（claude 2 / codex 1 / grokbuild 1，最后一行的形状签名认不出来）
        When   打开「把已有供应商收进池」预览
        Then   三行可勾、一行标 READ_UNSUPPORTED 并给出理由，不静默消失
        And    每行显示的 Key 是掩码（sk-****＋末 4 位），响应体里也没有明文 Key
        And    可勾行若含进不了池的字段（自定义 header / 模型档位 / meta 开关），逐行列出字段名与条数

AC-14.2 Given 预览里勾了 2 行、其中 1 行与池里已有条目同 URL+协议
        When   确认入池
        Then   写之前先 create_db_backup（FR-8）；同 URL 那行默认不勾，勾了才建第二个条目
        And    两条 provider_pool 行的 meta.source 记下来源 appType / providerId / rowHash
        And    源 providers 行字节不变（本 AC 用哈希前后比对证明）
        And    同一批再确认一次不产生第二批条目（NFR-3 幂等）

AC-15.1 Given 外来 cc-switch.db 的 user_version 高于本程序的 SCHEMA_VERSION
        When   读它
        Then   拒绝并说明版本差，不猜形状；文件本身一个字节未写（打开前先拷副本）

AC-18.1 Given 一台装着原版的机器：claude 2 行 + codex 1 行 + gemini 1 行同 URL 同 Key，
        │     另有 1 行同域不同协议，另有 3 张官方种子/订阅卡
        When   首次启动 fork（池常驻，我们的表还不存在）
        Then   右栏空态就说得出"4 家供应商 · 1 组疑似重复"，官方那 3 张被扣掉且不计数
        And    这一次读取不写任何字节（`pool_inventory` 不建表、不写 settings、不备份）
        When   用户点［收拢…］（D-9 之后没有"启用"那一步可点）
        Then   先 create_db_backup，再进预览；确认后才建 provider_pool 行
        And    那 3 行合并成 1 条池条目（headers 来自 claude 行、reasoningEffort 来自 codex 行、备用地址来自 provider_endpoints）
        And    providers 全部行前后逐字节不变；再点一次"重新扫描"不产生第二批（幂等）

AC-18.2 Given 同一组里有两行 Key 不同（同 URL、不同 Key）
        When   打开预览
        Then   该字段列为冲突并给出两个候选与各自来源（"来自 claude 的 X 行 / 来自 codex 的 Y 行"），Key 只显示掩码
        And    未做选择的冲突组其复选框禁用——不存在"我们替你选了一个"

AC-19.1 Given 同一条 IR 条目
        When   分别经我们的 render 与经上游构造器（ClaudeProjection + store_into_row / to_codex_provider）产出方言行
        Then   两份 JSON 逐字节相等（golden 夹具，三家各一条）
        And    project.rs 里搜不到任何字面模型默认值（守卫测试）

AC-19.2 Given 一个累加式 agent（AppSpec.additive = true）
        When   把一条池条目指派给它
        Then   该 agent 的文件里立刻出现这一条，扇出报告不出现 ◌"切换时生效"（这一族没有这个态）
        When   收回
        Then   走该家自己的 remove_*_provider_from_live，文件里那一根被拔掉，池条目保留（FR-6）
```

**AC-13.2 的一个待核实项（登记为 T-24b）**：删掉的若是某 agent 的**当前项**，上游今天对它的 live 配置文件做什么？上游 `delete_provider` → `ProviderService::delete`（[provider.rs:181](../src-tauri/src/commands/provider.rs#L181) → [mod.rs:7478](../src-tauri/src/services/provider/mod.rs#L7478)）先取 `lock_native_provider_operations` 再走 `delete_inner`，其分支按 agent 分叉（Pi / Dsh / Copilot…），我没有逐支读完。确认删除的既有级联形态是 `delete_universal`（[mod.rs:9393-9405](../src-tauri/src/services/provider/mod.rs#L9393-L9405)）：删统一供应商时顺带删掉为各 agent 生成的子供应商行，但**错误被 `let _ =` 吞掉**——那是级联的形态参考，不是可照抄的实现（我们的扇出失败必须可见，NFR-3）。确认文案的具体措辞等 T-24b 的结论再定稿。

### 非功能需求

| ID | 要求 | 判据 |
| ----- | ------------ | ------------------------------------------------------------------------------------------------------------------------ |
| NFR-1 | 上游可合并性 | 自有代码 ≥90% 落在新增文件；触碰上游文件 ≤8 个且均为加性（M1 出口核算；原 ≤5 → 挂右栏那天 ≤6 → 2026-12-16 两次书面提额："添加供应商"从页头搬进池头要改一条上游集成测试的点击坐标（第 8 条）提到 ≤7；同日 D-10 要让中栏那张投影卡说池的语言、菜单项标题得先把 id 从卡片传一格进来（第 9 条）提到 ≤8） |
| NFR-2 | 崩溃安全 | 指派/撤销必须复用既有 live 写锁与写前意图日志，不自造写路径 |
| NFR-3 | 投影幂等 | `project()` 同一输入重复执行产生字节级相同的 `providers` 集合（属性测试） |
| NFR-4 | 可回滚 | 【2026-12-16 由 D-9 改写】不再有"关掉等于没部署"。回滚 = 换回上游版本：我们的两张表与三个带命名空间的 settings 键都是加性的，删掉应用不在用户配置里留半成品。写侧那半条判据不变——**没被点就不写**、**只写自己的表**，加上 NFR-6 的字节级备份 |
| NFR-5 | 交互时延 | 指派/撤销为纯本地操作（不含网络），目标 P95 < 300 ms；超出即视为缺陷 |
| NFR-6 | 零数据丢失 | 升级后既有配置可逐字节回退（既有 `create_db_backup`） |
| NFR-7 | 测试可隔离 | 全部集成测试在临时 HOME 下运行，不读写 `~/.cc-switch/` |

**English**

Every requirement has an ID, a source and acceptance criteria; commits and PRs must cite an FR/NFR ID — no ID, no code ([§8 A-1](#8-ai-协作开发规范--ai-assisted-development-norms)).

FR-1 pool CRUD (agent-agnostic credential) · FR-2 assign a pool entry to any agent (one key, ≥3 agents live) · FR-3 auto-route on protocol mismatch, full decision table with table-driven tests · FR-4 grey out impossible assignments with an enumerated reason code + i18n key + test · FR-5 blast radius visible and confirmed before changing key/URL · FR-6 unassigning never deletes the credential · FR-7 the right rail is the pool and the centre column is a subset view of it, with assignment offered at three tiers — chip toggle, pick-and-click, drag — all keyboard-equivalent, revoke never deleting the credential, and `＋ Add` living only in the pool header · FR-8 duplicate-consolidation wizard, off by default, per-group confirm, `create_db_backup` first · FR-9 exports redact pool keys unless explicitly opted in · FR-10 single source of truth: one authoritative key/URL per vendor across agents · **FR-11 editing a pooled entry propagates to every agent that already holds it**: one Save is one atomic operation, all assigned rows update in the same transaction (L1), agents for which the entry is their current provider get their live config rewritten in the same save (L2), and each agent reports back `⌁ applied live / ◌ waits until you switch / ⚠ skipped by drift / ✗ failed` with a per-agent retry · **FR-12 assign and revoke are symbol actions in a fixed slot**, never discovered by hovering: every pool row carries one action glyph at its right edge (`⊕` when not assigned to the current agent, `⊖` when assigned), keyboard-reachable with an `aria-label`, and the glyph set is capped at twelve and held under change control · **FR-13 the delete verb belongs to the pool alone**: the centre column offers no way to delete a pooled entry — only `⊖ unassign` — because the centre cannot see the assignment count and so is not allowed to ask "who loses this"; the pool row's `⋯` menu carries `Delete from pool` **as words, never as a glyph**, listing the affected agents by name, while non-pooled rows keep upstream's own Delete.

The five Given/When/Then scenarios above plus **AC-11.1, AC-11.2 and AC-13.1** are the M1–M3 exit gate.

NFR-1 upstream-mergeability: ≥90% of our code in new files, ≤8 upstream files touched and all additively (counted at M1 exit; raised in writing from ≤5 — +1 mounting the rail, +1 our own i18n bundle, +1 our own MSW defaults, +1 an upstream test's click coordinates, +1 a one-line id hand-off so the projected card can speak pool language; §4.1 items 2/6/7/8/9). NFR-2 crash safety: assignment must reuse the existing live write lock and pre-write intent log — no bespoke write path. NFR-3 projection is idempotent (property test, byte-identical on re-run). NFR-4 kill switch restores pre-feature behavior exactly (AC-10.1). NFR-5 assign/unassign are local-only, target P95 < 300 ms, overruns are defects. NFR-6 byte-level rollback available via existing `create_db_backup`. NFR-7 all integration tests run under a temporary HOME, never touching `~/.cc-switch/`.

The five Given/When/Then scenarios above (AC-2.1, AC-4.1, AC-6.1, AC-8.1, AC-10.1) are the M1–M3 exit gate.

---

## 3. 不变量 / Invariants

**中文**

不变量是硬约束，评审时优先级高于任何进度压力。破坏任一不变量的 PR 一律不合。

| ID | 不变量 | 由谁保证 |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| I-1 | Pool 只写 `providers` 表的**行**，永不改其结构 | 代码评审 + 不出现 `ALTER TABLE providers` |
| I-2 | `project(pool, assignments)` 对同一输入产生同一结果（幂等、无隐藏状态） | 属性测试 |
| I-3 | Pool **永不直接写客户端配置文件**；生效必须经既有 `sync_current_to_live(state)`（[live.rs:1049](../src-tauri/src/services/provider/live.rs)） | 单测断言：指派后走该函数才产生 live 变更 |
| I-4 | 自有表不进 `SCHEMA_VERSION` 梯 | `scripts/downstream-guards.mjs`：①`database/mod.rs` 整份不许出现在 diff 里；②上游侧任何增删行出现 `SCHEMA_VERSION` / `user_version` 即红 |
| I-5 | `src/i18n/locales/*.json` 八份文件 diff 恒为空 | 同一脚本：改动清单里出现 `src/i18n/locales/` 即红 |
| I-6 | 自有代码 ≥90% 落在新增文件 | M1 出口按 LOC 核算 |
| I-7 | 删除池条目不得级联影响任何 agent 的既有 live 配置 | 集成测试：删池后客户端文件字节不变 |
| I-8 | 前端 `APP_SPECS` 与后端 `AppType::spec()` 一致性测试必须为绿 | 复用上游既有 `frontend_parity_tests.rs` + `tests/config/appSpecs.json` |
| I-9 | 我们的库读不出来时（数据损坏 / 被外来整库镜像覆盖，§13.17），既有配置仍可正常切换 | AC-10.1 作废后改由这条承担：读不到我们的表 ≠ 动过用户的表 |

**English**

Invariants outrank schedule; a PR that breaks one is not merged.

I-1 Pool writes only **rows** of `providers`, never its schema. I-2 `project(pool, assignments)` is a pure function of its inputs (idempotent, no hidden state), enforced by a property test. I-3 Pool **never writes client config files directly** — effects must go through the existing `sync_current_to_live(state)` at [live.rs:1049](../src-tauri/src/services/provider/live.rs); a unit test asserts that live changes only appear via that path. I-4 our tables stay out of the `SCHEMA_VERSION` ladder, CI-guarded. I-5 the eight `src/i18n/locales/*.json` files always have an empty diff, CI-guarded. I-6 ≥90% of our code lives in new files, counted by LOC at M1 exit. I-7 deleting a pool entry never cascades into any agent's existing live config (integration test: client files byte-identical after delete). I-8 the frontend `APP_SPECS` / backend `AppType::spec()` parity test stays green — reuse upstream's existing `frontend_parity_tests.rs` and `tests/config/appSpecs.json`. I-9 with the Pool disabled or its data corrupted, existing provider switching still works.

---

## 4. 开发方案 / Development approach

**中文**

### 4.1 分层

```
新增（零冲突）                                   改上游文件（受控触点）
─────────────────────────────────────────       ────────────────────────
src/components/pool/**          右栏 UI
src/types/pool.ts               类型
src/lib/api/pool.ts             invoke 封装
src/lib/query/pool.ts           TanStack Query
i18n bundle: downstream.*       自有文案
src-tauri/src/downstream_schema.rs   建表 + 自有版本键
src-tauri/src/services/pool/**  投影 + 判定 + 指派
src-tauri/src/commands/pool.rs  Tauri 命令
        │
        ▼ 只写行
   providers 表 ──► 19 个既有 editor ──► 客户端配置文件
```

落地时后端**合成一个目录** `src-tauri/src/downstream/`（`mod / schema / model / decide / project / dao / service / commands` 八个文件），没有分成 `downstream_schema.rs` + `services/pool/**` + `commands/pool.rs` 三处：目录越少，上游重构时我们要跟着找的位置就越少，`mod upstream_file;` 那一行也只有一处。上面这张图画的是**职责分层**，不是目录树。

登记表（`scripts/downstream-guards.mjs` 的 `CONTROLLED_TOUCHES`）里现在是 **8 条路径，预算 8 条**，全为加性。今天**8 条全部用掉**（1 / 2 / 4 / 5 / 6 / 7 / 8 / 9——编号 3 是"将来给 `AppSpec` 加位"的条件项，从未落地，不占预算）。第 5 与第 9 是 2026-12-16 D-10 那一批**一起**花的：只花第 5 条改不出菜单项的标题。**预算已满**，再要动第 9 个上游文件，必须先在本节写书面理由并显式改 `TOUCH_BUDGET` 与本节；`AppSpec` 加位（条件项 3）从今天起也没有格子了。

1. `lib.rs` 的 `generate_handler!` 末尾（[lib.rs:1640](../src-tauri/src/lib.rs)，113 条）+ `downstream_schema::ensure()` 调用 —— **已落地**：顶部一行 `mod downstream;` + 末尾 11 条 `pool_*` 命令（diff 共 16 行，纯加性）。`ensure()` 没有放在启动路径，改在第一次 `pool_*` 写命令里跑，理由见 [§13.5](#135-建表不在启动路径上)
2. `src/App.tsx` 挂载右栏与 `PoolAssignedView` —— **已落地（T-31）**：两处 import、中栏默认列表外面包一层 `<PoolAssignedView>`、在 `renderAppPage()` 里把正文与 `<PoolRail>` 并排成一行——**页头下面**，不是 `</main>` 之后（那一层从窗口第 0 像素起画，会压住页头，见 §13.15），设置页不挂。挂在这里而不是 `ProviderList.tsx` 里的理由见 [§4.6](#46-右栏-rail-的视觉规约) 那条"为什么不进 ProviderList"
3. `AppSpec` 若需加位则枚举末尾追加——前端 [src/config/appSpecs.ts](../src/config/appSpecs.ts)、后端 [src-tauri/src/app_config.rs](../src-tauri/src/app_config.rs) 的 `enum AppType`（两者由 I-8 的既有 parity 测试钉在一起）
4. **`README.md` 顶部 fork 横幅**（v0.4 新增）：一段引用块 + 界面稿 `downstream/mockups/frame-A-main.png`，用 `<!-- downstream:fork-banner:start/end -->` 两个哨兵包起来，**整块置于上游内容之上**。窗口内 `README.md` 被改 **18/800** 次（在 `upstream/main` 上量，2026-12-14；`HEAD` 窗口是 17——两个窗口的 800 条提交不是同一批。≈每 4–5 周遇上一次），届时**整块重贴**而不是合并进它——这是本条能进预算的全部理由。
   **横幅里的图必须用 Markdown 图片语法，不能用 `<img src="…">`**：上游有 `tests/config/readmeParity.test.ts`，它把八份 README 里每一个 `href="…"` / `src="…"` 按出现顺序逐个比对（`htmlLinks()`），只给英文版加一张图就会让其余七份各红一条。这条是踩过之后写下来的（提交 `ccd43e10c` 引入、`06b9391d1` 之后才发现）。同理横幅里不写 `>` 标题以外的 HTML。
5. **`ProviderCardActions.tsx` 把投影行菜单底部那条红色 `Delete` 换成「收回」**（FR-6 / FR-13，D-10；**2026-12-16 已用**）：实测该文件窗口内改动 **0/800**（全历史 14 次），是全仓库最冷的高价值触点；对比 `presentation.ts` 12/800、`ProviderCard.tsx` 29/800，选它冲突面最小。上游把 Delete 放在这个文件的 `⋯` 菜单里（[ProviderCardActions.tsx:233-244](../src/components/providers/ProviderCardActions.tsx#L233-L244)），且它已支持 `deleteDisabledReason`（禁用 + 理由）。
   **原计划与落地的不同，改因记录在 §11 D-10**：原本只"整行不渲染"，因为要求是"中栏不得出现删除标记"。真机跑过一遍之后这条不够——中栏那张卡是上游真卡片，把删除拿掉而什么都不说，用户看见的是"这张卡没有删除，但也没说它是谁"，而它明明**是**一个池条目的投影。落地成：投影行不渲染 `common.delete`，改渲染一条**非红色**的「从 <agent> 收回——凭据仍留在池里」，点的动作经 `App.tsx`（受控 2）分流到 `pool_unassign`，不是上游那条删除命令。**为什么不能只改这一个文件**：它只看得到 `providerName`，看不到 id（[ProviderCardActions.tsx:67-81](../src/components/providers/ProviderCardActions.tsx#L67-L81)），而"这一行是不是池的投影"是 `pool-` 前缀的事（§13.2）——于是需要第 9 条那一行传参。非池条目（含库里读不出来、只能删除的那类）保留上游自己的 Delete，一字不改。
6. **`tests/config/localeParity.test.ts` 得认识我们自有的 bundle**（T-34 带出来的，**今天已用**）：上游那条检查把整个 `src/` 递归扫一遍，要求"代码里每一个字面量 `t("a.b")` 都在 `en.json` 里有定义"。右栏的 38 个键住在 `src/i18n/pool/en.json`，按现状就会被报成"缺文案"。改法只有一处：给这条检查的 `exists()` 补一支"也查我们那份 bundle"（+13 行，纯加性）。**刻意没把我们的键并进 `reference`**——`reference` 同时喂着上面那组"每个英文键都必须在其余七份里存在"的用例，把 `pool.*` 塞进去等于要求另外七语去翻译一份它们根本不发的 bundle，一条加性改动会立刻炸出 7×38 条红；我们自己那份 bundle 的 en/zh 对齐由 `tests/components/pool/poolBundle.test.ts` 盯。另一条路（把键写进上游 `en.json`）否决：那要动的是八份 locale 文件本身，I-5 直接作废，还要搭进 7 份机翻
7. **`tests/msw/handlers.ts` 得回答我们自己的命令**（T-31 带出来的，**今天已用**）：上游的 `tests/setupTests.ts` 把"没有 handler 的 Tauri 命令"直接判失败——这是条好守卫（组件悄悄走了错误分支比报错更糟），所以我们每问一次后端，假后端就得有一条相应对策。右栏在每个 agent 页读一次 `pool_status`，于是 24 条 App 集成用例一起红。加进去的是 11 条 `pool_*` 的**惰性默认答案**（状态=未启用、列表=空）——正是真实安装"没人开过这个功能"时的样子，所以已有断言看见的界面与昨天一致。错误信息本身就是上游写的"add one to tests/msw/handlers.ts"，我们用的是它留的那个口子
8. **上游的一条集成测试点的是"那颗按钮在页头"这件事**（2026-12-16，**已用**）：`tests/integration/App.test.tsx` 有一条用例证明 Qoder 用的是通用页头 + 共用新增对话框，它的点法是 `within(document.querySelector("#content-area header")).getByRole("button", {name: /添加供应商/})`。我们把那颗按钮搬进右栏池头（§4.6）时它还活着——因为池默认关着，页头那颗就还在；池常驻（D-9）以后那个条件恒假，这条测试**真的红了**（不是疑似，报错原文是 `Unable to find an element with the role "button"`）。三个选择里人挑了"按钮留在池头"，于是这条测试改成去池头点（`[data-pool-rail]`），代价是一格受控触点：**NFR-1 由 ≤6 提到 ≤7**，理由就是这一条。教训比这一格值钱：**搬一颗按钮的位置，在这个仓库里等于改一条上游测试**，写文案的那天没人记下这件事——所以从现在起，凡"把上游的东西换个地方摆"的改动，落笔时就要问"上游有没有测试钉着这个位置"。
9. **`src/components/providers/ProviderCard.tsx` 多传一行 `providerId`**（2026-12-16，D-10 带出来的，**已用**）：第 5 条要按"这一行是不是池的投影"换菜单项，而 `ProviderCardActions` 手上只有 `providerName`——名字会撞、可被用户改，唯一可靠的是 id 前缀。可选的三条路里这条最便宜：**(a)** 本条——在 `ProviderCard` 已经握着 `provider` 变量的那一行旁边多传一个 `providerId={provider.id}`，`ProviderList.tsx` 一字不改，diff 1 行；**(b)** 用 React context 把"当前哪些 id 是池投影"灌到卡片下面，零上游文件，但 CardActions 仍然要 id 才能查表，绕回原问题；**(c)** 不改标签、只在确认框里说人话——零新增触点，代价是中栏继续把"收回"写成"删除"，正是 D-10 要修的这件事。本条实测窗口内改动 **29/800**（第 5 条引的那组数里就有它），比 `presentation.ts` 热、比 `ProviderList.tsx` 冷，选它是因为**只加一行、不改任何既有调用**。

**第 6、7 两条把 NFR-1 从 ≤5 顶到了 ≤6，这是一次显式的规约变更，按本节自己定的规矩走**：多出来的两格都是**上游测试与测试替身**（一份 parity 检查、一份 MSW 假后端），**没有一行运行时代码多碰**，两处 diff 共 ~45 行、纯加性、合并冲突面接近零（这两个文件上游改的时候通常是在末尾追加）。要否决这条变更也很容易：把 `TOUCH_BUDGET` 改回 5，守卫立刻把这两处 diff 报成违规——那时该改的是实现（比如让右栏别在关着的时候问后端），不是这条注释。数字仍然每天算给你看，这是它和"超了就当没超"的全部区别
**第 9 条把 NFR-1 从 ≤7 顶到 ≤8，同样是一次显式的规约变更，按本节自己定的规矩走**：它换来的是**一个字符串**——投影行菜单底部那条从「删除」变成「收回」。值不值这一格是可以争论的，而争论有明确的落点：把 `TOUCH_BUDGET` 改回 7，守卫立刻把这一行报成违规，那时该改的是实现（回到选项 (c)：只分流、不改标签），不是这条注释。**这一格买的不是功能，是「这个项目说话的方式」**，所以它必须在文档里说价，不能像上次那样等测试红了才记账。

窗口内一次也不改的文件不等于永远不会改；`0/800` 只说明"当前冲突期望值最低"，不减免 PR 里逐行列出改动行的要求（[§10.3](#10-变更控制--change-control)）。

### 4.2 数据设计

```sql
-- downstream_schema.rs 内，全部 CREATE TABLE IF NOT EXISTS，幂等
CREATE TABLE IF NOT EXISTS provider_pool (
  id            TEXT PRIMARY KEY,
  name          TEXT NOT NULL,
  base_url      TEXT NOT NULL,
  api_key       TEXT NOT NULL,
  wire_protocol TEXT NOT NULL,          -- anthropic|openai_chat|openai_responses|gemini_native
  category      TEXT,
  icon          TEXT, icon_color TEXT, notes TEXT, website_url TEXT,
  meta          TEXT NOT NULL DEFAULT '{}',
  sort_index    INTEGER,
  created_at    INTEGER
);

CREATE TABLE IF NOT EXISTS provider_assignment (
  pool_id       TEXT NOT NULL,
  app_id        TEXT NOT NULL,          -- 与 AppSpec.id 同一命名空间："claude","codex",...
  enabled       BOOLEAN NOT NULL DEFAULT 1,
  is_current    BOOLEAN NOT NULL DEFAULT 0,
  sort_index    INTEGER,
  in_failover_queue BOOLEAN NOT NULL DEFAULT 0,
  override_json TEXT NOT NULL DEFAULT '{}',   -- 仅该 agent 需要的差异：模型档位映射、thinking、别名
  projected_hash TEXT,                        -- 上次投影指纹，用于漂移检测（§4.3）
  PRIMARY KEY (pool_id, app_id)
);
CREATE INDEX IF NOT EXISTS idx_assign_app ON provider_assignment(app_id, enabled);
```

**刻意不建外键指向 `providers`**：`providers` 是投影产物、可被重建，外键会把派生数据的生命周期反绑到源上，破坏 I-2 与 FR-6。

版本记录不占 `SCHEMA_VERSION`：在既有 `settings` 表写 `downstream_schema_version`，与上游梯子在两个命名空间里。

### 4.3 投影与漂移检测（本节是本功能最大的风险点）

```
project(pool_row, assignments_for_app) -> Provider 行：
  以该 app 的 preset 模板为底，用 pool 的 base_url / api_key / wire_protocol
  覆盖连接字段，再套 override_json
```

**问题**：`providers` 行今天允许用户在全页编辑器里手改。Pool 化后，用户手改投影行、下次投影就会被覆盖——这正是上游 `live` 所有权层花大力气避免的事故（PLAN §2）。

**策略**：投影完成后计算该行内容指纹写入 `projected_hash`。下次投影前重读该行：

- 指纹相符 → 无人手改，安全覆盖
- 指纹不符 → 标 `DRIFT`，**停止自动投影**，UI 显式提示「该 agent 的配置已被手工修改，Pool 不再自动覆盖它」，并给两个出口：把手改吸收进 `override_json`，或放弃手改回到 Pool 值

理由与上游一致：**宁可停下来问，不可静默覆盖用户手写内容**。

> 本节的两处实现后来被 [§4.12](#412-provider-方言的统一表示与双向翻译ir--codec--a-canonical-form-for-provider-dialects-and-translating-both-ways) 换了底座：模板 match 变成 codec 的 `render`，指纹从"我们自己列的字段清单"改挂到上游 `Projection` 上。判据（三态、宁可停下来问）不变。

### 4.4 协议判定（纯函数，表驱动测试）

```rust
fn decide(app: &AppSpec, pool_wire: Wire, app_native: &[Wire]) -> Decision
```

| 条件（按序短路） | 结果 | 理由码 |
| ------------------------------- | ------- | -------------------------------- |
| 池条目为官方订阅卡 | Blocked | `OFFICIAL_NOT_POOLABLE` |
| `pool_wire ∈ app_native` | Direct | — |
| `app.route_mode == false` | Blocked | `PROTOCOL_UNSUPPORTED_NO_ROUTER` |
| `app.route_mode == true` | Routed | `PROTOCOL_VIA_ROUTER` |
| 其余（新增 AppSpec 未登记能力） | Blocked | `CAPABILITY_UNKNOWN` |

判定只读 `AppSpec` 的四个既有位（`additive` / `local_proxy` / `route_mode` / `stack`，[app_config.rs:351](../src-tauri/src/app_config.rs)）与 pool 的 `wire_protocol`。**不新增能力字段**——需要加位时在枚举末尾追加，并保持 I-8 绿。

> **这张表已按实现回写前的版本留着**：`route_mode == true` 单独不足以判成 `Routed`——路由器转不转是"agent × 协议"这一对的事实，不是 agent 级的事实。读 [`§13.12`](#1312-路由器的真相t-25-读出来的) 那张表与理由码第五个 `ROUTER_CANNOT_CONVERT`（§10 口径：规格原文不改，回写只进 §13）。

`additive`（共存式）与启动式卡片的写入语义差异不由本判定处理，交由既有 editor：本函数只决定 direct / routed / blocked。

### 4.5 Tauri 命令面（命名沿用仓库 snake_case 惯例）

```
pool_list() -> Vec<PoolEntry>              pool_create(input) -> PoolEntry
pool_update(input) -> PoolEntry            pool_delete(id, unassign_all: bool) -> DeleteReport
pool_blast_radius(id) -> Vec<AppId>        pool_assign(pool_id, app_id, override)
pool_unassign(pool_id, app_id)             pool_assignment_list(app_id) -> Vec<Assignment>
pool_decide(pool_id, app_id) -> Decision   pool_detect_duplicates() -> Vec<DupGroup>
pool_consolidate(groups, keys) -> Report   pool_set_enabled(bool) / pool_get_enabled()
pool_retry_apply(pool_id, app_id) -> ApplyOutcome        // FR-11：只重试失败的那一个 agent
```

**写侧命令返回 `FanoutReport`，不是 `bool`**：`pool_create` / `pool_update` / `pool_assign` / `pool_unassign` 都要返回逐 agent 结局，UI 才有东西可显示。`pool_delete` 同属此列（FR-13）。

```rust
struct FanoutReport { entry: PoolEntry, outcomes: Vec<ApplyOutcome> }
enum ApplyState { AppliedLive, WaitsUntilSwitch, SkippedDrift, Failed }  // ⌁ / ◌ / ⚠ / ✗
struct ApplyOutcome { app_id: AppId, state: ApplyState, error: Option<String> }

// FR-13：删除是池独有的动作，且删一个仍被指派的条目本身就是一次扇出
struct DeleteReport { removed: PoolEntryId, outcomes: Vec<ApplyOutcome> }
// unassign_all == false 且仍有指派 → Err(AppError::PoolStillAssigned(Vec<AppId>))
//   调用方先用 pool_blast_radius(id) 拿到名单，确认后带 unassign_all = true 再来一次
```

判定 `AppliedLive` 与 `WaitsUntilSwitch` 的分界是**该条目是否正是这个 agent 的当前项** —— 这条分界不是实现细节，是 FR-11 对用户承诺的内容本身（[§4.10](#410-编辑生效路径扇出--edit-propagation-fan-out)）。

前端对应 `src/lib/api/pool.ts`（invoke 封装）与 `src/lib/query/pool.ts`（Query key 与失效策略），沿用现有 `src/lib/api/providers.ts` + `src/lib/query/` 的分层，不新造范式。

### 4.6 UI 状态（v0.2 界面稿定型，见 [mockups/provider-pool-rail.html](mockups/provider-pool-rail.html)）

**三区职责**

| 区 | 内容 | 归属 |
| -------------------------- | --------------------------------------------------- | ------------------ |
| 右栏 Provider Pool | 全部池条目，与 agent 无关；**唯一的 `＋ Add` 入口** | 池 |
| 中栏 Assigned to `<agent>` | 池的**子集视图**：分派给当前 agent 的那几条 | 派生，不可在此新增 |
| 左栏 agent | 指派目标，承接拖放与拾取-点选 | 上游既有 |

- **子集关系必须写出来**：中栏标题为 `Assigned to <agent> — N of M pooled entries`，并给出分母；`Show not assigned (M-N)` 开关打开时在**同一列表**内以灰显行渲染补集，行上直接给 `＋ Assign to <agent> · direct / via router`。子集与补集同屏，避免在两栏之间来回找。
- **不可入池项单独分组**：官方订阅卡不走本地路由，**不入池**；中栏以 `NOT POOLABLE — OFFICIAL SIGN-IN` 分组呈现，只提供 `Manage in Auth Center` 跳转，不提供添加。中栏因此严格说是「池子集 ＋ 不可入池的官方卡」，规格与界面都按此陈述，不假装它是纯子集。
- **指派三档**，按顺手程度排序，全部要求键盘等价：
  1. **点一下**：池行上的 agent 图标即开关，点=分派、再点=收回（单 agent，最常用）
  2. **拾取-点选**：`Space` 拾取池行 → 左栏 agent 成为目标并**预先**预告判定（direct / via router / no router / launch-only）→ 连点多家 → `Esc` 释放
  3. **拖放**：拖到 agent 即分派；拖到收回条即收回。非法目标显示理由码，松手不生效
- **收回的视觉纪律**：拖出目标一律写作 `UNASSIGN — credential kept in pool`，**禁止**垃圾桶图标；删除池条目是独立的显式动作，不能由拖拽触发（FR-6 / I-7）
- 每次分派/收回产生可独立撤销的 Undo toast；不打断操作流
- 折叠态 56px 图标列，展开态 320–400px；状态存 `settings`，不进 localStorage。折叠后仍显示条目数、`＋ Add`、以及按当前 agent 汇总的 `✓` 已分派 / `＋` 可分派 / `!` 漂移
- 指派上下文 = 左栏当前 agent；rail 顶部显示 `Assigning to: <agent> · <mode>`
- 拖拽复用现有 `@dnd-kit`
- 关键状态：空态（含"检测到 N 家原版填过的供应商 · M 组同地址 →［收拢…］"）/ 全部已分派 / 部分分派 / DRIFT（两出口：Absorb into override 或 Discard local edit，不猜意图）—— **四态**各有文案，且每种语言里两两不同（§13.14 那条守卫）。原先的第五态 `Pool 关闭` 随开关一起删了（D-9）
- 例外入口降级：`Add agent-local entry (not pooled)…` 只作为中栏底部的次级链接存在。**v0.1 中栏那个「＋ 添加供应商」二分按钮取消** —— 添加只在池头发生，"入不入池"这个分支就不再存在
- 破坏性确认：FR-5 的扇出确认必须显示**具体 agent 名清单**，不接受"确定吗"式泛化文案；收回对话框默认勾选且灰显 `Credential kept in pool — no key is deleted`
- **指派与收回是符号，且符号只出现在固定槽位（FR-12）**：每个池行右端恒有一枚**动作槽**，语义由 rail 顶部的指派上下文决定 —— 未指派给当前 agent 显示 `⊕`（点一下即指派，无对话框），已指派显示 `⊖`（点一下即收回）。**位置不变、语义翻转**。中栏补集行右端是同一枚 `⊕`，旁边带判定徽章；已指派卡片用 `⊖` 取代文字按钮。
  - v0.1/v0.2 把 assign 藏进"悬停 agent 图标才发现"，是设计失误而非文案问题：收回看得见、指派找不到。**不得依赖 hover 作为唯一发现路径**
  - 图标串（4–5 个高频 agent）保留为"给别的 agent 指派"的次要路径：淡=未指派、实=已指派，悬停/聚焦时在图标上叠 `⊕`/`⊖`
  - 19 个 agent 装不下图标串 → **长按动作槽或按 `A`** 打开 agent 多选弹层，逐项显示判定，**不可指派项保留可见并附理由**，不折叠成"将成功"
  - **符号规则**：状态用填充表示，动作用符号表示；每枚符号必须有 tooltip 与 `aria-label`；**文字保留在 toast、对话框与后果确认里** —— 符号承担高频重复动作，文字承担不可逆后果。符号集合上限 12 枚，新增走 §10
  - **符号可用性实测**：本机 Segoe UI 下 `⏻`(U+23FB) 与 `⭘`(U+2B58) **无字形**，"已写入文件但进程未重载"改用 `◐`；`⌁ ⊕ ⊖ ✓ ◌ ⚠ ✗ ↻ ◐ ⬤ ⣿` 可用。**实现必须换成 SVG 图标**，Unicode 只用于本稿
- **删除动词只属于池（FR-13）**：中栏是子集视图，它看不到"这条还被谁指派着"，所以它没有资格提出"删掉会怎样"这个问题 —— **把删除放在信息最少的地方，等于让用户在最看不清后果的位置做不可逆决定**。
  - 上游的删除**不是卡片上的垃圾桶图标**，而是 `⋯` 菜单底部一条红色 `Delete`（[ProviderCardActions.tsx:229-240](../src/components/providers/ProviderCardActions.tsx#L229-L240)）。所以"中栏不放删除标记"不等于"什么都不用做"：池条目的投影行在中栏仍是上游真卡片，那条 `Delete` 默认就在。落地见受控触点 5 + 9：投影行菜单底部不渲染 `Delete`，改渲染一条非红色的「收回」，点的动作在 `App.tsx` 分流到 `pool_unassign`（D-10）。行上的 `◈ pool · N agents` 徽章仍未做——它不再承担指路责任，只是锦上添花
  - **例外只有一种**：非池条目（`＋ Add agent-local entry`、以及[库里读不出来的行](../src/components/providers/ProviderList.tsx#L600)只能删除的那类）保留上游自己的 Delete —— 它们从不在池里，若中栏也拿掉删除，这些行就永远删不掉了。官方登录卡另有上游自己的拒绝逻辑（`ensure_card_deletable`，[mod.rs:7491](../src-tauri/src/services/provider/mod.rs#L7491)），不由本功能改动
  - 池侧删除 = 一次显式动作，`Delete from pool` **用文字不用符号**（不可逆后果由文字承担，FR-12 的同一规则），确认框逐名列出被指派的 agent 并说明这是"先解除 N 个指派、再删条目"的两步合一；未指派任何 agent 的条目直接删，不打断
  - **`pool_delete` 因此不再返回 `bool`**（见 §4.5）：删一个被 N 个 agent 持有的条目本身就是一次扇出，必须逐 agent 报告
  - 防御层次：UI 不入口是第一层；**不**额外去改 `services/provider/mod.rs`（窗口内 38/800，最热的上游文件之一）来硬拒投影行删除 —— 改为在 M3 加一条枚举测试，把上游所有能删 providers 行的入口列出来，真有能命中投影行的路径再花这个触点。理由：FR-6 已保证投影行被删时**池条目与凭据都还在**，后果是"重新指派即可恢复"，不是丢密钥

- **编辑后的实时扇出（FR-11）**：池行显示扇出条 `⌁2 ◌1 ⚠1 ✗1↻` 与 `edited <time>`；保存后 toast 汇总逐 agent 结局；rail 页脚有 `⚠ 1 skipped · ✗ 1 failed → review` 汇总入口；失败项行内 `↻` 只重试该 agent。详见 [§4.10](#410-编辑生效路径扇出--edit-propagation-fan-out)
- 界面文案一律英文进代码，i18n key 走自有 bundle；**任何计数（分母/分子）必须来自同一次查询**，避免"3 of 12"与"9 not assigned"互相打架；扇出条上的 `⌁2 ◌1 ⚠1` 之和必须等于该条目的指派数
- **子集视图的落点（实测后定型）**：上游 `ProviderList.tsx` 渲染的**本来就是该 agent 的 providers**，投影落地后它天然就是子集——无需改写。要补的只有两样：顶部的 `N of M` 计数条 与 下方的补集区块。二者都由我们在 `App.tsx` 的 `renderProviderList()`（实测位于 `App.tsx:1684`）**包一层** `<PoolAssignedView>` 实现，`ProviderList.tsx` **零 diff**。
  - 为什么不进 `ProviderList.tsx`：近 800 次提交内 `App.tsx` 27 次、`ProviderList.tsx` 14 次、`AddProviderDialog.tsx` 10 次 —— 中栏卡片是高频演化区，把补集逻辑塞进去等于把"计数条"挂到冲突面上；而包一层只增加已有的受控触点（T-31 已经改 `App.tsx`，不新增上游文件）
    - **测量方法（写死在此，避免下一次自己踩）**：`BASE=$(git rev-list --max-count=800 HEAD | tail -1)`，再 `git rev-list --count $BASE..HEAD -- <path>`。窗口随上游新提交滑动，所以这些数会 ±1 动。反例：`git log --oneline -800 -- <path>` 的 `-800` 限制的是**输出条数**而不是窗口，用它测出来的是"该文件全历史被改次数（上限 800）"——本仓库会给出 `App.tsx 307 / ProviderList.tsx 92`，比真值大一个数量级；本文档 2026-12-14 复核时就是这样错了一次，改回窗口法
  - 代价与边界：包一层意味着补集区块的灰显行由我们自绘（不与上游卡片同构），因此补集行**只承载"指派"这一个动作**，不复制配额页脚、故障转移徽标等上游卡片细节 —— 那些只在真卡片（已指派项）上出现，由上游自己维护
  - 这一层**总是**插入（D-9：池没有关闭态）。以前它挡在 `if (!enabled) return <>{children}</>` 后面，为的是 AC-10.1"没开就等于没部署"；现在钉的是另一半——包层不许把上游那列包住或替换掉，`ProviderList` 原样在包里

### 4.7 安全规格

1. **扇出确认**：文案含 agent 名列表与数量；数量 >0 时不可静默通过
2. **导出路径（FR-9 的落点）**：`export_config_to_file` → `db.export_sql()` → `export_sql_string()` → `dump_sql(&snapshot, &[])`，**全量 SQL dump，零脱敏**（[backup.rs:201-221](../src-tauri/src/database/backup.rs)）。现状唯一的保护是文件权限 `0600`（`atomic_write_private`，且有测试 `export_sql_sets_private_0600_permissions`）——**保护的是文件模式，不是内容**。
3. **同步与备份：今天不脱敏，而且不应脱敏（T-03 已核实，结论取代原假设）**

   | 路径 | 实现 | 含 key？ | 判定 |
   | ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
   | 导出 | `export_sql_string()` → `dump_sql(_, &[])` | 是 | 唯一可合理脱敏的路径 → FR-9 |
   | WebDAV / S3 同步 | 共用 `build_local_snapshot`（[sync_protocol.rs:384-394](../src-tauri/src/services/sync_protocol.rs)）→ `export_sql_string_for_sync()` → `dump_sql(_, SYNC_SKIP_TABLES)` | **是** | `SYNC_SKIP_TABLES` 只跳 7 张本地态表（日志 / 健康 / rollup / dedup，[backup.rs:145-153](../src-tauri/src/database/backup.rs)）；`providers` 与 `settings` 均在同步内容内 |
   | `create_db_backup` | `backup_database_file()` 直接复制 `.db` | 是 | 本地全量副本 |

   **不脱敏同步是正确设计**：不携带凭据则换设备无法恢复，那是它们的存在理由。据此三条处置：
   - (a) `provider_pool` / `provider_assignment` **保持在同步范围内**——跨设备同步供应商本就是需求
   - (b) FR-9 **复用 `dump_sql` 已有的 `skip_tables` 机制**扩展为值级替换（在内存快照中把 `api_key` 改写为占位符），不新造导出通路 → T-42 规模因此可能小于 2d
   - (c) **加密是既有但可选的**：`encrypt_artifact_for_upload` 在 `settings.encryption_key` 为空时**明文上传**（[sync_protocol.rs:161-173](../src-tauri/src/services/sync_protocol.rs)）。这是上游现状、非本功能引入，但 Pool 提高了集中度 → 开启 Pool 且 `encryption_key` 为空时，UI 必须提示先设置同步加密密钥
   - 先例：`UniversalProvider.apiKey` 今天已随 `settings` blob 经同步路径外发，池化不是首例，只是放大幅度

4. **测试夹具**：一律手写假 Key；禁止从 `~/.cc-switch/cc-switch.db` 取真实数据入仓（[§8 A-5](#8-ai-协作开发规范--ai-assisted-development-norms)）

### 4.8 迁移与回滚

| 项 | 做法 |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| Kill switch | `settings.pool_enabled`；关闭后 rail 隐藏、投影停摆，`providers` 保持最后一次投影结果可用（I-9） |
| 升级 | 首次建表 + `pool_enabled=false`，用户主动开启才生效——**不做静默启用** |
| 回滚 | 关掉开关 + 删两张自有表即可；`providers` 从未被改结构，故无需逆向迁移 |
| `UniversalProvider` 退役 | 顺序严格：先加 Pool → Pool 通过 AC → 才在 `AddProviderDialog.tsx:672` 撤其入口 → 保留其数据与结构体至少一个大版本 |
| 存量收拢 | 独立向导，默认不勾选（AC-8.1）；实现可参考上游既有 `import_*_providers_from_live` 的"从 live 反向导入"模式 |

### 4.9 测试策略

| 层 | 范围 | 工具 |
| ---- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| 单元 | `decide()` 全表驱动、`project()` 纯函数、漂移指纹 | Rust `#[test]`，`src-tauri/src/services/pool/tests.rs` |
| 属性 | NFR-3 投影幂等：随机 pool/assignment 重放两次比对 | quickcheck 风格属性测试 |
| 集成 | 指派→`sync_current_to_live`→临时 HOME 下客户端文件断言；I-7 删池字节不变 | Rust + 临时 HOME（NFR-7） |
| 契约 | I-8 AppSpec 前后端一致 | 复用 `frontend_parity_tests.rs` + 重新生成 `tests/config/appSpecs.json` |
| 前端 | rail 四态、三档指派（含纯键盘路径与 `⊕/⊖` 动作槽）、拖放合法性、扇出结局呈现与收回确认 | vitest + Testing Library + msw |
| 守卫 | I-4 / I-5（locale 零 diff、schema 梯零 diff） | 自有 CI job |
| 手工 | AC-2.1 / 4.1 / 6.1 / 8.1 / 10.1 / **11.1 / 11.2** | 真机清单，M 出口逐条签核 |

### 4.10 编辑生效路径（扇出） / Edit propagation (fan-out)

需求原文是"每次修改 provider pool 中某个 provider 时，已被指派的 agent 应获得实时更新"。**"实时"必须拆成三层，否则承诺无法兑现**：

| 层 | 更新对象 | 覆盖范围 | 是否由我们保证 |
| ------------------- | ----------------------------------------------------------- | ---------------------------------- | --------------------------------------------------- |
| **L1 库内投影** | 所有指派行的 `providers` 行（key / URL / 协议） | **全部已指派 agent** | 是 —— 同一次事务，恒成立 |
| **L2 本地配置文件** | 该 agent 的 live 配置，走既有 `sync_current_to_live` 与写锁 | **仅"该条目正是其当前项"的 agent** | 是 —— 同一次 Save 内 |
| **L3 运行中的进程** | agent 应用是否重读配置 | 取决于各 agent 自身行为 | **否** —— 只标 `◐ relaunch pending`，绝不说"已生效" |

**为什么 L2 只覆盖当前项不是缺陷**：你正在用的不是它。L1 已经把新值写进该 agent 的投影行，切换过去时读到的就是新值。把 19 个 agent 的 live 文件全部重写，等于替用户改了他没在用的东西。

**为什么 L3 不敢承诺**：上游自己就为这件事写了横幅（真机 Codex 页面顶部那条"切换前打开的会话可能仍在使用旧账号"），明确承认无法探测桌面端 / 编辑器扩展是否在运行。我们若宣称"已实时生效"，就是在替别人的进程做我们无法验证的承诺 —— 沿用上游 `⌘Q` 那句措辞，把不确定性交回用户。

**四条实现约束**

1. **一次 Save = 一次扇出**。对话框内输入不落盘（否则逐字符触发 N 次文件写，也违反 NFR-2 的意图日志语义）。保存按钮上直接显示 `⌁ apply to N`，**FR-5 的爆炸半径确认由此前移为按钮文案**，不再另弹一个确认框。
2. **结局不是成/败两态**，是 `⌁ AppliedLive / ◌ WaitsUntilSwitch / ⚠ SkippedDrift / ✗ Failed` 四态，逐 agent 返回（见 [§4.5](#45-tauri-命令面命名沿用仓库-snake_case-惯例)）。折叠成"已保存"就等于没实现 FR-11 —— 用户下一个问题必然是"我改了为什么没变"。（落地时补成六态：判定表在**写之前**就会拒的 `needsRouter` / `blocked` 不能被塞进 `SkippedDrift`，见 [§13.1](#131-逐-agent-报告从四态补成六态)）
3. **漂移项被跳过，不被覆盖**，并在 toast、行内计数、rail 页脚三处显式露出；两出口（吸收为 override / 丢弃本地改动）由人选择（§4.3）。
4. **失败不回滚已成功项**，提供仅针对失败 agent 的 `pool_retry_apply`；回滚已成功的一批只会制造更长的不一致窗口。重试必须幂等（NFR-3 保证重放字节一致）。

**性能判据**：NFR-5 的 P95 < 300 ms 覆盖整条扇出（最坏 19 个 agent 的本地文件写）。超标即视为缺陷，处理方式是把逐 agent 写合并为一次批写，而不是把提示改成"稍后生效"。

**English**

**4.1 Layering** — everything we own sits in new files (`src/components/pool/`, `src/types/pool.ts`, `src/lib/api/pool.ts`, `src/lib/query/pool.ts`, our own i18n bundle, `downstream_schema.rs`, `src-tauri/src/services/pool/`, `src-tauri/src/commands/pool.rs`) and writes only *rows* into `providers`, which the 19 existing editors consume unchanged. Exactly three controlled upstream touches, all additive: `generate_handler!` at `lib.rs:1640` + a `downstream_schema::ensure()` call; mounting the rail in `App.tsx`; appending an `AppSpec` variant only if a new bit is truly required.

**4.2 Data design** — the two DDL blocks above, all `CREATE TABLE IF NOT EXISTS`. Deliberately **no foreign key into `providers`**: that table is a rebuildable projection, and an FK would bind the source's lifetime to its own derivative, breaking I-2 and FR-6. Versioning lives in `settings.downstream_schema_version`, a different namespace from upstream's ladder.

**4.3 Projection and drift detection — the biggest risk in this feature.** `providers` rows are today hand-editable in the full-page editor; after pooling, the next projection would silently overwrite those edits — precisely the failure upstream's `live` ownership layer works hard to avoid. Mitigation: store a content fingerprint in `projected_hash` after each projection; before the next one, re-read the row. Match → safe overwrite. Mismatch → mark `DRIFT`, **stop auto-projecting**, tell the user which agent was hand-edited, and offer two exits: absorb the edit into `override_json`, or discard it and return to the Pool value. Same principle as upstream: stop and ask rather than silently overwrite.

**4.4 Protocol decision** — a pure function `decide(app: &AppSpec, pool_wire, app_native) -> Decision`, short-circuiting in order: official card → `OFFICIAL_NOT_POOLABLE`; wire supported natively → Direct; `route_mode == false` → `PROTOCOL_UNSUPPORTED_NO_ROUTER`; routing available → `PROTOCOL_VIA_ROUTER`; otherwise `CAPABILITY_UNKNOWN`. It reads only the four existing `AppSpec` bits — no new capability fields. Coexist/launch-only write semantics stay with the existing editors; this function only yields direct / routed / blocked.

**4.5 Command surface** — fourteen snake*case `pool*\*`commands as listed, with`pool_retry_apply`added for FR-11; write-side commands return`FanoutReport` (`⌁ AppliedLive / ◌ WaitsUntilSwitch / ⚠ SkippedDrift / ✗ Failed`) rather than a boolean, because the UI has nothing to show otherwise; the L2 split between `AppliedLive`and`WaitsUntilSwitch`is decided by whether the entry is that agent's current provider, which is the promise FR-11 makes to the user, not an implementation detail; frontend mirrors them through`pool.ts` api + query modules, reusing the repo's existing api/query split rather than inventing a new pattern.

**4.6 UI states** — fixed by mockup v0.2 ([mockups/provider-pool-rail.html](mockups/provider-pool-rail.html)). Three zones, three jobs: the **right rail is the pool** (agent-agnostic, and the **only `＋ Add` entry point**); the **centre column is a subset view of the pool** — the entries assigned to the selected agent, never a place to create; the **left rail is the assign target**. The subset relation is stated in words: `Assigned to <agent> — N of M pooled entries`, and a `Show not assigned (M−N)` toggle renders the complement inline in the same list as greyed rows carrying `＋ Assign to <agent> · direct / via router`, so subset and complement sit on one screen instead of two columns. Non-poolable official sign-in cards get their own `NOT POOLABLE — OFFICIAL SIGN-IN` group offering only `Manage in Auth Center`; the centre is therefore "pool subset plus non-poolable official cards", and the spec says so rather than pretending it is a pure subset.

Assignment has three tiers, all keyboard-equivalent: **(1) click** — the agent chips on a pool row are the toggle, click to assign and click again to revoke; **(2) pick-and-click** — `Space` picks up a row, the left rail becomes targets that **pre-declare** the verdict (direct / via router / no router / launch-only), click several agents, `Esc` releases; **(3) drag** — drop on an agent to assign, drop on the revoke bar to unassign, illegal targets show the reason code and do not fire on release. The revoke affordance is always labelled `UNASSIGN — credential kept in pool` and **never** a trash icon; deleting a pool entry is a separate explicit action that no drag can trigger (FR-6 / I-7). Every assign and revoke emits an independently undoable toast.

Collapsed 56px icon column / expanded 320–400px, persisted in `settings`; collapsed keeps the entry count, `＋ Add` and a per-current-agent roll-up of `✓` assigned / `＋` available / `!` drift. Assignment context equals the selected left-rail agent, shown as `Assigning to: <agent> · <mode>`; drag reuses `@dnd-kit`. Five states each with copy: empty (offering `Consolidate existing…`), all-assigned, partially-assigned, DRIFT (two exits — absorb into the agent override or discard the local edit — we never guess intent), pool-off. The agent-local exception is demoted to a secondary `Add agent-local entry (not pooled)…` link at the bottom of the centre column; **the v0.1 centre-column "add provider" split button is cancelled**, since adding only happens in the pool header and the "pooled or not" branch no longer exists. Destructive confirmations must list **concrete agent names**, never a generic "are you sure"; the unassign dialog shows `Credential kept in pool — no key is deleted` pre-checked and greyed. UI copy is English in code through our own i18n bundle, and **every count (numerator and denominator) must come from one query** so that "3 of 12" cannot contradict "9 not assigned".

**4.7 Safety — T-03 resolved, and it overturns the original assumption.** The blast-radius confirm lists names and counts. The export path is `export_config_to_file` → `db.export_sql()` → `export_sql_string()` → `dump_sql(&snapshot, &[])`: a **full SQL dump with zero redaction** ([backup.rs:201-221](../src-tauri/src/database/backup.rs)); its only protection today is the `0600` file mode from `atomic_write_private` (tested by `export_sql_sets_private_0600_permissions`) — it protects the file mode, not the contents. Sync and backup carry keys too: WebDAV and S3 share `build_local_snapshot` ([sync_protocol.rs:384-394](../src-tauri/src/services/sync_protocol.rs)) → `export_sql_string_for_sync()` → `dump_sql(_, SYNC_SKIP_TABLES)`, and that skip list covers only seven local-state tables (logs / health / rollups / dedup, [backup.rs:145-153](../src-tauri/src/database/backup.rs)) — `providers` and `settings` are inside the sync payload; `create_db_backup` copies the `.db` file outright. **Not redacting sync is correct design**: without credentials a new device cannot restore, which is the whole point of those paths. Therefore (a) keep `provider_pool` / `provider_assignment` **inside** the sync scope — cross-device vendor sync is the requirement; (b) FR-9 **extends `dump_sql`'s existing `skip_tables` mechanism to value-level substitution** (rewrite `api_key` to a placeholder in the in-memory snapshot) rather than building a second export path, which may shrink T-42 below 2d; (c) encryption is existing but **optional** — `encrypt_artifact_for_upload` uploads **in plaintext when `settings.encryption_key` is empty** ([sync_protocol.rs:161-173](../src-tauri/src/services/sync_protocol.rs)). That is upstream's status quo, not something this feature introduces, but the Pool concentrates credentials, so enabling the Pool with an empty `encryption_key` must prompt the user to set a sync encryption key first. Precedent: `UniversalProvider.apiKey` already leaves via the sync path inside the `settings` blob today — pooling is not the first instance, only a larger one. Fixtures use hand-written fake keys, never data pulled from `~/.cc-switch/cc-switch.db`.

**4.8 Migration & rollback** — no kill switch (D-9, 2026-12-16: the pool is the product, there is no "off" state to roll back to); nothing runs on the startup path, and our two tables appear the first time any `pool_*` command actually needs them — reads included, since the rail queries them the moment it mounts; rollback is dropping two tables plus three namespaced `settings` keys, and since `providers` was never re-shaped there is no reverse migration; retire `UniversalProvider` in strict order (Pool passes AC → remove its entry at `AddProviderDialog.tsx:672` → keep its data and struct for at least one major version); consolidation is a separate opt-in wizard, mirroring upstream's existing `import_*_providers_from_live` reverse-import pattern.

**4.10 Edit propagation (fan-out)** — the requirement is "when a pooled entry is edited, every agent that already holds it must get the update in real time", and **"real time" has to be split into three layers or the promise cannot be kept**. **L1, the DB projection**: every assigned `providers` row takes the new key/URL/protocol in the same transaction, for *all* assigned agents — guaranteed. **L2, the local config file**: rewritten through the existing `sync_current_to_live` under the existing write lock, but **only for agents whose current provider this entry is** — also guaranteed, within the same save. **L3, the running process**: whether the agent app re-reads its config is the agent's own behaviour — **not ours to guarantee**; we mark `◐ relaunch pending` and never say "applied".

L2's narrow scope is not a bug: you are not using that entry on that agent right now, and L1 already holds the new value for whenever you switch to it. Rewriting all 19 live files would be changing what the user isn't using. L3 is not promised because upstream itself prints a banner about exactly this (the "a session opened before the switch may still use the previous account" notice) and admits it cannot detect whether the desktop app or an extension is running — claiming "applied in real time" would be making a promise about someone else's process that we cannot verify, so we reuse upstream's `⌘Q` wording and hand the uncertainty back to the user.

Four implementation constraints: **(1) one Save is one fan-out** — nothing hits disk while the user types, and the Save button itself reads `⌁ apply to N`, which moves FR-5's blast-radius confirmation from a dialog into the button label; **(2) the outcome is not pass/fail** but `⌁ AppliedLive / ◌ WaitsUntilSwitch / ⚠ SkippedDrift / ✗ Failed` per agent (see §4.5) — collapsing it into "saved" means FR-11 is not implemented, because the user's next question is always "I changed it, why did nothing change"; **(3) drifted rows are skipped, never overwritten**, surfaced in the toast, the row counter and the rail footer, with the two exits left to the human (§4.3); **(4) a failure does not roll back the agents that succeeded** — `pool_retry_apply` retries that one agent only, since rolling back successes buys a longer window of inconsistency, and any retry must be idempotent (NFR-3). NFR-5's P95 < 300 ms covers the whole fan-out, worst case 19 local file writes; if it overruns we batch the writes, we do not soften the message to "applies later".

**4.6 UI states (cont.) — symbols live in one fixed slot.** Every pool row carries an **action slot** at its right edge whose meaning is set by the assignment context shown at the top of the rail: `⊕` when the row is not assigned to the current agent (one click assigns it, no dialog), `⊖` when it is (one click unassigns it). **The position never moves; only the meaning flips.** The centre column's complement rows use the same `⊕` next to a verdict badge, and assigned cards replace their wordy "Unassign" button with `⊖`. Hiding assign behind "hover the agent chip and discover it" (v0.1/v0.2) was a design failure, not a copy problem — revoke was visible while assign was not, so **hover must never be the only discovery path**. The agent-chip strip stays as the secondary path for assigning to *other* agents (dim = unassigned, filled = assigned, `⊕`/`⊖` overlaid on hover or focus), and since 19 agents cannot fit in a chip strip, **long-pressing the action slot or pressing `A`** opens a multi-select popover that lists every agent with its verdict and keeps blocked ones visible with their reason rather than folding them into "will succeed".

**D-14 的订正（2026-12-17）**：上面那段"动作槽含义随顶部的指派上下文翻转"只在**中栏**成立。
右栏在 D-14 之后是池自己的视图，没有"当前 agent"这个上下文，所以它的行上不再是 ⊕/⊖ 一键翻转，
而是「指派给 ▾」与「收回 ▾」两颗**显式选 agent** 的菜单——§4.6 那句 "the right rail is the pool
(agent-agnostic)" 因此第一次真的成立。agent 芯片条与"长按动作槽弹多选"那个方案没有采用：菜单里
已经逐家列了理由，点不动的那几家带着理由留着，不折叠成"将成功"。
Symbol discipline: **state is shown by fill, action by glyph**; every glyph has a tooltip and an `aria-label`, and **words stay in toasts, dialogs and consequence confirmations** — symbols carry the high-frequency repeated action, words carry the irreversible consequence. The set is capped at twelve and new glyphs go through §10. **Glyph coverage was measured, not assumed**: under Segoe UI on this machine `⏻` (U+23FB) and `⭘` (U+2B58) have no glyph, so "in the file but not yet in the process" uses `◐`; `⌁ ⊕ ⊖ ✓ ◌ ⚠ ✗ ↻ ◐ ⬤ ⣿` render. **Implementation must ship SVG icons** — the Unicode here is for the mockup only.

Pool rows also carry a fan-out strip (`⌁2 ◌1 ⚠1 ✗1↻` plus `edited <time>`), the post-save toast lists per-agent outcomes, the rail footer aggregates what needs attention (`⚠ 1 skipped · ✗ 1 failed → review`), and a failed row offers `↻` that retries that single agent. The strip's parts must sum to the assignment count, same single-query rule as every other count.
**4.9 Test strategy** — table-driven unit tests for `decide()`; property test for NFR-3; integration tests under a temporary HOME (NFR-7) asserting client files after `sync_current_to_live` and byte-stability under delete (I-7); **fan-out tests for AC-11.1 asserting all three outcomes at once (one current agent gets `⌁`, one non-current agent gets `◌` with its file untouched, one drifted agent gets `⚠` with its bytes unchanged) and AC-11.2 asserting that a failing agent neither rolls back nor re-writes the others**; contract reuse of `frontend_parity_tests.rs`; vitest + Testing Library + msw for the rail's five states, the three assignment tiers including the pure-keyboard path and the `⊕`/`⊖` action slot, drag legality, the fan-out outcome strip and retry, and the confirm dialog; own CI guards for I-4/I-5; manual checklist for the seven AC scenarios (2.1, 4.1, 6.1, 8.1, 10.1, 11.1, 11.2), signed off per milestone.

### 4.11 读取存量供应商（"原版填过的 provider 要能读出来"） / Reading the providers the original CC Switch already created

**中文**

这句话里混着三个问题，实现与风险各不相同。先拆开，否则会把"我其实已经能看见"当成"还没做"，也会把"能看见"当成"已经进池"。

| 切面 | 它在问什么 | 今天的状态 |
| --- | --- | --- |
| **S1 看得见** | fork 能不能读到原版写的那些 `providers` 行 | **已经能，零代码**。两个 app 共用同一份库（见下"路径为什么共用"），中栏显示的就是同一张表。看着像"读不出来"通常是另外两件事之一：跑的是 dev（`CC_SWITCH_TEST_HOME` 指向临时目录 → 一个空库），或那台机器上的实例用的是别的数据目录（便携版 / `app_config_dir_override`） |
| **S2 进得了池** | 把一行的 `settings_config` 反解成一条池条目（URL + Key + 协议） | **没做**。这是 FR-8「收拢」缺的那个前置读取器，本节设计它 |
| **S3 跨安装** | 读**别人那一份** `cc-switch.db`（便携目录 / 另一台机器 / 原版准备卸载） | **没做**，而且要不要做取决于 D-3（新产品名要不要连数据目录一起换）→ 登记为 **D-5** |

**路径为什么共用**：`cc-switch.db` 落在 `get_app_config_dir()`（[config.rs:313-361](../src-tauri/src/config.rs#L313-L361)），默认就是 `~/.cc-switch`，**它不由 bundle identifier 派生**，只受三样东西影响：`CC_SWITCH_TEST_HOME`（测试覆盖）→ `app_store` 的 `app_config_dir_override`（便携）→ 默认目录（Windows 上默认位置没有 db 时才回退 `HOME/.cc-switch`）。所以换 identifier 改变的是**安装与实例锁**（§8 环境记录那条），不改"两个 app 读同一份库"。这条要说死，因为 D-3 一旦连数据目录一起换，S3 就从边角功能变成主路径。

**实测（本机真实库，只读取数，未把任何库内容写进仓库或文档）**：`PRAGMA user_version` = 31；`providers` 32 行，分布在 9 个 app_type（claude 7 · codex 7 · opencode 6 · pi 6 · gemini 2 · agy 1 · claude-desktop 1 · grokbuild 1 · mcode 1）；`settings` 里带着一份 `universal_providers`；`provider_endpoints` 14 行；`provider_type` 全 NULL；id 形状 = 31 普通 + 1 `universal-*`。四条只有真库能告诉我们的事（约束逐条落到实现，见 §13.17）：

1. 真库里 `providers` 有 **4 列是建表 DDL 里没有的**（`cost_multiplier` / `limit_daily_usd` / `limit_monthly_usd` / `provider_type`，后续迁移加的）→ **读外来库必须按 `PRAGMA table_info` 取列交集**，不能按我们的 DDL 假设列序；外来库版本不同就会读错列或报 no such column。
2. 一个供应商的候选地址在**另一张表** `provider_endpoints`（FK 到 `(id, app_type)`，`ON DELETE CASCADE`）→ 抽取器要问它，否则"URL"这一格比用户实际填的窄。
3. `universal_providers` **不是表**，是 `settings` 里的一整坨 JSON（[dao/universal_providers.rs:11](../src-tauri/src/database/dao/universal_providers.rs#L11)），形状本来就是 `{baseUrl, apiKey, apps{claude,codex,gemini}, models}` → **这类卡入池是无损的**（根本不用反解），它们的派生行 id 恒为 `universal-{app}-{id}`。
4. 于是 `providers.id` 有三个命名空间：`pool-*`（我们的投影行）、`universal-{app}-*`（上游统一卡派生）、其余（用户手填 / 预设）。**光看 id 前缀就能判来源**，不需要往 `providers.meta` 里写任何东西——那正是 §4.2 第 1 条禁令的原因。

**抽取器：形状签名 + 拒绝，不做猜谜。** 每 agent 一条"形状签名"，认得出才抽，认不出给理由码——这与 `project.rs` 那条"模板未登记就拒绝"（§4.3 第 2 条）是同一条纪律的反方向。

| agent | base_url 在哪 | api_key 在哪 | 协议 | 可复用的上游现成代码 |
| --- | --- | --- | --- | --- |
| claude | `settings_config.env.ANTHROPIC_BASE_URL` | `env.ANTHROPIC_AUTH_TOKEN`（其次 `ANTHROPIC_API_KEY`） | `anthropic` | `project.rs::claude_config` 的逆（我们已有） |
| codex | `config` 那段 TOML 的 `[model_providers.*].base_url` | `auth.OPENAI_API_KEY` 等 | `wire_api = "responses"` → `openai_responses` | `codex_config::extract_codex_base_url` / `extract_codex_api_key` / `extract_codex_auth_api_key` |
| gemini | `env.GOOGLE_GEMINI_BASE_URL` | `env.GEMINI_API_KEY` | `gemini_native` | `project.rs::gemini_config` 的逆 |
| claude-desktop | 代理网关那一支 | 同左 | `anthropic` | `claude_desktop_config::has_proxy_base_url_and_key` / `gateway_base_url` |
| grokbuild / omp / pi | 各自的 TOML / JSON | 同左 | 逐个核实 | `grok_config::extract_base_url`、`omp_config::provider_base_url`、`pi_config::provider_base_url` |

**为什么必须复用上游那几个 `extract_*`，不许另写一份映射表**：那些函数是"上游今天怎么读自己写出去的配置"的权威。复制一份就会漂一份，而且**漂了不红**——上游改了字段名，我们的抽取器只是安静地把 Key 抽成 `None`，用户看见的是"导入进去没有 Key"。首版只做 claude / codex / gemini 三个（`project.rs` 已经核实过的三个），其余 6 个 app_type 报 `READ_UNSUPPORTED`：**有理由码，不静默跳过**。
（再往前一步见 [§4.12](#412-provider-方言的统一表示与双向翻译ir--codec--a-canonical-form-for-provider-dialects-and-translating-both-ways)：这张抽取表会被 codec 表吸收——`parse` 与 §4.3 的 `render` 是**同一个模块的两个方向**，做成两份就必然漂。）

**入池动作的三条硬规矩：**

1. **只复制，不删除。** 首版"入池"永不改源行。理由不是保守，是**抽取必然有损**：`PoolEntry` 装不下 `settings_config` 里的自定义 env / headers / 模型档位，也装不下 `ProviderMeta` 里的 `custom_endpoints` / `usage_script` / `common_config_enabled`。删源行 = 用一次不可逆操作换一次有损转换。
2. **损失要先说出来。** 预览逐行列出"这一行有 N 个字段进不了池"（**字段名，不是值**），用户勾选时看见的是会丢什么，不是一句"导入成功"。这是 FR-5"确认必须显示具体后果"在读取器上的形式。
3. **来源写我们自己的 `provider_pool.meta`，不动表结构**（I-4）：`{"source":{"kind":"cc-switch","appType":"claude","providerId":"…","importedAt":…,"rowHash":"sha256:…"}}`。`rowHash` 同时服务幂等（NFR-3）与"源行后来又被人改过"的判定。Key 永不进日志、不进预览返回值、不进夹具与文档（A-5）；预览只回 `sk-****` + 末 4 位。

**去重键** = `normalize(base_url) + wire`。归一化本想说"沿用 `deeplink::provider::normalize_deeplink_base_url`"，实现时才发现两件事：**那个函数是私有的**（`deeplink::provider` 没把它 `pub` 出来，import 不进来），而且它只 `trim` + 去尾斜杠，**大小写与默认端口都不管**——`HTTPS://Example.COM:443/v1` 与 `https://example.com/v1` 在它眼里是两条地址，而这两种写法在真库里就是同一家。所以落地是 `downstream/inventory.rs::address_key`：上游那两条 + 转小写 + 去 `:443` / `:80`，**但路径差异保留**（`/v1` 与 `/compat` 是两个地址，吞掉就把两家并成一家了）。回写见 §13.18。同键已在池里 → 预览标 `已在池`、默认不勾。

**命令面（新增 3 条，全 `pool_*`，全部按 NFR-4 / AC-10.1 处置）**

```
pool_scan_providers()      -> Vec<ReadRow>    // 只读预览，不写库；关闭时返回空（与右栏"不存在"一致）
pool_adopt_providers(rows) -> AdoptReport     // 显式勾选后才写；写前 create_db_backup（FR-8）
pool_scan_external(path)   -> Vec<ReadRow>    // S3，依赖 D-5
```

**为什么不用上游现成的"导出 SQL / 导入 SQL"？** 因为 `import_config_from_file` 是**整库换镜像**：建暂存库执行 SQL、跑上游自己的 `create_tables_on_conn` + 迁移、换掉主库、再 `run_post_import_sync` **重写生效文件**（[backup.rs:238-310](../src-tauri/src/database/backup.rs#L238-L310)）。它会把我们两张表一起换掉（详见 §13.17），而且给的是"全部覆盖"，不是"我挑这几条"。整库搬运是**装机**该干的事，不是这个功能该干的事。

**触点预算：这条功能话 0 格。** 入口挂在池头（已有那颗按钮下面一条次级链接：`把已有供应商收进池…`）。行内那颗「入池」要做在 `ProviderCardActions.tsx` 里，会花掉留给 T-37 的最后一格触点——不做（§4.1）。

**S3 的读法（若 D-5 说要）**：`SQLITE_OPEN_READ_ONLY` 只读打开，但 WAL 库只读有两个坑（要能读到 `-wal`；需要恢复时报 `SQLITE_READONLY_RECOVERY`），所以稳妥做法是**先把库连同 `-wal`/`-shm` 整份拷进临时目录再打开**——上游读 codex 的 state DB 就是这个套路（[codex_state_db.rs:67-72](../src-tauri/src/codex_state_db.rs#L67-L72)）。加三道门：`PRAGMA user_version` **大于**我们的 `SCHEMA_VERSION` 就拒绝（外来库可能被更新的上游迁移改过形，不猜）；只按列交集取列；**不执行外来库里的任何 SQL、不采用外来库 `settings` 里的路径类键**（那是别的机器的路径），并对行数与文件大小设上限。

**测试（NFR-7）**：夹具 = 现造一个"假的原版库"（临时目录里建 `providers` + 手写三行假 Key、RFC5737 网址），喂给抽取器；外来库那支再加两条——缺列（少一个 `cost_multiplier`）与版本更高（`user_version` 大于 `SCHEMA_VERSION` → 拒绝而不是猜）。

**English:** "read the providers the original created" is three questions, not one. **S1, seeing them** is already true and cost nothing: the database lives at `get_app_config_dir()/cc-switch.db`, which is *not* derived from the bundle identifier, so the fork and the original read the same file — what looks like "it can't read them" is a dev run under `CC_SWITCH_TEST_HOME` (an empty throwaway home) or a portable install pointed somewhere else. **S2, pooling them** is the missing reader: per-agent shape signatures that reuse upstream's own `extract_codex_base_url` / `extract_codex_api_key` / `extract_base_url` helpers rather than mirroring them, because a mirrored table drifts **silently** — when upstream renames a field our copy just yields no key and every test still passes. Ship claude/codex/gemini first (the three `project.rs` already verified) and report `READ_UNSUPPORTED` with a reason code for the rest. Three hard rules for the adopt step: **copy, never delete** (extraction is lossy — a `PoolEntry` cannot hold custom env/headers/model tiers or the `ProviderMeta` flags, so deleting the source row trades an irreversible act for a lossy one); **say what is lost** before anything is written, field *names* not values; **keep provenance in our own `provider_pool.meta`** (never `providers.meta`, §4.2) with a `rowHash` for idempotency. Measured against the real local database: 32 rows over 9 app types, four columns the create-table DDL does not have (so a foreign database must be read by `table_info` intersection, not by our column order), candidate URLs living in a separate `provider_endpoints` table, and `universal_providers` being a JSON blob in `settings` rather than a table — which makes those cards *lossless* to adopt. `providers.id` turns out to carry three namespaces (`pool-*`, `universal-{app}-*`, everything else), so provenance is derivable from the id prefix alone. Upstream's own export/import SQL is not the answer: importing swaps the whole database image, rewrites live config files, and takes our two tables with it. Cost in controlled touches: **zero** — the entry point is a secondary link in the pool head, while a per-row action would spend the last reserved slot in `ProviderCardActions.tsx`. Whether the cross-install reader (S3) is needed at all is gated on D-3/D-5, because it only matters once the fork moves to its own data directory.

### 4.12 provider 方言的统一表示与双向翻译（IR + codec） / A canonical form for provider dialects, and translating both ways

**中文**

先盘点，再谈设计——**方言信息今天存在三处，方言知识散在六处**。要统一的是后者；前者不能动（动了就毁掉别人的配置）。

**三层存储**

| 层 | 是什么 | 谁是权威 |
| --- | --- | --- |
| 库内方言 | `providers.settings_config`：一 `(id, app_type)` 一行，自由 JSON，形状按 agent 而异 | 编辑与投影的输入 |
| 生效方言 | 各 agent 自己的配置文件（JSON / JSONC / TOML / `.env` / profile 目录） | **对累加式那 13 家，"别人家的 provider" 只活在这里** |
| 附属 | `meta`（强类型 `ProviderMeta`）、`provider_endpoints`、`provider_health`、`settings.universal_providers` | 各占一格，没有一份"总表" |

库内方言分两族，形状与所有权都不同：

- **切换式**（claude / codex / gemini / grokbuild / agy / claude-desktop）：行是生效文件的**镜像**——`{env:{…}}`、`{auth:{…}, config:"整段 TOML 文本"}`、`.env` 键、agy 的 gateway 块。"哪些键属于供应商"由上游那张**地板清单** [`live/floor.rs`](../src-tauri/src/live/floor.rs) 定义（关键字段 = 地址 / 凭据 / 模型名 / 协议选择器；另有"供应商独有字段"= 兼容开关与窗口值，切入时写、切走时只删上一家带进来且没被改过的），其余键归用户。
- **累加式**（opencode / openclaw / hermes / pi / dsh / kimi / mcode / omp / codebuddy / copilot / qoder / workbuddy / zcode）：agent 的文件里本来就并存多家 provider，CC Switch 只拥有其中一条 entry，行里存的是**该 agent 的原生形状**（kimi 是 `{provider: LLMProvider, models:{key: LLMModel}}`；codebuddy 是原生 `models` 数组里的一条、provider key 就是 model `id`；omp 的 `models.yml` 按文本编辑，遇到 anchors / tags / flow style **直接拒写**）。

**六处知识副本**（这才是病根）

| 位置 | 它知道的那一份方言知识 |
| --- | --- |
| [`live/floor.rs`](../src-tauri/src/live/floor.rs) | 切换式 5 家的关键字段 / 独有字段清单（含"前缀不能乱用"这类血泪注释） |
| [`live/project/{claude,codex,gemini,grok,agy}.rs`](../src-tauri/src/live/project/) | 每家的 `*Projection` 结构体，而且**三个方向都有**：`ClaudeProjection::of(settings)` 读、`direct_patch(prev, target)` 写文件、`store_into_row(row, projection)` 写回行 |
| `services/provider/{agent}_editor.rs` + `editor_toml.rs` | 编辑器如何读写这一族 |
| `services/provider/{agent}_direct.rs` + `proxy/providers/*.rs` | 本地路由器如何从方言里挖出上游地址 / Key / 协议（6 家有） |
| 前端 `forms/`（~15 份 `*FormFields` / `*ProviderForm` + `*ConfigEditor` 那一族原生键编辑器） | 界面形状，以及"不认识的键"已有的编辑形态 |
| **我们自己的两份**：`decide.rs::native_wires()` 与 `project.rs` 的 match | 可指派判定、投影模板 |

于是"哪些键构成一个供应商"这句话**有六份答案**，且不一致时不会红：`decide` 说能指派、`project` 说没模板、router 说挖不出 Key 是三件互不知情的事。`PoolEntry{base_url, api_key, wire}` 是统一语言的第一版雏形——只有三个语义字段。`UniversalProvider` **不是**答案（只有 3 家、存在 `settings` 一坨 JSON、没有 auth scheme / headers / limits，而且是上游可改的资产，T-43 本来就要退役它的入口）。

**设计：两级翻译，IR 坐在上游投影层之上，不在它旁边。**

```
方言 A 原文 ──parse──▶ ┌──────────────┐ ──render──▶ 该 agent 的 *Projection ──▶ 上游 patch ──▶ 生效文件
                      │   语义 IR     │   （键级，仍是方言原生键名）    （保序；解析不了就停）
池编辑器 / 别家的行 ───▶│ 一份，存我们的表 │◀── override_json ──┘
                      └──────────────┘
        下半段整体复用上游（I-2 / I-3 不破）；上半段每家一张表：downstream/codec/<agent>.rs
```

- **下半段不重写**：`live::project::*` 与 `live::patch::{json,toml,dotenv}` 的契约是"输入写前的字节，输出写后的字节；解析不了就报错，绝不退回空文档"。我们只交"哪些键等于什么"，**永不渲染整文件**。
- **上半段是新写的**：一个模块 = `parse`（**§4.11 那个读取器就是这半边，两者是同一份代码，别做两份**）+ `render` + `grade`（见下）。

**IR 第一版的字段**：identity（name / 排序）· endpoint（主地址 + `endpoints[]` 候选 + `wire`）· **auth**（scheme ∈ `bearer | xApiKey | apiKeyHeader | xGoogApiKey | oauthToken | apiKeyHelper{cmd,ttl} | awsOauth | vertexAdc | none`，加 secret / region / project / credentialsPath——Bedrock 与 Vertex 需要后三样）· **models**（角色表 `primary | haiku | sonnet | opus | subagent | review | reasoning | catalog` + `reasoningEffort`）· headers · compat（已知兼容开关的枚举 + passthrough）· cost（`cost_multiplier` / `limit_daily_usd` / `limit_monthly_usd` / `provider_type`——§13.17 发现真库里那 4 个孤儿列就落在这）· display（icon / 颜色 / 分类 / 备注 / 网址）· routing（`route_mode` 与协议选择器意图）· provenance（来源 + `rowHash` + `codecVersion` / `irVersion`）。

**字段进门槛**（防止 IR 长成第二个 `settings_config`）：一个语义字段进 IR 的条件是「**≥2 家表达得出来，且每家都有仓库内证据行号**」；够不上的留在信封里。这条写死在这里，新增字段走 §10。

**信封 = 不建模但不丢**。codec 声明它建模哪些键；未建模的原生键连同位置（`KeyPath`）存进新表 `provider_dialect(patch_json)`，render 时**先铺信封再盖 IR**。codex 那种"JSON 里塞一整段 TOML 文本"的行，信封按字符串的字节存，render 用 `live::patch::toml` 在信封上打补丁再塞回去——不 `format!` 重排（我们 `project.rs` 里那条"上游 `format!` 会被用户给的 name 写坏"就是同一个亏）。

**分级与门禁**——这一步把"三家能指派"变成"很多家能安全指派"：codec 对每个 IR 字段三选一 `Owns / Preserves / Loses`；`decide` 从"整张模板没登记就拒"升级成**字段级**：只有当该条目上**非空**的字段在该 agent 上是 `Loses` 才拒（新理由码 `FIELD_NOT_RENDERABLE`，走 FR-4 的置灰 + 说明），其余放行。于是 codex 今天就能安全指派——`web_search`、`model_context_window` 那类是 `Preserves` 不是 `Loses`。连带好处：§4.11 预览里那句"会丢什么"**由 grade 生成**，不再手写文案。

**六份答案并成一张表**：codec 登记表成为唯一权威——可指派判定（`decide` / 原生协议）、投影（`render`）、读取（`parse`）、损失清单（`grade`）都读它；`decide.rs::native_wires()`、`project.rs` 的 match、§4.11 的抽取表改为读 codec 表，各自守卫测试保留。**上游改一个字段名，红一处，而不是漂三处。**

**漂移指纹改挂 Projection**：`projected_hash = sha256(canonical_json(Projection::of(row)))`。§4.3 第 3 条的要求不变（指纹要恰好覆盖"我们会覆盖的那些字段"），但实现换底座——"我们拥有哪些键"的定义权在 `live::floor.rs`，把它请进来，指纹就和所有权同一个定义，不再是我们自己猜的一份字段清单。

**统一 ≠ 最小公分母**：池编辑器一份，编辑 IR；已知的 per-agent 差异走 `override_json`（模型档位那一类）；不认识的键走上游已有的原生键编辑器（`*ConfigEditor` 那一族）作第三级逃生口。**IR 不落地成第三种文件格式**：它只活在我们自己的表里，`providers.settings_config` 仍是那一族的方言原文——非池条目与上游的 UI 因此全都不变（原先这里还挂着一句"AC-10.1 的关掉就等于没部署"，那条已随开关作废，见 D-9）。

**落地顺序（不搞大爆炸）**：

1. **T-50** IR 类型 + `Codec` 接口 + 登记表 + `grade` 三态（纯类型与表，先不接线）
2. **T-51** claude codec：`render` 直接产 `ClaudeProjection`（写回行用上游 `store_into_row`），`parse` 复用 `ClaudeProjection::of` → 最快拿到第一份 round-trip 证据
3. **T-52** codex codec（TOML 信封走 `live::patch::toml`）· **T-53** gemini codec
4. **T-54** `provider_dialect` 表 + `DOWNSTREAM_SCHEMA_VERSION` → 2（自有梯子，幂等 `ALTER`，不碰 `PRAGMA user_version`）
5. **T-55** 指纹改挂 Projection · **T-56** 字段级门禁 + `FIELD_NOT_RENDERABLE`
6. **T-57** 逐家扩面：一家一个 PR、一份 golden 夹具，`owns ⊆ floor` 守卫与双判据 round-trip 过了才登记（沿用"未核实的 16 家显式留空"那条现有纪律）

**测试（两条判据，不是一条）**：① `parse(render(ir)) == ir`（IR 侧自洽）；② `render(parse(row))` 在**我们拥有的那些键上**与原行逐字节相等，且**非我方键一个字节不变**——第二条才是用户感知的承诺，用每家一份手写方言夹具跑（假 Key、RFC5737 网址，A-5 / NFR-7）。守卫：`codec.owns(agent) ⊆ 上游该家 floor`，**import 上游谓词**（`floor::claude_floor_env` 等）而不是复制清单——`downstream/router.rs` 那招。上游新增关键字段而我们没建模时会红；**这个方向的失败是安全的**，floor 的模块注释原文写着："漏掉的键会被当作用户键原样保留"。

**不做**：不把 IR 写进 `providers.settings_config`（那是上游会重写的列，也是别的 agent 的方言原文）；不重造 TOML / JSON 补丁器；不把 `UniversalProvider` 当 IR；不做"一次 19 家"。
**风险**：信封过期（信封从**行**导出，live 侧的用户键由上游引擎负责保留，两个所有权域各管各的，漂移检测仍在 Projection 上）；IR 膨胀（进门槛 + 每字段带证据行号）；codec 版本漂移（`codecVersion` / `irVersion` 存进 `provider_dialect`，版本变了只标 `needsRerender`，**不自动写**——写是 FR-11 那次保存的事）。
**D-6**：这套 IR 要不要反向输出给上游（提 PR / 让上游认这张表）？现假设**否**（N-1 / NFR-1），只把 codec 写成形似可为将来留门。

**English:** the dialects live in three places (the free-form `settings_config` per `(id, app_type)`; the agent's own config file, which for the 13 accumulative agents is the *only* place other providers exist; plus `meta` / `provider_endpoints` / `provider_health` / the `universal_providers` blob), but knowledge about them is copied across **six** places — upstream's floor list, its five `*Projection` modules (which already do read, write-file and write-row), the per-agent editor and proxy-direct modules, ~15 frontend form sets, and two of our own (`native_wires`, `project.rs`'s match). Inconsistent copies do not fail: `decide` can say "assignable" while `project` says "no template" while the router says "no key". The design is a two-level translation with the semantic IR **above** upstream's projection layer, not beside it: `parse` (which is exactly §4.11's reader — one module per agent, not two implementations) and `render` producing the agent's existing `*Projection`, so the byte-touching half stays entirely upstream's order-preserving patch engine that "errors instead of starting from an empty document". The IR's first field set covers identity, endpoint + candidate URLs, auth **scheme** (bearer / x-api-key / x-goog-api-key / OAuth token / apiKeyHelper / Bedrock / Vertex ADC, plus region, project, credentials path — the two cloud dialects need them), model **roles**, headers, known compat switches, the four orphan columns found in the real database, display, routing intent and provenance — with an entry bar (a field enters only if ≥2 dialects express it and each mapping has an evidence line in the repo) so the IR never becomes a second `settings_config`. What the IR does not model is not lost: unmodelled native keys stay in an **envelope** (`provider_dialect.patch_json`, keyed by `KeyPath`; codex's TOML-in-a-string is patched with `live::patch::toml`, never re-emitted with `format!`), laid back down before the IR is stamped on top. Each codec grades every IR field `Owns / Preserves / Loses`, and that grade replaces the blanket "no template → refuse" with a **field-level** gate (`FIELD_NOT_RENDERABLE`): an agent is blocked only when a *populated* field is genuinely unrepresentable — which is why codex can be assigned today, since `web_search` and `model_context_window` are `Preserves`, not `Loses`. The same grade generates the reader's "what you will lose" list instead of hand-written copy, and the six copies collapse into one registry that `decide`, `project`, the reader and the loss list all read: **when upstream renames a field, one guard goes red instead of three copies silently drifting.** The drift fingerprint moves onto the projection itself (`sha256` of the canonical `Projection::of(row)`), so "what we would overwrite" and "what we own" share one definition. Two acceptance bars, not one: `parse(render(ir)) == ir`, and `render(parse(row))` byte-identical **on owned keys** with every foreign key untouched — the second is what the user actually experiences. Ownership is checked by importing upstream's own predicates (`owns ⊆ floor`) rather than mirroring the list, and the failure direction is the safe one, in upstream's own words: a key we miss is treated as a user key and preserved.

### 4.13 首次运行的收拢迁移，与「和原版同形」这条兼容不变量 / First-run consolidation, and the "byte-shaped like upstream" invariant

**中文**

需求三件：**首次安装把原版所有方言提出来 → 并成一个去重的统一语言并集 → 并集里的条目指派给某 agent 时翻成该族方言、写进原版写的那个文件**。第三件最硬，它其实是在要求一条兼容不变量，我把它单独写死（E 段）。

**A. 「所有方言」的范围**（今天没有任何一份清单把这几样盘在一起）

| 来源 | 提取时要注意 |
| --- | --- |
| `providers` 全部 19 家的行 | **先扣掉官方种子与订阅卡**：[`providers_seed.rs`](../src-tauri/src/database/dao/providers_seed.rs) 的 `claude-desktop-official` / `codex-official` / `grokbuild-official`、`-official-acct-` 中缀与 `OFFICIAL_ACCOUNT_CARD_APPS`（`pub(crate)`，同 crate 可直接 import）。§4.6 早就定了"官方订阅卡不入池"，而本机那 32 行里**就混着它们**——不扣，首次迁移第一批就惹恼用户 |
| `settings.universal_providers` 那坨 JSON | 无损，直接用（§13.17） |
| `provider_endpoints` | 候选地址（本机 14 行），并进 `endpoint[]` |
| **累加式 13 家 agent 文件里、库里没有的条目** | 这些"原版知道、库里没有"。反向导入的现成方向是 `import_opencode_providers_from_live` / `import_openclaw_providers_from_live` / `import_hermes_providers_from_live` / `import_claude_desktop_providers_from_claude` —— **复用它们的方向与去重语义**，别新写一套 |

两族的判据不用手抄清单：[`AppSpec.additive`](../src-tauri/src/app_config.rs#L358) 就是注册表里的那一位（实测逐条读过：6 家 `false` = claude / claude-desktop / codex / gemini / grokbuild / agy，13 家 `true` = opencode / openclaw / hermes / pi / mcode / kimi / dsh / omp / copilot / codebuddy / workbuddy / zcode / qoder）。`decide` 与 codec 都读它，别再抄第四份家族表。

**B. 「并集」两个字的真语义 = 逐字段合并 + 冲突显式化，不是"挑一行当代表"**

- **确定性重复**：`normalize(base_url) + wire + keyHash 相等` → 自动成组（**仍要人确认**，FR-8 默认不勾）。
- **强提示**：同注册域、不同 path 或不同协议 → 标"可能同一家"，**永不自动合并**，逐组确认。
- **展示归组**：前端 `PRESET_FAMILIES` 只当**标签**用。上游注释明写"只是显示用的分组，不影响请求和 `category`"，而且稀疏（只给一家多版本的打）—— **不许当合并信号**。
- **并集是逐字段的**：claude 行贡献 headers、codex 行贡献 `reasoningEffort`、gemini 行贡献 Key、`provider_endpoints` 贡献备用地址。**同一字段出现两个不同值 = 冲突**，预览里逐字段摆出候选让人选，**不 last-write-wins**（与 §4.3"两个出口都摆在人面前，不猜意图"同一条纪律）。
- **keyHash 怎么算**：`sha256(salt + key)`，盐每安装随机生成、存我们自己的 `settings` 命名空间；比较只在 Rust 侧做，预览只显示截断位（A-5：明文 Key 不进前端、不进日志）。
- 诚实的前提：**没有任何跨 agent 的厂商身份**——DB 没有、preset family 是显示用且稀疏、`UniversalProvider` 是一张卡而不是身份。所以"同一家"是**推导**出来的，推导就必须保守、可确认、可撤销。

**C. 首次运行怎么触发（不碰启动路径）**

§13.5 那条"建表不在启动路径上"要保住，所以不新增 `setup` 钩子、`lib.rs` 一行不加：

1. 新增一条**一个字节都不写**的只读计数命令 `pool_inventory`：只回"每家多少行、几组疑似重复、扣掉几个官方卡"，**不含任何 Key / URL 明文**。写下时它"不受 kill switch 挡"的理由随开关一起没了（D-9），留下来的理由是更硬的那条：**它是我们自己的表还不存在时也成立的唯一一条读命令**，所以右栏第一次挂载就能问它。
2. 右栏**空态那张卡**就是首次运行的落地页：`检测到 N 家原版供应商 · M 组同地址 →［收拢…］`。点一下 = `pool_scan_providers()` → 预览（D-9 之前这里是两步：先 `pool_set_enabled(true)` 再扫）。池里已经有条目以后，收拢的入口降级成池头那条常驻次级链接——原版那边后来可能又添了几家。
3. 幂等标记写 `settings` 自有命名空间的 `pool.onboarded_at`（落地时的真名，与 `pool_enabled` / `pool.key_salt` 同一族；不占上游梯子）。两点与写下时想的不一样，就地记：**它是 UPSERT 覆盖，所以读作"最近一次收拢于"而不是"首次"**（要的是"这台机器见过存量"这个事实，不是首次时刻）；而且它**写进库、也随 `pool_inventory` 回给前端，但界面今天不据它决定任何东西**——首次运行那张卡判的是"当下还有没有可读的行"（`readableRows > 0`），所以收拢完又新填了几家，卡片会再出现。幂等不靠这个标记，靠 `provider_pool.source_key`：重复收拢只补差额。
4. 写之前 `create_db_backup`（FR-8）；**只建 `provider_pool` 行，`providers` 一行都不动**（§4.11 规矩 1）。

**D. 指派时写进"原版的文件"——两族的两条路已经存在，我们不重写**

`sync_current_to_live` 按 `AppSpec.additive` 分发（[mod.rs:8305-8318](../src-tauri/src/services/provider/mod.rs#L8305)）：切换式经 `live::engine` + 保序补丁，累加式经 [`sync_additive_app_to_live`](../src-tauri/src/services/provider/live.rs#L911) → 每家自己的 writer（opencode.json、`models.yml`、CodeBuddy 的 `models.json`…）。

> **这次收紧出来的新发现**：[`sync_all_providers_to_live`](../src-tauri/src/services/provider/live.rs#L861) 对累加式 app 是**把该 app 每一行都写进那个文件**（只有 `meta.live_config_managed == false` 能豁免）。也就是说对那 13 家，**行存在 = 已经在 agent 的文件里**，根本没有"等切换时再生效"这一态。我们今天那套 `⌁/◌/⚠/✗` 是照切换式画的 —— `ApplyState` 与 T-36 那串求和判据都必须按家族分岔（T-66）。累加式的"收回"要靠该家自己的 `remove_*_provider_from_live`，也不是 `is_current` 那套。

**E. 兼容不变量（建议登记为 I-10；未登记前先在本文与 AC 里生效）**

> **投影产物必须与原版写出的东西同形**：`providers` 行的方言形状、生效文件里被改的键、所有权边界，都要和原版自己写的一致。原版 UI 看见我们的投影行时，应该只当它是普通供应商。

三条落地：

1. 投影行的方言 JSON 由**上游自己的构造器**产出：claude 用 `ClaudeProjection` + [`store_into_row`](../src-tauri/src/live/project/claude.rs#L267)，统一卡形状用 `to_claude_provider` / `to_codex_provider` / `to_gemini_provider`，新建条目以该家 preset 模板为底。**我们 `project.rs` 今天手抄了 `claude-sonnet-4-20250514` 这类默认值——那是又一份会漂的副本**，改成调用。
2. 落盘只有 `sync_current_to_live` 一个出口（I-3，已成立）：文件的字节由上游引擎决定，不由我们决定。
3. 投影行 id 以 `pool-` 开头就是**给原版看的来源标记**（`providers.meta` 会被上游静默丢掉，§4.2）。

**兼容是双向的门，代价要说白**：原版也看得见我们。用户在原版里改投影行 = 在我们背后手改 → 漂移检测（§4.3）接得住；在原版里删投影行 = 行不存在 → 按现有第四态直接重写。§13.17 那条（原版做的整库镜像会换掉我们两张表）是这条不变量**管不到**的部分：同形只保证"它能读懂我们"，不保证"它会替我们留着"。新增不变量要走 §10 的书面理由 + 冲突估算 → 登记为 **D-7** 请人点头。

**F. 任务**：T-60..T-67 连同各自的 DoD 登记在 [§5 WBS 的 **M5b** 块](#5-工作分解-wbs--work-breakdown)（合计约 11 人日，全部落在自有文件，**不花受控触点**）。其中 T-65 与 T-67 是一对：先把默认值改为调用上游构造器，再用 golden 测试把"与原版同形"钉住——只做一个就等于没做。

**G. 不做**：不在首次运行时自动启用池（要人点）；不在首次运行时删任何源行；**不把投影行的 id 改成与源行相同来"去重"**（会撞掉"投影关系可推导"这条 I-2 的根）；不给累加式做"行存在但先不写文件"的私货开关（`live_config_managed` 那格留给上游自己的语义）。

**English:** the first run has to read *everything* the original knows, and "everything" is a list nobody has ever written down in one place: the `providers` rows across all 19 agents — **minus the seeded official cards and subscription cards** (`claude-desktop-official`, `codex-official`, `grokbuild-official`, the `-official-acct-` infix and `OFFICIAL_ACCOUNT_CARD_APPS`, all `pub(crate)` so we import them instead of re-typing; the 32 rows measured on this machine include them, and pooling an official subscription card on the very first screen would be the fastest way to annoy someone) — the `universal_providers` blob, the `provider_endpoints` candidates, and for the 13 additive agents the entries that exist **only in the agent's own file**, which upstream already knows how to pull in via its `import_*_providers_from_live` commands. The two families are not a hand-typed list either: `AppSpec.additive` is the registry bit (6 false, 13 true, read spec by spec), and a fourth family table would be exactly the kind of copy this section exists to delete. "Deduplicated union" means **field-level merge with explicit conflicts**, not "pick a representative row": a claude row contributes headers, a codex row contributes `reasoningEffort`, a gemini row contributes the key, `provider_endpoints` contributes spares — and where one field carries two different values the preview shows both candidates and the human picks, never last-write-wins. Certainty tier: normalized URL + wire + salted `keyHash` equality (compared in Rust; the browser only ever sees a truncated digest, per A-5). Hint tier: same registrable domain, never auto-merged. Cosmetic tier: `PRESET_FAMILIES`, which upstream's own comment calls display-only and which we forbid as a merge signal. There is **no cross-agent vendor identity anywhere** in the data model, so sameness is derived — and a derivation has to be conservative, confirmable and reversible. Triggering stays off the startup path: no `setup` hook, no new `lib.rs` line. One ungated read-only count command (`pool_inventory`, no keys, no URLs — ungated for the same reason `pool_status` is: the switch has to be drawable before anything is enabled) feeds the pool-off explanation card, which becomes the first-run page — *"N providers found from CC Switch · M likely-duplicate groups → [Enable and consolidate]"* — one click = enable + scan + preview, with `settings.pool.onboarded_at` as the first-run marker (a UPSERT of the *latest* adopt, not a first-ever timestamp) and a whole-database backup before any write. Writing into the original's own files is already two existing paths dispatched on `AppSpec.additive`: the engine's order-preserving patch for switch-style agents, `sync_additive_app_to_live` into each vendor's own writer for additive ones. The finding that changes our UI is that `sync_all_providers_to_live` writes **every** row of an additive app (only `meta.live_config_managed == false` exempts one), so for those 13 agents a row existing **means** it is already in the agent's file — the `◌ waits-until-switch` state does not exist there, and `ApplyState` plus T-36's summing rule must fork by family (T-66). The request's third clause is really an invariant, written down as a candidate **I-10: projections must be byte-shaped like what upstream itself would write** — the row's dialect shape, the keys touched in the live file, the ownership boundary — enforced by three moves: build projected rows with **upstream's own constructors** (`ClaudeProjection` + `store_into_row`, `to_*_provider`, preset templates) instead of the defaults `project.rs` currently hand-copies (another copy that will drift), land them only through `sync_current_to_live` (I-3), and keep the `pool-` id prefix as the marker the original can read. The cost is stated plainly: compatibility is a two-way door — the original sees us too, so a user editing a projected row there is a hand-edit behind our back (the drift guard catches it) and deleting one is "row absent" (the existing fourth state rewrites it), while §13.17's whole-image-import hazard is exactly what this invariant **cannot** cover: being readable by upstream does not mean upstream will preserve our tables.

---

### 4.14 池里到底存了什么，以及"改一次到处生效"是怎么发生的（给人读的那一版） / What the pool actually stores, and how one edit reaches every agent

这一节是 2026-12-16 被人问出来的：「请告知 provider 池的数据存储格式，以及实时翻译到各个 agent 的功能实现逻辑。」
它不设计新东西，只做一件事——把散在 §4.5 / §4.10 / §4.12 / §4.13 里的**已经成立的事实**摆成三张表，
让人可以不看代码就检查我们有没有说到做到。（同一份内容在实现注释里都有，但注释回答"这行为什么这么写"，
不回答"这台机器上现在存着什么"。）

**表一：我们自己的两张表（`src-tauri/src/downstream/schema.rs` 立，懒建，只写这三处）**

| 表 | 一行是什么 | 关键列 | 为什么这么存 |
| --- | --- | --- | --- |
| `provider_pool` | 一份**供应商凭据的母本**（与任何 agent 无关） | `id` = `pool-<32hex>`；**母本只有三样**：`base_url` / `api_key` / `wire_protocol`；显示位 `name` / `category` / `icon` / `notes` / `website_url`；`meta`（来源与"当时是从哪一行抄的"）；`source_key`（UNIQUE，收拢幂等就靠它）。**没有 `model` 列**——模型属于"这个 agent 要说什么模型"，住在下面的 `override_json` 里（§13.22 那个 `lost[]` 就是这条的账单，T-73） | `id` 同时就是投影行的 id——**池条目与它在某 agent 里的那一份共享同一个 id**，所以"这张卡是池的投影"这句话不需要额外的表就能说出口 |
| `provider_assignment` | 一条**接线**（母本 ⇄ 某个 agent） | 主键 `(pool_id, app_id)`；`enabled` / `is_current` / `in_failover_queue`（这三个是从上游那行**抄过来**的显示位，不是我们的真相）；`override_json`（只有这个 agent 需要的差异）；`projected_hash`（上次投影写出的那行的指纹 = 漂移检测的起点） | 「收回」= 删这一行，母本一个字节不动（FR-6 / I-7）。`projected_hash` 不在 = 从没投影过；在而对不上 = 有人手改过，我们**不覆盖**（`skippedDrift`） |
| `settings` 里我们的三个键 | 幂等标记与脱敏盐 | `downstream_schema_version`（不碰上游的 `user_version` 梯子，I-4）· `pool.onboarded_at` · `pool.key_salt` | 带命名空间，删掉这三个键 + 那两张表 = 干净回到上游 |

> **Key 的存法要说白：明文存在我们自己的 `provider_pool.api_key` 里**，与原版把 Key 存在 `providers.settings_config`
> 里是同一信任级别（本机、同库、同文件权限），没有加密，也不假装加密。A-5 管住的是它**不离开进程**：
> 收拢预览只带尾四位掩码与加盐摘要过 IPC，`pool_translate` 回填表单时把 Key 交给**本机**的上游表单，
> 落盘仍由上游的写文件路径完成（I-3）。防的是"顺手写进日志/测试/提交"，所以夹具一律假 Key（`sk-****…`）。

**表二：改一次之后发生了什么（写侧，`service.rs`；一次编辑 = 一次扇出 = 一次 L2）**

```
pool_update_entry（人手按保存，没有自动路径）
  └─ L1 对每个持有者循环：
       decide_entry → Direct / Routed / Blocked（协议判定只有一份，I-8）
       check_drift  → Safe / Drifted / UnknownOrigin（漂移不覆盖，只报告）
       project()    → 该 agent 的方言（模板只有 claude / codex / gemini 三家，其余 TemplateUnsupported）
       save_provider→ 写进 `providers` 那一行（id 就是 pool id）→ set_projected_hash
  └─ L2 上游的 sync_current_to_live 调**一次**：生效文件只有它一个作者（I-3）
```

回报是**逐 agent 六态**（`appliedLive / waitsUntilSwitch / skippedDrift / needsRouter / blocked / failed`），
界面原样画，不折叠成"已保存"。六态里只有两态是真的"没写进去"，其余四态都写了，差别在**什么时候生效**——
对 13 家累加式 agent，"行存在"就已经在文件里（§4.13-D，T-66 要按家族分岔）。

**表三：翻译这件事有两处，不是一处**

| 方向 | 什么时候用 | 走什么 | 失败时说什么 |
| --- | --- | --- | --- |
| 池 → 方言（写出） | 指派 / 编辑扇出 / 回填表单 | `project()`：模板 + `override_json` | `TemplateUnsupported`（16 家今天没有模板，拒而不猜） |
| 方言 → 池（读回） | 收拢存量 / 编辑器提交前 | `codec::read()`：三家各自经**上游自己的**取值函数（`ClaudeProjection::of` 等），不抄第四份表 | `NO_READER` / `NO_STATIC_KEY` / `KEY_SHAPE_NOT_PORTABLE` / `NO_ADDRESS` / `UNKNOWN_WIRE` / `BROKEN_DIALECT`，码在句子最前面，前端按前缀翻文案 |

两个方向合起来是**一条命令** `pool_translate`（D-11 / T-72）：给 `poolId` 是翻出去，给
`settingsConfig` 是翻回来，恰好给一个。为什么不拆两条：拆了就等于承认有两份方言知识，
而 §4.12 数过这个仓库已经有六份了。**已知不完美的地方写在 §13.22**：codex 的地址回读会带 `/v1`，
而 codex / gemini 每次保存都会被告知"有几个字段留在 agent 侧"——那几个字段是我们自己的模板写进去的（T-73）。


## 5. 工作分解 WBS / Work breakdown

**中文**

估算为**粗估人日**，不含评审与上游同步开销；S/M/L/XL 为相对规模。"层"列标明是否触碰上游文件——评审时先看这一列。

| ID | 任务 | 依赖 | 层 | 规模 | 粗估 | DoD（可验证） |
| -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------- | --------------------------------------------------- | ---- | ---- | --------------------------------------------------------------------------------------------- |
| **M0** | **前置与守卫** | | | | | |
| T-01 | 建 `downstream/` 骨架与本文件族入库 | — | 新增 | S | 0.5d | 文件存在，上游文件零 diff |
| T-02 | 自有 CI：I-4/I-5 守卫 + `typecheck`/`test:unit`/`knip`/`cargo test` | — | 新增 | S | 1d | 故意改一个 locale 文件 → CI 红 |
| T-03 | 核实 T-1：三条同步/导出路径是否脱敏 | — | 读码 | S | 0.5d | 结论回填 §4.7，附证据行号 |
| ~~T-04~~ | ~~kill switch `pool_enabled` 贯穿读写两端~~ **作废（D-9，2026-12-16）**：落地过、也真跑通过 AC-10.1，然后人决定池不该有关闭态；删掉的是 settings 键 + 2 条命令 + 1 个开关 + 五态里的 `off` | — | 新增 | S | 1d | 由"没被点就不写 + 只写自己的表 + 生效文件只走 I-3"三条接手 |
| **M1** | **P0 数据层** | | | | | |
| T-10 | `downstream_schema.rs` 建两张表 + 自有版本键 | T-04 | 新增 | S | 1d | 二次启动幂等；不触发上游迁移梯 |
| T-11 | `pool` DAO 全套 CRUD | T-10 | 新增 | M | 2d | 单测覆盖 CRUD + 约束 |
| T-12 | `decide()` 纯函数 + 全表驱动测试 | T-10 | 新增 | S | 1.5d | 5 条理由码路径全覆盖 |
| T-13 | `project()` 投影纯函数 | T-11 | 新增 | L | 3d | I-2 属性测试绿 |
| T-14 | 漂移指纹与 `DRIFT` 状态 | T-13 | 新增 | M | 2d | 手改投影行后停止自动覆盖 |
| T-15 | 临时 HOME 集成测试骨架 | T-13 | 新增 | M | 2d | NFR-7：测试不读写真实配置目录 |
| **M2** | **P1 服务层** | | | | | |
| T-20 | `commands/pool.rs` 14 条命令 + `lib.rs` 注册 | T-11 | 新增+**改1处** | M | 2d | `pool_list` 端到端可 invoke；写侧返回 `FanoutReport` |
| T-21 | 指派/撤销接 `sync_current_to_live` | T-13,T-20 | 新增 | M | 2.5d | I-3 断言：不经该函数无 live 变更 |
| T-22 | 扇出查询 + `⌁ apply to N` 预览数据（FR-5 / FR-11） | T-21 | 新增 | S | 1d | AC-2.1；保存按钮上的数字与逐个 agent 结局同源 |
| T-23 | 协议不匹配挂路由 | T-21 | 新增 | M | 2.5d | AC-4.1 + Routed 路径真机通 |
| **T-24** | **编辑扇出：L1 同事务 + L2 逐 agent 写 + 四态结局 + `pool_retry_apply`** | T-21,T-22 | 新增 | L | 3d | **AC-11.1 / AC-11.2**；漂移项字节不变；失败项不回滚成功项 |
| **M3** | **P2 右栏 UI**（受 D-1 门） | | | | | |
| T-30 | `ProviderPoolRail` 骨架 + 四态（原五态，`off` 随 D-9 删） | T-21 | 新增 | M | 2d | 四态截图入 PR（§13.14 那五张里有一张拍出的缺陷仍然算数） |
| T-31 | `App.tsx` 挂载 rail 与 `PoolAssignedView`（受控触点 2） | T-30,T-35 | **改1处** | S | 0.5d | 折叠态不遮挡现有布局；Pool 关闭时零插入 DOM |
| T-32 | 指派三档（chip 开关 / 拾取-点选 / 拖放）＋ **`⊕/⊖` 固定动作槽** ＋ agent 弹层 | T-30 | 新增 | L | 3d | 三档均可纯键盘完成；动作槽不依赖 hover 可见；非法目标显示理由码 |
| **T-36** | **扇出呈现：保存预览 / 逐 agent 结局 / 行内 `↻`** | T-24,T-30 | 新增 | M | 1.5d | `Save · ⌁ apply to N` 与实际结局一致；`⌁+◌+⚠+✗` 之和 = 指派数 |
| T-33 | 扇出确认对话框 | T-22,T-30 | 新增 | S | 1d | AC-2.1 文案含具体 agent 名 |
| T-34 | 自有 i18n bundle（`addResourceBundle`） | T-30 | 新增 | S | 1d | I-5 守卫绿（八份 locale 零 diff） |
| T-35 | `PoolAssignedView`：计数条 + 补集灰显区 | T-21 | 新增 | M | 1.5d | `git diff` 证明 `ProviderList.tsx` 零改动；计数与分母同源 |
| **T-37a** | **收回分流**：中栏投影行的删除动作在 `App.tsx` 里改走 `pool_unassign`，确认框标题/正文/按钮改说"收回——凭据仍留在池里"（非红色） | T-20,T-30 | 只改 `App.tsx`（受控 2，不新增） | S | 0.5d | 点投影行的删除**不再**调用上游删除命令；`provider_assignment` 与 `provider_pool` 各按其语义变化；非池条目一字不变 |
| **T-37b** | **菜单项标签**：投影行不渲染 `common.delete`，渲染一条非红色的「收回」（需 `ProviderCard` 传 `providerId`） | T-37a | **改 `ProviderCardActions.tsx`（受控 5）+ `ProviderCard.tsx`（受控 9）** | S | 0.5d | 投影行菜单里没有「删除」；非池行仍是红色「删除」+ `deleteDisabledReason`；两条都有 HoverTip |
| **T-37c** | 池侧 `Delete from pool` 确认（逐名列举被指派 agent + 两步合一）+ 枚举上游删除入口的守卫测试 | T-37a,T-32 | 自有文件 | M | 1d | AC-13.1 / AC-13.2；`DeleteReport` 已在，缺的是确认框那一半（**本批未做**） |
| T-24b | 核实"删掉的条目正是某 agent 当前项"时上游对 live 文件的处理（`ProviderService::delete_inner` 各 agent 分支） | T-24 | 读码，无改动 | S | 0.5d | 结论写回 AC-13.2 的确认文案；上游级联形态参考 `delete_universal`，但其 `let _ =` 吞错不可照抄 |
| **T-68** | **中栏计数条进模式分支**：`SwitchModePanel` 那条 `modeAppId` 分支也包 `PoolAssignedView`（今天只有无连接模式的 agent 有那条计数条，Claude Code / Codex 整条不挂） | T-35 | 只改 `App.tsx` | S | 0.5d | 在 Claude Code 页能看见"N 条池条目里占 M 条 · 显示未指派"；补集那一段在模式页也能展开 |
| **T-69** | **池条目对话框（复用上游表单）**：`PoolEntryDialog` = 我们的外壳 + 协议选择 + `forms/ProviderForm`；右栏新增与编辑共用它，删掉自造的 `PoolAddForm` | T-30,T-33,D-11 | 自有文件（import 上游 `pub` 表单） | M | 1.5d | 添加与编辑走同一组件；编辑回填的是该 agent 方言（经 `pool_translate`）；装不下的字段以 `lost[]` 明说 |
| **T-70** | **悬空接线**：`pool_providers_for_app` 回报"接线在、投影行没了"，行上给一颗「重新投影」（= 再 `pool_assign` 一次，幂等） | T-24,T-30 | 自有文件 | S | 0.5d | 手工删掉投影行（历史数据 / 导入洗掉）之后右栏不撒谎；重新投影一次即恢复，`projected_hash` 更新 |
| **T-71** | **写侧失效补全**：`assign` / `unassign` 的 `onSuccess` 也要失效上游的 `["providers", appType]` 查询（真机跑出来的：指派后中栏不刷新，要切页才看见；收回后那张卡还留在原地） | T-31 | 自有文件 | S | 0.2d | 指派后卡片立刻出现；收回后卡片立刻消失或（被手改过而降级时）以普通本地卡留下 |
| **T-72** | **`pool_translate`**：池条目 ⇄ 某 agent 方言的双向翻译（命令面 12 → 13），编排出走 `project()`、解码回 `codec::read()` | T-69,T-51 | 自有文件 + `lib.rs` 注册 + MSW 默认值 | M | 1d | 三家各一条往返测试：条目 → 方言 → 条目，字段相等（`lost[]` 允许非空）；读不出来的方言回 refusal 码 |
| **T-73** | **`lost[]` 不该由我们自己造成**：投影写进方言的 `model_reasoning_effort`（codex）与 `env.GEMINI_MODEL`（gemini）在回读时算"装不进池"，于是这两家每次保存都被提醒一次 | T-72 | 自有文件（`codec.rs` / `project.rs` / `PoolEntryDialog.tsx`） | S | 0.5d | 三条路线选一（接进 `override_json` / `translate_out` 标出"模板写的" / 回读时按来源分组）；改完那两条 `want_lost` 断言跟着变，**先改测试再改实现** |
| **T-74** | 中文里的虚线下划线（`decoration-dotted` 在 CJK 上几乎看不见）与 `ListItem` 把描述拼进 accessible name 那两处真机观察 | T-30 | 自有文件 | S | 0.5d | 中文截图上"次级链接"仍是次级；a11y 树里那条不再拼地址/Key 计数 |
| **T-75** | **编辑态的厂商模板**（D-12 翻案时才做）：给 `ProviderForm` 一个默认关闭的 prop，连同 `:1024` / `:1250` 两处 `!initialData` 一起放开；顺带决定"模板覆盖已填地址"要不要二次确认 | D-12 | 新增 | S | 0.5d | 受控触点 +1（≤9）· 上游行为默认不变 |
| **T-76** | 「指派给 ▾」第一次打开要发 N 条 `pool_decide`（N = 候选 agent，19 以内）；嫌慢就加一条批量读 `pool_decide_many(wire)`，菜单改成一次往返 | D-14 | 新增 | S | 0.5d | 命令面 14 → 15 · 判定逻辑不许复制（仍走 `decide_entry`） |
| **T-77** | 把中栏当前那一格（直连 / 路由 / 聚合）顺着 `App.tsx → PoolRail → PoolEntryDialog` 传进池编辑器，让聚合那一格用聚合的简化表单。**人 2026-12-17 选"先不接"**：池与 agent 无关，表单按 agent 实际生效模式画 | D-14 | 新增 | S | 0.5d | 0 触点（`App.tsx` 已登记） |
| **T-78** | **B 版：给 `AddProviderDialog` 一个默认关闭的 prop**（D-15 的后半）：关掉「统一供应商」那一类、把 `values.presetId` 一并交给 `onSubmit`、关掉 claude 的 live 读取与冲突流程。上游自己的入口不传它，行为不变 | D-15 | 新增 | S | 0.5d | 受控触点 +1（≤9） |
| **M4** | **P3 收拢与安全** | | | | | |
| T-40 | 重复检测启发式（URL+Key 归一化） | T-11 | 新增 | M | 2d | 假阳性样本入测试 |
| T-41 | 收拢向导 UI + 自动备份 | T-40 | 新增 | L | 3d | AC-8.1（默认不勾选） |
| T-42 | 导出脱敏 + 显式含密勾选 | T-03 | 新增+**改1处** | M | 2d | 导出文件默认无 pool key |
| T-43 | 退役 `UniversalProviderPanel` 入口 | AC 全绿 | **改1处** | S | 0.5d | 数据与结构体保留 ≥1 大版本 |
| **T-44** | **存量读取器 `downstream/read.rs`**：三 agent 形状签名 + 反解（复用上游 `extract_*`）+ `READ_UNSUPPORTED` 理由码 + `provider_endpoints` 候选地址 | T-11 | 新增 | M | 2d | FR-14 / AC-14.1；夹具是手造的"假原版库"（NFR-7）；上游 `extract_*` 被我们 import 而非复制 |
| T-45 | 预览与入池：`pool_scan_providers` / `pool_adopt_providers` + 池头那条次级链接 + 逐行损失清单 + 写前 `create_db_backup` | T-44,T-41 的 UI 壳 | 新增 | L | 2.5d | AC-14.2；`registeredCommands` 守卫绿（新命令带调用点一起交） |
| T-46 | 来源标记与幂等：`meta.source`（`kind`/`appType`/`providerId`/`importedAt`/`rowHash`） | T-44 | 新增 | S | 1d | 重复确认不产生第二批；`providers.meta` 零写入（I-4 / §4.2 第 1 条） |
| T-47 | 跨安装只读导入（**受 D-5 门**，未决前不排期） | T-44,D-5 | 新增 | L | 2.5d | AC-15.1；缺列与版本更高两条负测各一条 |
| **M5** | **统一方言层（IR + codec）**（§4.12 / FR-16 / FR-17；全部自有文件，**不花受控触点**） | | | | | |
| T-50 | `downstream/codec/`：IR 类型 + `Codec` 接口 + 登记表 + `grade` 三态（先不接线） | T-11 | 新增 | M | 1.5d | 字段进门槛写进模块注释；登记表是 `decide` / `project` / 读取器 / 损失清单的唯一源 |
| **T-51** | **claude codec**：`render` 产 `ClaudeProjection`（写回行用上游 `store_into_row`），`parse` 复用 `ClaudeProjection::of` | T-50 | 新增（import 上游 `pub` 项，不改其文件） | M | 2d | 双判据 round-trip 绿；`owns ⊆ floor::claude_floor_*` 守卫绿（import 谓词，不复制清单） |
| T-52 | codex codec（TOML 信封走 `live::patch::toml`，不 `format!` 重排） | T-50 | 新增 | L | 2.5d | 用户 TOML 里未建模的键逐字节回来；`wire_api` 与 `model_providers.custom` 往返一致 |
| T-53 | gemini codec | T-50 | 新增 | S | 1d | 同上双判据；`GOOGLE_*` 前缀键不误捡（floor 那条注释就是讲这个） |
| T-54 | `provider_dialect` 表（信封 `patch_json` + `codecVersion` / `irVersion`）+ 自有版本 → 2 | T-50 | 新增 | M | 1.5d | 幂等 `ALTER`；`PRAGMA user_version` 不动（I-4，有测试钉住） |
| T-55 | 漂移指纹改挂 `Projection::of(row)` | T-51 | 新增 | S | 0.5d | 用户键的手改**不**触发漂移；我方键的手改必触发（两条各一条测试） |
| T-56 | 字段级门禁：`decide` 读 grade，新理由码 `FIELD_NOT_RENDERABLE` | T-50,T-51 | 新增 | M | 1d | codex 在 `web_search` 存在时仍可指派；`Loses` + 非空才拒；FR-4 的置灰文案覆盖新码 |
| T-57 | 逐家扩面（累加式 13 家优先按用户实有数据排序） | T-51..T-54 | 新增 | 每家 M | 每家 1–2d | 一家一个 PR + 一份 golden 夹具；未登记的家继续显式 `Unsupported`（不猜） |
| **M5b** | **首次运行收拢迁移 +「与原版同形」**（§4.13 / FR-18 / FR-19；全自有文件，不花受控触点） | | | | | |
| T-60 | `pool_inventory`：不受挡的只读计数（无 Key / 无 URL 明文） | T-20 | 新增 | S | 0.5d | 关闭态也能问；返回值里没有任何凭据形状的东西 |
| T-61 | 官方种子与订阅卡过滤（import `providers_seed` 常量，不复制字符串） | T-60 | 新增 | S | 0.5d | 那几个常量 + 中缀各一条测试；假库里官方卡不出现在候选中 |
| **T-62** | **去重并集分组器**：`normalize+wire+keyHash` 成组、同域强提示、逐字段并集与冲突集 | T-44,T-51 | 新增 | L | 3d | AC-18.1 / AC-18.2；"family 只做标签"这一条有测试钉住 |
| T-63 | 并集预览 UI：逐组默认不勾 + 逐字段冲突候选选择器 | T-62,T-30 | 新增 | L | 2.5d | 复用 AC-8.1"默认不勾、逐组确认"；有未决冲突的组不给提交 |
| T-64 | 关闭态说明板 = 首次运行入口 + `pool.onboarded_at` | T-60,T-30 | 新增 | M | 1d | 一次点击 = 启用 + 扫描；`lib.rs` 与启动序列零新增 |
| **T-65** | 投影行改由上游构造器产出（`store_into_row` / `to_*_provider` / preset 模板），删掉手抄默认值 | T-51 | 新增（import 上游 `pub` 项） | M | 1.5d | AC-19.1 golden 绿；`project.rs` 里不再出现任何字面默认值 |
| T-66 | 扇出报告分族：`ApplyState` 按 `AppSpec.additive` 出态；收回走 `remove_*_from_live` | T-24,T-51 | 新增 | M | 1d | 累加式永不报 `◌`（AC-19.2）；T-36 求和判据分族成立 |
| T-67 | 「同形」守卫测试：同一 IR 经我们 vs 经上游构造器，逐字节相等 | T-65 | 新增 | M | 1d | 三家各一条 golden；上游构造器改了输出 → 我们红（这正是要的效果） |

**English**

Estimates are **rough human-days excluding review and upstream-sync overhead**; S/M/L/XL are relative sizes. The "layer" column is what reviewers read first — it marks whether a task touches an upstream-tracked file at all.

M0 lays the guardrails before any feature code: CI guards for I-4/I-5 (T-02 must go red when someone edits a locale file), the T-1 verification of redaction on the sync/export paths (T-03), and the kill switch threaded through both read and write (T-04 → AC-10.1). M1 is the pure-function core — schema (idempotent on second launch), DAOs, `decide()` with all five reason codes covered, `project()` with the I-2 property test, drift fingerprinting, and a temporary-HOME integration harness (NFR-7). M2 exposes twelve commands, wires assignment through `sync_current_to_live` under the I-3 assertion, and lands the edit fan-out (T-24) so a single Save updates every assigned row and reports per-agent outcomes. M3 (gated on D-1) builds the rail, wraps the agent page in `PoolAssignedView` (count strip plus greyed complement, with `ProviderList.tsx` left byte-identical), adds the three assignment tiers with the `⊕/⊖` action slot, the fan-out presentation (save preview, per-agent outcomes, inline retry) and our own i18n bundle. M4 does duplicate detection with false-positive fixtures, the opt-in consolidation wizard, export redaction, and finally retires `UniversalProviderPanel`'s entry point while keeping its data and struct for at least one major version. Reading the pre-existing providers into the pool (T-44..T-46, §4.11) sits in the same milestone and **costs zero controlled touches** — the reader lives in a new `downstream/read.rs` and imports upstream's `extract_*` helpers instead of mirroring them, the preview/adopt pair gets its entry point as a secondary link in the pool head, and provenance goes into our own `provider_pool.meta`. T-47 (a foreign `cc-switch.db`) stays behind D-5, since it only matters if the fork moves to its own data directory. M5 (§4.12) is the canonical-dialect layer — an IR plus one codec per agent, with `parse` doubling as the reader above and `render` handing values to upstream's own projection and patch engines — and it is also entirely new files: **the whole layer costs no controlled touches**, which is the point of putting it above upstream's projection layer instead of beside it.

Only five tasks touch upstream files at all: T-20 (`lib.rs`), T-31 (`App.tsx`), T-42 (export path), T-43 (`AddProviderDialog.tsx`), plus conditional `AppSpec` appends — which is how NFR-1 and I-6 are held. T-34 and T-31 have since added two more upstream paths, both test-side — `tests/config/localeParity.test.ts` (§4.1 item 6) and `tests/msw/handlers.ts` (item 7) — because our own bundle and our own queries make upstream test harnesses need to know they exist. NFR-1 was raised from ≤5 to ≤6 through the written process this section defines; the registry is full at 6/6 and `AppSpec` appends no longer have a slot (§13.13). No runtime file beyond `lib.rs` and `App.tsx` was touched.

**M3 落地进度以 [`downstream/PROGRESS.md`](PROGRESS.md) §2/§6 为准**（T-30 / T-31 / T-34 / T-35 已交，**五态真机截图已入 [`screenshots/`](screenshots/)**，复现脚本在 [`tools/`](tools/)；T-32 只交了固定动作槽那一档，T-33 / T-36 / T-37 未动）；本节是计划，不跟着每天改。

---

## 6. 里程碑与退出判据 / Milestones & exit criteria

**中文**

| 里程碑 | 内容 | 退出判据（全部满足才算完） | 阻塞条件 |
| ----------------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| **M0 前置** | 骨架、守卫、核实、开关 | T-02 守卫能变红；T-03 结论回填；AC-10.1 通过 | — |
| **M1 数据层** | P0 | `project()` 属性测试绿；临时 HOME 集成测试绿；**NFR-1 首次核算：新增文件 LOC 占比 ≥90%**；I-5 守卫绿 | — |
| **M2 服务层** | P1 | AC-2.1、AC-4.1 通过；**AC-11.1 / AC-11.2 通过（一次 Save 的三层生效与逐 agent 结局）**；I-3 断言测试绿；T-1 结论已落实 | T-03 若发现同步路径不脱敏 → 先修再继续 |
| **M3 右栏 UI** | P2 | AC-6.1 通过；rail 四态齐备；`⊕/⊖` 动作槽纯键盘可用（FR-12）；**中栏对池条目无任何删除入口（AC-13.1）**；扇出呈现与 T-24 返回一致；NFR-5 实测 P95 < 300 ms（含最坏 19 个 agent 的扇出） | **D-1 未定则 M3 不启动** |
| **M4 收拢与安全** | P3 | AC-8.1 通过；导出默认脱敏有测试；`UniversalProvider` 入口退役但数据保留 | AC 未全绿不得退役 |
| **M5 统一方言层** | P3+ | 三家（claude / codex / gemini）codec 双判据绿；`owns ⊆ floor` 守卫绿；`decide` / `project` / 读取器 / 损失清单四者读同一张 codec 表（各自旧守卫仍在）；`provider_dialect` 自有版本 = 2 且 `PRAGMA user_version` 未动 | 任一家的 `Loses` 字段清单未经真库核实前，该家不登记（沿用"未核实就显式 `Unsupported`"） |
| **M5b 首次收拢与同形** | P3+ | AC-18.1 / AC-18.2 / AC-19.1 / AC-19.2 全绿；首次运行入口不新增任何启动路径代码；`project.rs` 内无字面默认值；官方卡过滤用的是 import 进来的常量 | 有未决冲突（同字段两个值）的组若能被提交，即视为未完成 |

**每个里程碑通用出口**：`cargo check` + `cargo test` + `pnpm typecheck` + `pnpm test:unit` 全绿；完成一次上游同步（[§4 of PLAN](./PLAN.md)）并记录 `downstream.merged-upstream`；不变量 I-1…I-9 逐条自查签核。

**English**

M0 exits when the guards can actually go red, T-03's verdict is written back, and AC-10.1 holds. M1 exits when the `project()` property test and temporary-HOME integration tests pass, **NFR-1 is measured for the first time (≥90% of new LOC in new files)** and the I-5 guard is green. M2 exits on AC-2.1, AC-4.1 **and AC-11.1 / AC-11.2** (one Save, three layers of effect, per-agent outcomes) plus the I-3 assertion — and if T-03 found that sync paths do not redact, that fix blocks M2 completion. M3 exits on AC-6.1, all four rail states, a keyboard-usable `⊕/⊖` action slot (FR-12), fan-out UI that matches T-24's report, and measured P95 < 300 ms including the worst-case 19-agent fan-out; **M3 does not start while D-1 is undecided**. M4 exits on AC-8.1 with a tested default-redacted export; retiring `UniversalProviderPanel` requires every AC green beforehand.

Standing exit criteria for every milestone: `cargo check`, `cargo test`, `pnpm typecheck`, `pnpm test:unit` all green; one upstream sync completed with `downstream.merged-upstream` recorded; invariants I-1…I-9 checked off individually.

---

## 7. 工程规范 / Engineering conventions

**中文**

| 项 | 规范 |
| ------------ | ----------------------------------------------------------------------------------------------------------------------- |
| 分支 | 三条 ref 布局见 PLAN §4。功能分支 `feat/pool-<topic>` 从 `downstream` 切出，合回 `downstream` |
| 提交信息 | Conventional Commits；subject 引用 FR/NFR/AC ID，例 `feat(pool): assign via router on protocol mismatch [FR-3, AC-4.1]` |
| 单次改动上限 | ≤400 行 diff 或 ≤10 文件，超出必须拆分；纯机械重命名另计 |
| 评审门 | **每个 PR 两人**：一人看正确性，一人专看"是否破坏不变量与受控触点清单"。改上游文件的行必须在 PR 描述中逐行列出 |
| DoD | 代码 + 测试 + 文档三件齐全：本文相应小节回写实际接口/状态；无测试的功能 PR 不合 |
| 上游同步 | 每周一次（PLAN §4）；纯 merge 提交与适配修复分开提 |
| 禁止 | rebase 已推送分支、force push、`--no-verify` 绕钩子、把真实 API Key 写进任何被跟踪文件 |
| 依赖 | 新增 npm/crate 依赖须在 PR 描述说明理由与替代方案——45 万行上游项目的依赖面不由下游扩张 |

**English**

Branches: three-ref layout per PLAN §4; feature branches `feat/pool-<topic>` cut from and merged back to `downstream`. Commits: Conventional Commits, subject citing the FR/NFR/AC ID (e.g. `feat(pool): assign via router on protocol mismatch [FR-3, AC-4.1]`). Change size: ≤400 diff lines or ≤10 files per PR, otherwise split; pure mechanical renames are exempt. Review: **two reviewers per PR** — one for correctness, one solely for "does this break an invariant, and does the PR body list every upstream-file line changed" — and every upstream-file line must be enumerated in the PR description. Definition of done: code + tests + the corresponding section of this document updated; feature PRs without tests are not merged. Upstream sync: weekly (PLAN §4), with merge commits and adaptation fixes in separate commits. Forbidden: rebasing pushed branches, force pushes, `--no-verify`, and writing any real API key into a tracked file. Dependencies: new npm/crate deps need justification and alternatives in the PR body — the dependency surface of a 450k-LOC upstream is not ours to widen.

---

## 8. AI 协作开发规范 / AI-assisted development norms

**中文**

本项目会大量使用 AI 辅助编码，因此规范必须显式写出——上游 [CONTRIBUTING.md:501](../CONTRIBUTING.md) 明写"没有事先讨论的'路过式 PR'——**尤其是 AI 生成的**——可能会被直接关闭"。这套规范既是内部质量控制，也是日后回贡献时的自证材料。

| ID | 规范 | 理由 |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A-1 | **规格先行**：改动必须引用 FR/NFR/AC ID；无 ID 不写代码 | 防止 AI 在模糊指令下自造范围 |
| A-2 | **一次会话只做一层**（数据层 / 服务层 / UI 层其一）；跨层需重开会话并重新给上下文 | 降低跨层幻觉与无关改动 |
| A-3 | **人工逐行审阅门**：AI 产出必须逐行读过再提交；"看起来对"不构成合入理由 | AI 输出的自信语气与正确率无关 |
| A-4 | **验证必须是真实执行的命令输出**。禁止引用未运行过的测试结论；构建或测试失败必须原样上报，不得改写措辞 | 假"测试通过"是最昂贵的失败模式 |
| A-5 | **禁止把真实 API Key、内网地址、`~/.cc-switch/cc-switch.db` 内容粘贴进 prompt、fixture、commit、issue 或对话**。夹具一律手写假 Key | 池化后凭据密度更高（PLAN §6）；对话与 issue 是外部面 |
| A-6 | **事实核实门**：文档或代码中引用的函数名、文件行号、他人 handle、配置项，写入前必须 grep/读文件核实；**未核实必须显式标注"待核实"** | 本项目已有两例真实错误：维护者 ID 写成 `@YIZHEthefool`（实为 `@YUZHEthefool`）、接口写成 `Database::open`（实为 `Database::init()`）。两处都是凭印象写出的 |
| A-7 | **不得声称做过没做的操作**（分支、tag、合并、发布）。执行与否以 `git status` / `git log` 实测为准 | 与 A-4 同源：状态陈述必须可验 |
| A-8 | **测试先行**：`decide()`、`project()` 这类纯函数，先写失败测试再写实现 | 纯函数是 AI 最易写错又不报错的地方 |
| A-9 | AI 参与不豁免 [§7](#7-工程规范--engineering-conventions) 任何一条。**本地 commit 的署名遵循仓库/工具的署名配置，不人为增删**（本项目的 harness 配置要求 `Co-Authored-By` trailer，就照它写）。回上游 PR 时按上游规则如实说明人审与测试覆盖 | 上游关心的是质量与来源，不是工具种类；隐瞒反而有害。署名策略属于配置，不属于个人判断 |
| A-10 | 破坏性/不可逆操作（建仓库、推送、删除、改全局配置、发布）**必须先取得人类明确同意** | 与 PLAN §11 待批动作表一致 |

**English**

This project leans heavily on AI-assisted coding, so the norms must be explicit — upstream's [CONTRIBUTING.md:501](../CONTRIBUTING.md) states that drive-by PRs with no prior discussion, *"especially AI-generated ones"*, may be closed unreviewed. These rules are internal quality control and, later, the evidence we present when upstreaming.

- **A-1 Spec first**: every change cites an FR/NFR/AC ID; no ID, no code — this stops an agent from inventing scope under a vague instruction.
- **A-2 One layer per session** (data *or* service *or* UI); crossing layers means reopening with fresh context. Cuts cross-layer hallucination and drive-by edits.
- **A-3 Line-by-line human review**: AI output is read line by line before committing; "looks right" is not a merge reason. An agent's confident tone carries no information about accuracy.
- **A-4 Verification means actually run output.** Never cite the result of a test that was not run; report build/test failures verbatim without rephrasing. A fabricated "tests pass" is the costliest failure mode here.
- **A-5 Never paste real API keys, internal addresses, or `~/.cc-switch/cc-switch.db` contents** into prompts, fixtures, commits, issues or chat. Hand-write fake keys in fixtures. Pooling raises credential density (PLAN §6), and prompts/issues are external surfaces.
- **A-6 Fact-verification gate**: any function name, file line number, third-party handle or config key written into code or docs must be grep'd or read first; if unverified, it must be explicitly marked *unverified*. This project already produced two real errors of exactly this kind — maintainer `@YIZHEthefool` (actually `@YUZHEthefool`) and `Database::open` (actually `Database::init()`). Both were written from memory.
- **A-7 Never claim an operation that did not happen** (branches, tags, merges, releases). Whether something exists is decided by `git status` / `git log`, not by narration.
- **A-8 Test-first for pure functions**: write the failing test before `decide()` / `project()` — exactly the code an agent gets wrong without anything throwing an error.
- **A-9 AI involvement grants no exemption from [§7](#7-工程规范--engineering-conventions).** Attribution on local commits follows the repo's/tooling's configured policy — neither added nor removed by hand (this project's harness config mandates a `Co-Authored-By` trailer, so it is written). When upstreaming, state human review and test coverage truthfully per upstream's rules. Upstream cares about quality and provenance, not which tool was used; hiding it harms more than disclosing. Attribution policy is a configuration matter, not a matter of personal judgment.
- **A-10 Irreversible or outward-facing actions** (creating repos, pushing, deleting, changing global config, releasing) require explicit human consent first — matching PLAN §11's pending-actions table.

---

## 9. 风险登记册 / Risk register

**中文**

| ID | 风险 | 影响 | 概率 | 缓解 |
| -------- | ----------------------------------------------------------------------------------------------------- | ---- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R-1 | 上游重构投影所依赖的文件（`services/provider/mod.rs` 近 800 提交改 39 次、`proxy/handlers.rs` 34 次） | 高 | 高 | 投影只依赖 `providers` 表结构与 `sync_current_to_live` 签名；每周同步 + `cargo check` 兜住；I-3 保证不深入其内部 |
| R-2 | 静默覆盖用户手改的 `providers` 行 | 高 | 中 | §4.3 漂移检测；停下来问，不猜 |
| R-3 | rerere 自动套用错误的历史解法 | 中 | 中 | 开启 `rerere.autoUpdate` 但**合并后必须 `git diff` 复核 rerere 产出**；写进评审清单 |
| R-4 | 凭据集中：一个 Key 泄露影响 19 个 agent | 高 | 中 | FR-5 扇出确认；FR-9 导出值级脱敏（复用 `dump_sql` skip 机制）；Pool 开启且 `encryption_key` 为空时提示设置同步加密密钥（T-03 已查明：同步默认明文上传）；keyring 列为后续 |
| R-5 | **上游自己实现 19-agent 统一供应商**，差异化消失 | 高 | 中 | 尽快把线 A 地基推上游（PLAN §10），使我们的实现成为上游实现的一部分；右栏 UI 仍是差异 |
| R-6 | 分发签名未决（D-1/D-2），M3 做完无人可用 | 高 | 高 | 决策门前置；不做签名则明确转向"上游贡献 + 社区共识"路线 |
| R-7 | AI 辅助代码质量方差 | 中 | 中 | §8 全套 + 两人评审 + 纯函数测试先行 |
| R-8 | 每周同步不可持续（人力） | 中 | 中 | I-4/I-5 守卫 + rerere + 放置规则把冲突压到每 3 次 1 次小冲突（PLAN §5） |
| R-9 | 退役 `UniversalProvider` 引起用户数据困惑 | 中 | 低 | 严格顺序（PLAN §6 / T-43）：数据与结构体保留 ≥1 大版本，只撤入口 |
| R-10 | `git merge --ff-only` 镜像被自有提交污染 | 高 | 低 | 见下方"执行注意"；CI 断言 `main` 相对 `upstream/main` 无 ahead |
| **R-11** | **把扇出说成"实时生效"，而 agent 进程并未重载** | 高 | **高** | 生效分三层，只承诺 L1/L2（[§4.10](#410-编辑生效路径扇出--edit-propagation-fan-out)）；L3 一律标 `◐ relaunch pending` 并沿用上游 `⌘Q` 文案；AC-11.1 断言逐 agent 结局，禁止折叠成"已保存" |
| **R-12** | **符号在无字形的字体下渲染成豆腐块**（本机已实测 `⏻` `⭘` 缺失） | 中 | 中 | 实现用 SVG 图标而非 Unicode；本稿的符号可用性是**测出来的**，新增符号先测字形覆盖再进集合（§10 第 6 条） |

**执行注意（当前实况，2026-12-13 更新）**：本文件族与 `mockups/` 已提交在 `downstream` 分支上（基线标签 `downstream-base-v4.0.53` = `main` = 上游 `v4.0.53`），镜像分支的 `--ff-only` 性质未被污染（R-10 已闭合）。**仍然悬着的**：`origin` 目前指向上游 `farion1231/cc-switch`，任何 `git push` 都会推进到别人的仓库 —— 远端建立与重命名（PLAN §11 待批动作 #1/#2）必须先由人类执行；在那之前本分支只在本地存在，界面稿与本文档也都还没离开这台机器。

**English**

R-1 upstream refactors what the projection leans on (`services/provider/mod.rs` 39 edits, `proxy/handlers.rs` 34 in the last 800 commits) — mitigated by depending only on the `providers` schema and the `sync_current_to_live` signature, weekly sync with `cargo check` as the net, and I-3 keeping us out of their internals. R-2 silently overwriting hand-edited rows — mitigated by §4.3. R-3 rerere auto-applying a wrong past resolution — keep `autoUpdate` but **review rerere output with `git diff` after every merge**, added to the review checklist. R-4 credential concentration — FR-5, FR-9, T-03. R-5 **upstream ships its own 19-agent universal provider and our differentiation evaporates** — mitigate by landing Line A upstream fast, so our implementation becomes upstream's. R-6 distribution signing undecided (D-1/D-2): M3 finishes with nobody able to install it — hence the decision gate sits before M3, and without signing we explicitly pivot to the upstream-contribution route. R-7 AI code variance — §8 plus two reviewers plus test-first. R-8 weekly sync not sustainable — guards + rerere + placement rules. R-9 user confusion when retiring UniversalProvider — strict ordering, data and struct kept one major version. R-10 the `--ff-only` mirror gets polluted by our own commits. **R-11 promising "real-time" when the agent's process never reloaded** — likelihood high and impact high, because the user's first reaction to a silent no-op is to distrust the whole pool. Mitigated by the three-layer split in §4.10 (we promise L1 and L2 only), by always labelling L3 as `◐ relaunch pending` in upstream's own `⌘Q` phrasing, and by AC-11.1 which fails the build if outcomes collapse into "saved". **R-12 a glyph rendering as tofu where the font lacks it** — already measured, not speculated: `⏻` and `⭘` have no glyph in this machine's Segoe UI. Mitigated by shipping SVG icons and by testing glyph coverage before a symbol joins the set (§10 item 6).

**Execution note (live state)**: the two documents in `downstream/` are currently **untracked and sitting on the `main` branch**. Harmless while untracked, but **committing them on `main` immediately destroys that branch's `--ff-only` mirror property** (R-10). They belong on `downstream`, which requires executing pending action #1 from PLAN §11.

---

## 10. 变更控制 / Change control

**中文**

1. 修改本文档须走 PR，且 PR 描述须说明**受影响的 FR ID 与不变量 ID**。
2. 修改任一不变量（I-1…I-9）或非目标（N-1…N-9）必须在 PR 中附**书面理由 + 影响的冲突暴露估算**，并同步更新 PLAN.md；两者不一致时以 PLAN.md 为准。
3. 新增"受控触点"（改上游文件的点）需要显式登记进 [§4.1](#41-分层) 与 T 任务表，否则视同破坏 I-6。
4. 决策门 D-1…D-4 一旦有人类答复，在 [§11](#11-决策门与假设--decision-gates--assumptions) 记录**决定、日期、决策人**，不删原假设文本（保留决策轨迹）。
5. 已退役的方案不删除，标注 `deprecated` 与原因——下游分支的历史就是它的说服力来源。
6. **符号集合是受控接口**（上限 12 枚）：新增/替换一枚符号须附（a）该符号在 Segoe UI / PingFang 下的**字形覆盖实测**，（b）`aria-label` 文案，（c）与本表既有符号的语义距离说明。凭据集中功能的动作语义一旦改动，用户肌肉记忆成本由所有人承担。

**English**

Changes to this document go through a PR whose body names the affected FR and invariant IDs. Changing an invariant (I-1…I-9) or non-goal (N-1…N-9) requires a written rationale plus the revised conflict-exposure estimate, mirrored into PLAN.md; where the two disagree, PLAN.md wins. New controlled upstream touches must be registered in §4.1 and the WBS or they count as breaking I-6. When a human answers a decision gate, record decision, date and decider in §11 without deleting the original assumption — keep the decision trail. Retired approaches are marked `deprecated` with the reason rather than deleted: on a downstream branch, history is the source of its persuasiveness. **The symbol set is a controlled interface** (cap twelve): adding or replacing a glyph requires (a) measured glyph coverage under Segoe UI and PingFang, (b) its `aria-label` copy, (c) a note on how far its meaning sits from the glyphs already in the set — action semantics on a credential-concentrating feature become muscle memory that every user pays to relearn.

---

## 11. 决策门与假设 / Decision gates & assumptions

**中文**

| ID | 问题 | 影响 | 当前处理 |
| ------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| **D-1** | 是否支付 Apple Developer（$99/年）做 macOS 签名与公证 | **阻塞 M3**；决定产品是"给开发者用"还是"给普通用户用" | 未决。未定则 M3 不启动 |
| **D-2** | 是否购买 Windows 代码签名证书 | 价值取决于"上游是否已签名"——**未核实，别当已知**。核实前先分清两件事：Tauri updater 的 `.sig` 文件 ≠ Windows Authenticode 签名，看到 `.sig` 不代表 SmartScreen 会放行；真正的判据是 `Get-AuthenticodeSignature <发布物>.exe` 返回 `Valid` 且含证书主体。若上游确未签名，这是少数能在安装体验上区别于原版的点 | 未决（先在 PLAN.md §11 待决问题 2 关闭核实） |
| **D-3** | 新产品名 | 决定 `identifier`、deep link scheme、UI 文案、域名 | 未决。M4 前必须定 |
| **D-4 / T-1** | 导出 / WebDAV / S3 / 备份路径今天是否脱敏 API Key | 决定 FR-9 的实现范围与 T-42 规模 | **已核实（T-03 关闭）**：四条路径全部携带明文 key；导出是唯一可合理脱敏处，同步/备份必须保真。详见 §4.7 |
| **D-5** | 存量 provider 从哪儿读 —— **本 fork 要不要连数据目录一起换**（今天 `~/.cc-switch` 与上游共用，换 identifier 并不换库） | 决定 §4.11 的 S3（T-47）是主路径还是边角功能，也决定"两个 app 同时开着同时写一份 WAL 库"要不要防（§13.17 第 4 条）。**这是 D-3 的连带问题，但要分开答**：换 identifier 是安装与实例锁的事，换数据目录是"要不要跟原版共享凭据"的事 | 未决。**若维持共用**：T-47 不排期，S2（T-44..T-46）就够，且"原版填的 provider 能读出来"今天已经成立；**若换独立目录**：T-47 升级为首次运行的迁移向导（读一份外来库、挑几条、只读打开），并且必须同时决定共存策略 |
| **D-6** | 统一方言层（§4.12 的 IR + codec）要不要**反向输出给上游**——提 PR，或至少把 codec 做成上游能直接采纳的形状 | 决定 codec 的写法约束（要不要守上游的命名与结构约定）、要不要为上游再写一份文档，也决定我们能否少维护一层私有方言表 | 未决。现假设**否**（N-1 / NFR-1 不改上游），但 codec 一律写成"一家一文件 + 一张登记表"的形状，将来要提 PR 不必重写 |
| **D-7** | **要不要把「与原版同形」登记为不变量 I-10**（投影行与生效文件的字节形态 = 原版自己写出来的形态；见 §4.13-E） | 它一旦被接受就约束此后每一条投影：**不许手抄默认值、不许自造文件写法、不许绕过 `sync_current_to_live`**。冲突暴露估算 ≈ 零新增（我们本来就只经那一个出口落盘）；代价是"原版侧的用户手改/删除"从此是我们的常态输入而不是异常。新增不变量按 §10 需书面理由 | 未登记，但已在 §4.13 与 AC-19.1 / AC-19.2 里先行生效。**我的建议是接受**——它就是"这个 fork 能与原版共存"的全部前提 |
| **D-8** | **fork 与原版要不要共用同一个 bundle identifier 与 `ccswitch://` 协议**（今天 `tauri.conf.json` 写的还是 `com.ccswitch.desktop`，scheme 也是 `ccswitch`） | 装在同一台机器上的两份 app 现在**共用同一把单实例锁**（`tauri_plugin_single_instance` 按 identifier 建锁）：后启动的那一份会把 URL 转交给**先启动的那一份**，于是用户点了 fork 的深链接，弹出来的是原版窗口；Windows 的协议注册表项也是后装者赢。§4.13 的收拢让这件事从"边角不便"变成"日常会撞"——首次运行就要人点按钮，而两份 app 都读得懂那份库。改动很便宜（换 identifier + 换 scheme + `tauri.conf.json` 的 updater endpoints 那一栏），**贵的是后果**：换 identifier 之后单实例锁、协议注册、`%APPDATA%` 里的安装元数据全部分家，而**数据目录今天仍然共用**（那就是 D-5），所以要一起答"两份同时写一份 WAL 库怎么办" | 未决。**我的建议：换 identifier 与 scheme（例如 `com.ccswitch.downstream` / `ccswitchd://`），数据目录维持共用直到 D-5 有结论**；换之前先在本文钉住"两份同时开着时谁赢"的行为，别让它靠安装顺序决定 |
| **D-9** | **Provider Pool 要不要提供"关掉它"的开关**（人已于 2026-12-16 定：**不提供**，池常驻） | 删掉的东西是一整套：settings 键 `pool.downstream_enabled`、`pool_enabled` / `set_pool_enabled`、命令 `pool_status` / `pool_set_enabled`（命令面 14 → 12）、写闸门 `write_gate`、前端 `usePoolStatus` / `useSetPoolEnabled` / 顶上那颗开关、五态里的 `off` 与那块关闭态说明板、`pool.enable` / `pool.disable` / `pool.off.*` 文案。AC-10.1 与 NFR-4 那句"关掉等于未部署"随之作废，接手的是三条更具体的：没被点的动作不写、只写我们自己的两张表与带命名空间的键、生效文件只走 I-3。**代价两条，都要记账**：① 建表时机从"第一次真写"变成"第一次用到"——读命令现在也 `schema::ensure`，所以用户第一次打开应用，库里就会多出我们自己的两张表（写侧仍不启动、仍不自动）；② 少了一个"出了事先关掉再说"的现场止血阀，剩下的止血手段是换回上游版本（我们的东西全是加性的，删应用不留半成品）。细节见 §13.21 | **已决（人定，2026-12-16）**：池就是这款产品本身，界面始终有它。今天 6/7 格受控触点里的第 7 格就是这一条带出来的（§4.1 第 8 条） |
| **D-10** | **投影到 agent 的那张卡在中栏说什么语言**（人已于 2026-12-16 定：说池的语言） | 一张上游真卡片自带三样上游行为：`Delete`（删的是投影行，**不解除接线**）、`编辑`（改的也是投影行，等于每次手改都制造漂移）、以及"使用中删不掉"这条上游本就有的保护。还有两个查出来的洞：**(a)** 非当前的投影行能被上游删掉，接线行毫发无损地留在原地 → 右栏继续显示"已指派"、中栏没有卡，下一次扇出又静默把行造回来；**(b)** 中栏那条计数条只挂在**没有连接模式**的 agent 上，Claude Code / Codex 整条不挂 | **定的是**：`Delete` 换成「收回」（经 `App.tsx` 分流到 `pool_unassign`，凭据留在池里）；**`编辑` 保持上游语义**——改投影行就是 §4.3 两出口里的"把手改留在 agent 侧"，要改池的母本去右栏行上那颗编辑（T-69），把编辑也改走会让漂移那条逃生通道没有入口；**使用中不可删**由上游既有守卫继续承担（前端灰 + 后端 `is_referenced` 拒，[mod.rs:7619](../src-tauri/src/services/provider/mod.rs#L7619)，真机核对过，不改）。**代价：一格新触点（§4.1 第 9 条），NFR-1 ≤7 → ≤8**。洞 (a) 由 T-37a 堵正常门 + T-70 读侧自检兜历史数据；洞 (b) = T-68 |
| **D-11** | **添加 / 编辑池条目的界面：自造小表单还是复用原版对话框**（人已于 2026-12-16 定：复用原版） | 今天有两扇门、两种语言：橙色的"添加供应商"开**上游对话框**→ 写成这个 agent 的私有 provider；下面那条"添加到池"开**我们自己的五格小表单**→ 进池。用户看见的是同一个动作的两个名字，而它们的落点完全不同 | 右栏的新增与编辑都起**上游那个表单组件**（`forms/ProviderForm`，props 全可注入：`appId / initialData / onSubmit / submitLabel / isProxyTakeover`），我们的对话框只做外壳 + 协议选择；**自造的那个小表单删掉**——它就是 [PoolRail.tsx](../src/components/pool/PoolRail.tsx) 注释里自己禁止的"看起来像但功能小一号"那颗。**0 个受控触点**（不动 `AddProviderDialog.tsx` / `EditProviderDialog.tsx`，直接 import 它们共用的表单）。两个已知代价写在这里不藏：**(i)** 表单会读 live 配置做冲突提示，池模式下那是错的，用 `isProxyTakeover: true` 绕开，等于借了它的一个内部开关；**(ii)** 上游表单能编辑池装不下的字段（成本倍率、User-Agent、`meta`…），提交时把这些字段回成一句"这些留不住"（复用 codec 的 `lost[]`，不新造机制）。为了双向翻译加**第 13 条命令** `pool_translate`（池条目 ⇄ 某 agent 的方言），命令面 12 → 13（T-72）|
| **D-12** | **编辑池条目时要不要沿用"添加"那台厂商模板选择器**（人已于 2026-12-16 定：**不要**，0 触点） | 上游通用表单里那台选择器的开关是 `presetSelector = !initialData && <ProviderPresetSelector/>`（`ProviderForm.tsx:2795`）。我们新建时不传初值 → 那台机器**原样在**（"添加保持原版模板界面"因此已经成立，用的是上游那台，"通用供应商 universal"那一格因没传 `onUniversalPresetSelect` 被上游自己不画，见 `ProviderPresetSelector.tsx:728`）；编辑时必须传初值回填 → 同一道门把模板关掉。要留住 = 给 `ProviderForm` 加一个默认关闭的 prop，并把另外两处 `!initialData`（`:1024` codex 自定义模板种子、:1250 gemini 系自定义投影）一起放开 = **第 9 个受控触点**（NFR-1 今天 8/8 满）。另一条 0 触点的路不干净：`presetEntries` 的 id 是预设数组下标，`AddProviderDialog` 与 `useProviderCategory` 按下标回查，我们抄一份迟早错位 | **定的是**：不花那一格。今天要换厂商模板走两步——**新增一条（有模板）+ 把旧的收回**（收回不动池的母本，见 D-10）。**已知例外写进代码注释**：回填本身失败时（这家 agent 表达不出条目 → `pool_translate` 拒）`initialData` 也是 `undefined`，编辑态反而露出模板机而表单是空的；今天不拦（不点保存什么都不写），用例把它钉在原样上（`tests/components/pool/PoolRail.test.tsx` 的"翻译不回来"）。**这条门只是通用表单 `ProviderFormFull` 的**：kimi / qoder / copilot / claude-desktop 各自渲染自己的选择器（如 `KimiProviderForm.tsx:397`），将来加第四门方言要回来看这条。要翻案 = 1 格，账在这里 |
| **D-13** | **新建池条目时模板怎么选、记不记**（人已于 2026-12-17 定） | 上游表单交出来的 `ProviderFormValues` 本来就带 `presetId` / `presetCategory` / 图标，我们一直没存；新建与编辑又长着两副面孔（新建是"顶部一张模板列表 + 下面表单"的一页，编辑是裸表单） | 定的是：新建走**两步**（第 1 步是上游那台厂商模板选择器，第 2 步是原版填写页；步骤机挂上游导出的 `PresetStepContext`，**0 触点**）；模板身份**建的时候**写进 `provider_pool.meta` 的 `presetId`，而 `update_entry` **根本不读它**——"编辑改不了模板"是写侧没有这条路，不是界面上不给点；编辑页顶部一句话说"模板在首次创建时确定"，没有记录的条目（收拢来的、记模板之前建的）直说没有记录，**不编一个厂商名**。编辑页顶部那条是**我们画的**，不是上游那颗 `PresetBar`（那要第 9 格，见 T-75） |
| **D-14** | **池与 agent 的关系**（人已于 2026-12-17 定） | §4.6 自己有两句话在打架：它说右栏是"与 agent 无关的池"，又说动作槽"含义随顶部的指派上下文翻转"。实现跟着后半句走了——右栏的副标题、状态句、⊕/⊖ 全按当前 agent 算；池头那颗「添加供应商」开的还是**上游的**添加对话框，写的是当前 agent 的私有 provider 行，于是添加完那张卡直接落在中栏，既不进池也不归池管 | 定的是：**右栏是池自己的视图**——不收 `appType`、不读 `pool_providers_for_app`，读的是新加的 `pool_all_assignments`（全部接线，逐行带 `projected`）；每行显示持有者，指派与收回都**显式选 agent**（「指派给 ▾」/「收回 ▾」）；编辑对话框说哪门方言也由**这条的协议**决定。池头那颗按钮改成开池自己的对话框（只入池、不指派），**不保留**"给这个 agent 单独建一个"的次级入口——人定的原则是：agent 侧那份方言 provider 是在池指派过去的基础信息之上建出来的。**中栏不变**（它本来就是 agent 的视图，那条计数条仍然 per-agent）。右栏的四态从"这个 agent 与池的关系"换成池自己的四态（空 / idle / held / attention）。代价写在这里：命令面 **13 → 14**；指派菜单第一次打开要发 N 条 `pool_decide`（N = 候选 agent，缓存到永远）；FR-12 的"动作槽一键翻转"在右栏作废、在中栏仍然成立。**指派那一格后来由 D-16 改了**（一键给当前 agent，不弹列表） |
| **D-15** | **添加 / 编辑池条目用哪个页面**（人已于 2026-12-17 定：原版整页 + 我们的提交，先 A 后 B） | D-11 / D-13 那一版是我们自造的弹窗（外壳 + 协议格 + 模板条）。人看了真机说"不够完善"，要"直接用原版的页面"。查下来原版两个页面**本来就收 `onSubmit`**（`AddProviderDialog` / `EditProviderDialog`），所以不改上游一行也能用整页 | 定的是 **A 版（0 触点）**：池头那颗开原版 `AddProviderDialog`（`appId` = 池头选的方言，默认 claude；协议由提交时的解码结果给出），提交换成我们的（`settingsConfig` → `pool_translate` 解成统一语言 → `pool_create_entry`）；编辑开原版 `EditProviderDialog`（预填 = `pool_translate` 回填的那份 + 条目自己的图标 / 备注，`isProxyTakeover` 关掉 live 读取）。**自造的那个弹窗、它的两步外壳与模板条一并删掉。**A 版留着三个洞，写在这里不藏：**(1)**「统一供应商」那一类绕过 `onSubmit`、开的是上游自己的 universal 表单，**不进池**；**(2)** 原版交出来的 payload 里**没有 `presetId`**（它只把 `presetCategory` 变成 `category`），所以 D-13 的"模板身份"在 A 版**失效**；**(3)** claude 那一页会读 live 算 `claudeLiveBase`，保存前可能走冲突流程。**B 版**（+1 格，默认关闭的 prop）封这三个洞，人定"先 A 后 B"（T-78） |
| **D-16** | **「指派」要不要弹 agent 选择列表**（人已于 2026-12-17 定：不弹，一键给左栏当前选中的 agent） | D-14 那版把指派做成了「指派给 ▾」菜单（候选逐家列、点不动的带理由）。人用下来觉得多余：指派本来就是"我在看这家 agent，给它挂上这条"，多一次选择是白问 | 定的是：**「指派」一键给左栏当前选中的 agent**，不弹列表；接不了时按钮禁用并把理由写在提示里（不把按钮藏掉），已经持有时同样禁用并说明。「收回」仍是选持有者——收回的对象常常不是当前这家。这颗按钮的对象因此是右栏**唯一**随 agent 变的东西；列表、持有者、计数仍与 agent 无关（D-14 不变）。顺带删掉 `usePoolDecisions`（菜单没了，没人用它）。**「收回」那一格后来由 D-17 改了**（同样一键给当前 agent） |
| **D-17** | **「收回」要不要弹 agent 选择列表**（人已于 2026-12-17 定：不弹，一键对左栏当前选中的 agent） | D-16 只把「指派」改成了一键，「收回」仍是「收回 ▾」菜单（只列真的持有者）。人用下来指出同一件事：agent 就是左栏当前选中的那个，多一次选择是多余的 | 定的是：**「收回」一键对左栏当前选中的 agent**，不弹列表。当前 agent 没有持有（含接线停用 `enabled = false`）时按钮禁用，提示里说「X 没有持有这条」；别的 agent 拿着时按钮同样禁用——持有者徽标仍逐家列着，不丢信息。**「指派」与「收回」两颗按钮的对象都是当前 agent**，右栏里随 agent 变的只有这两颗；列表、持有者、计数仍与 agent 无关（D-14 不变）。删掉 `UnassignMenu` 与它的 `DropdownMenu*` 引用；文案 `row.unassignFrom` 一并删掉（孤儿键），换成 `row.unassignFromCurrent` 与 `row.notHeld`。0 触点、命令面不变 |
| **D-18** | **池支不支持 Hermes**（人已于 2026-12-17 报：切到 Hermes 后「指派」点不动） | 池只登记了 claude / codex / gemini 三门方言（`decide::native_wires` 与 `codec::READABLE_APP_IDS`），其余 16 家显式 `CAPABILITY_UNKNOWN` 拒掉——Hermes 就是其中一家。人在 Hermes 页看到三行「指派」全是灰的 | 定的是：**Hermes 登记进池**（`native_wires("hermes")` = anthropic / openai_chat / openai_responses，对应 Hermes 自己的 `api_mode` 枚举 `anthropic_messages` / `chat_completions` / `codex_responses`；`bedrock_converse` 与 `gemini_native` 没有对应，继续拒）。写侧模板 `{ base_url, api_key, api_mode, models? }`（`hermes_config.rs` 的 `custom_providers[]` 条目）；读侧 `read_hermes` 让存量 Hermes 行也能被收拢。累加式应用没有"当前项"：`apply_one` 把它当 live 候选（投影完立刻 `sync_current_to_live` 到 `~/.hermes/config.yaml`），`unassign` 走上游 `remove_from_live_config` 从 live 摘掉；投影行带 `meta.liveConfigManaged = true`（上游靠这一位分「已添加 / 可添加」）。其余 15 家仍显式拒（T-57） |
| **D-19** | **池行的外观**（人已于 2026-12-17 定：加图标、去掉每个 provider 下方的文字提示） | 池行的每一行下面都挂着一句灰字：没持有者时说「还没有 agent 持有」，要经路由时说「Codex 的那一份要经本地路由器 · 接入本地路由」；行上也没有供应商图标 | 定的是：**行上画供应商图标**（复用上游 `ProviderIconBox`，用条目的 `icon` / `iconColor`，没有就退回首字母）；**去掉行下的文字提示**——「还没有 agent 持有」整句删掉（徽标照列），「要经本地路由器」那句与它那颗「接入本地路由」链接整段删掉（那条路仍可从上游的连接模式栏（直连/路由/聚合）走）。保留的只有**出错时才出现**的那一行（写被拒 / 失败的理由）与两类纠正状态（被删掉 / 从没投影过 · 重新投影），它们不是"每个 provider 都有"的提示。孤儿键 `row.noHolders` / `row.viaRouterCopy` / `row.attachRoute` 一并删掉；`poolState` 里的 `routed` 桶随之删掉。0 触点、命令面不变 |
| **D-20** | **其余 15 家左侧 agent 能不能指派 / 收回**（人已于 2026-12-18 报：切换 agent 后「指派 / 收回」又失效了，要求对任何左侧 agent 都生效） | `decide::native_wires` 只登记了 claude / codex / gemini / hermes 四家，其余 15 家全部 `CAPABILITY_UNKNOWN` 拒掉——界面于是把「指派」画成灰的（左栏一切到 Pi、Mcode、Kimi Code 就"失效"）。没有投影模板，也没有读回形状的核对 | 定的是：**19 家全部登记进判定表**（`decide::native_wires`）：claude / claude-desktop 只收 Anthropic；codex / grokbuild 只收 OpenAI Responses；gemini 只收 Gemini Native；agy 收 Gemini Native + OpenAI Chat；workbuddy / codebuddy 只收 OpenAI Chat；opencode / openclaw / pi / kimi / omp 收四种协议；hermes / mcode / dsh / copilot / zcode / qoder 收除 Gemini Native 外的三种。每家一张投影模板（形状抄上游 preset 并在单测里**逐家过一遍上游自己的校验器**：`validate_provider` / `validate_config_toml` / `parse` 等）；`override_keys` 每种模板只认它真带得动的字段（`model`）。**写 live 的出口扩成两条**：仍走 `sync_current_to_live`（切换式 + 总同步管的累加式），但上游总同步刻意跳过的 8 家（Pi / Mcode / Kimi / Dsh / Omp / Codebuddy / Copilot / Qoder）加不进那张表的 WorkBuddy，改由 `write_live_direct` **逐家调用仓库里已有的写入函数**（I-3 不变：不自己拼文件）。`project()` 的纯函数属性、指纹幂等与"19 家 × 自家协议全过上游校验"由新增单测钉住；0 触点、命令面不变 |
| **D-21** | **池行怎么表示"当前 agent 是否已指派"，以及行上还留哪些字**（人已于 2026-12-18 定：不列持有者、不要下方提示，用一个颜色标出已指派 / 未指派并随 agent 切换而变） | 行上挂着逐家持有者徽标（Codex / Hermes…）与一句常驻提示（"两个出口都还没做…"），而切换左栏 agent 时行看上去没变——看不出"这条现在是否归我看的这家" | 定的是：**行色跟着左栏当前 agent 走**——已指派给当前 agent 的行用绿色边框 + 淡绿底 + 绿圆点（`.sr-only` 里写着 `Assigned to <app>`），未指派则普通边框 + 灰圆点（`data-assigned-to-current` 供测试与读屏）；切换 agent 时这个颜色跟着变，列表与计数仍与 agent 无关（D-14）。**删掉两样**：逐家持有者徽标（`data-holder`，`data-holders` 计数保留但不再画画）与每行下方的常驻文字提示（`pool.drift.pending`）；出错时那一行与两类纠正提示照旧保留。文案新增 `row.assignedToCurrent` / `row.notAssignedToCurrent`（自有 bundle `en` / `zh`）；0 触点、命令面不变 |
| **D-22** | **收回时的两条真机缺陷**（2026-12-18 实测：Kimi 收回报错留下行；Hermes 收回把接线删了却把 live 留着） | ① Kimi 的 `config.toml` 有一条上游不变量：`default_model` 所指的那家不能被摘掉（`kimi_config::apply_provider_unchecked` 的守卫；上游自己删当前那家也吃同一句拒绝），池的收回直接撞上它——旧的 `unassign` 还把错误当 `Err` 抛给前端，界面一声不吭；② Hermes 的 `import_hermes_providers_from_live`（启动时跑）会把 live 读回的 `{name, _cc_source}` 形状写回库，与我们投影的形状差两个字段 → 指纹对不上，收回被当成"被手改过"（T-70 的假漂移）——Dsh / Codebuddy / ZCode 的列表读回也有各自的同类偏差（`apiKeyEnv`/`headers`/`id`/`limit`/无 `source`） | 定的是：**投影的形状 = 上游读回的固定点**（Hermes 补 `name` / `model` / `_cc_source`，Dsh 投影成 `displayName`/`baseURL`/`apiKeyEnv`/`headers`/`limit:{}`，Codebuddy 补 `id`，ZCode 去掉 `source` 并把模型写成 `{limit:{}}`），并用一条集成测试把 13 家累加式应用逐个走完 `assign → list → import_from_live → unassign`。**Kimi 收回**：若默认模型正归池条目，先经上游 `switch_and_commit` 把默认交给 Kimi 里另一家（官方登录优先），再 `remove_from_live_config`；**一家都没有**时如实返回 `KIMI_DEFAULT_IN_USE`（红色理由写在行下）且库与 live 一个字节不动——不伪造临时供应商，也不留"库里说没指派、Kimi 却还在用"；`remove_from_live_config` 任何失败都改成返回 `failed` 结果（`LIVE_SYNC_FAILED` + 原文）而不是沉默的 `Err`。0 触点、命令面不变 |
| **D-23** | **池要成为全部 agent 已有 provider 的去重并集**（人于 2026-12-18 报：Claude Code 页正用着的 MiniMax 没出现在池里；要求"任何一次运行时检测到所有 agent 的已有 provider 并搜集补充到池中，形成一个 provider 的去重并集"） | `codec::READABLE_APP_IDS` 只认 claude / codex / gemini / hermes 四家，其余 15 家一律 `NO_READER`；而且只有人点「收拢…」才读 `providers`，运行中从不自动补充——原版已经填过的 provider 只要不是那四家，就永远进不了池 | 定的是：**19 家全部有读取器**（各自投影模板的逆，能委托上游的委托上游：`grok_config::extract_model_config`、`copilot_config::convert_legacy_settings`、`codex_config` 三件套、`ClaudeProjection` / `GeminiProjection`；workbuddy / codebuddy 读回时剥掉 `/chat/completions` 后缀；读不出来的行仍给具体理由码）。**自动收拢**：`inventory::auto_collect` 扫全部 `providers` 可读行，身份 = `(归一化地址, 协议, Key)`；第一条建池条目，同身份的后来源行记进新表 `provider_pool_source` 并进同一条（schema v3，删条目时级联清掉映射）——**去重并集**。**每次运行都跑**：启动序列（上游 live 导入之后）跑一次 `auto_collect_on_startup`，右栏每次挂载再调一次新命令 `pool_auto_collect`（**命令面 14 → 15**）；真写之前先整库备份，幂等，无事可做时纯读零写入。手动收拢（`adopt`）共用同一份身份判据与映射。**不进并集**：官方卡、投影行、读不出的行（OAuth / 无静态 Key / `x-api-key` 形状 / Bedrock 类无地址 / 未知协议）；删掉一条池条目后，下次运行会从仍持有它的源行重新收拢回来（因为并集的定义就是"agent 已有的 provider"）。0 新触点（不扩受控触点名单，8/8 仍是那 8 个文件；`lib.rs` 里只加一行启动调用与一条命令注册）。细节见 §13.32 |
| **D-24** | **写失败的理由画在哪里**（人于 2026-12-18 报：Kimi Code 的池条目收不回来，点收回又在 provider 下方冒出红字；要求"这个文字不要显示在 provider 下，必须要显示的话则应改成弹窗"） | 原因分析：不是池的收回逻辑坏了，是 Kimi Code 的 `config.toml` 有一条上游不变量——`default_model` 指向的供应商不能被摘掉（`kimi_config::apply_provider_unchecked` 的守卫，上游自己删当前那家也吃同一句拒绝）。池的 `yield_kimi_default` 只在 Kimi 里**还有别家**（官方登录或另一家供应商）时能把默认交过去再摘；这台 dev home 的 Kimi 配置里只有池投影的这一家，交不出去 → `KIMI_DEFAULT_IN_USE`，库与 live 一个字节不动的设计不变 | 界面：`failed` / `blocked` 的 `ApplyOutcome` 不再画成池行下面的一行红字（`PoolEntryGlobalRow` 的 `[data-outcome]` 删除），改由新弹窗 `PoolOutcomeDialog`（Radix Dialog · `zIndex=alert`）展示：标题 `pool.alert.title`、上下文「条目 · agent」、理由句（仍走 `pool.reason.<code>`）、关闭按钮 `pool.alert.close`。弹窗在 `PoolRail` 里由 assign / unassign 的 `onSuccess` 依据 `state === failed | blocked` 打开；漂移与"需要看一眼"仍由行上的状态标记承担。0 新触点、命令面不变。边界不变：要真正收回最后一家，需要先在 Kimi Code 里登录官方账号或加另一家（或用池把第二条指派给 Kimi 再收回）；池不直接改写 Kimi 的 `config.toml`（I-3）。细节见 §13.33 |
| **D-25** | **累加式应用中栏的「已添加 · N / 可添加 · N」分组标题要不要留**（人于 2026-12-18 贴 MiniMax Code 页，圈出这两行要求去掉："红框里的文字没有意义了"） | 两条分组标题来自上游 `ProviderList`（`buildAdditiveSections` 生成的 `providerCard.section.added/available`），池接管右栏后它既不算池的分配状态、又占两行；而 `ProviderList.tsx` / `presentation.ts` 是上游文件，8 个受控触点已用满、不改它们 | 在自有包壳 [PoolAssignedView.tsx](../src/components/pool/PoolAssignedView.tsx) 上做：`appHas(appType, "additive")` 为真时给包层加 Tailwind arbitrary variant `[&_div:has(>h2)]:hidden [&_section>div.pt-1]:hidden`，只藏 `ProviderList` 里 `renderSectionTitle` 那一个直接含 `h2` 的容器与标题外圈留白——搜索框所在行、卡片、空态文字都不动；切换式应用（claude / codex …）不加这个 class。包层带 `data-pool-assigned-view` / `data-hide-additive-headings` 供测试钉住。0 新触点、命令面不变。测试 `PoolRail.test.tsx` 新增一条断 class 与 data 属性；真机 MiniMax Code 页两条标题消失、Kimi 卡片与右栏原样（[`screenshots/d25-no-additive-headings.png`](screenshots/d25-no-additive-headings.png)）。细节见 §13.34 |
| **D-26** | **OpenCode 页明明已指派，卡片却落在「可添加」、还顶着一条「还没有添加供应商。」的虚线框**（人于 2026-12-18 贴图："这个框不对"） | 累加式应用里 OpenCode / OpenClaw / Hermes / ZCode 的「是否已在 live 配置」不看 `providers.meta`，而是各自一条独立的 live id 查询（`ProviderList` 的 `isInConfig`：`opencodeLiveProviderIds` / `openclaw/…` / `hermes/…` / `zcode/…`，Pi / Omp 还有 `currentState`）。池的指派 / 收回 / 编辑 / 删除写完 live 文件后只失效了 `["providers", appType]`，这些 live id 缓存没失效 → 已写进 `opencode.json` 的 DeepSeek 仍被当成"未添加"（分在可添加、带 `+`），空的「已添加」分组于是画出空态虚线框 | 在自有数据层 [src/lib/query/pool.ts](../src/lib/query/pool.ts) 加 `invalidateAdditiveLiveIds`：池的四条写路径（指派 / 收回 / 编辑 / 删除）成功后，除 `["providers", …]` 外一并失效上述 live id / 默认模型 / 当前状态查询（`opencodeLiveProviderIds`、`opencodeDefaultModel`、`openclaw.liveProviderIds|defaultModel`、`hermes.liveProviderIds|modelConfig`、`zcode.liveProviderIds`、`pi|omp.currentState`）。0 新触点、命令面不变；`poolQueries.test.tsx` 新增一条断言指派与收回都失效这些 key。真机：OpenCode 页收回再指派 DeepSeek，卡片落进「已添加」（出现「移除」而非「添加」），虚线框消失（[`screenshots/d26-opencode-live-ids-refreshed.png`](screenshots/d26-opencode-live-ids-refreshed.png)）。细节见 §13.35 |
| **D-27** | **中栏上方空白过大 + 中栏 provider 顺序与右侧池不一致**（人于 2026-12-18 贴 Pi 页："中间栏的上部空白空间太大，适当减少。中间栏的 provider 排序需要以右侧 provider 池的排序为准，不要混乱"） | 两件事同源：① D-25 藏掉分组标题后，上游首行（标题抬升用的 `flex min-h-8` 空壳行）还在，外加 `pt-4` + `space-y-4` 留下一大块空白；② 上游 `ProviderList` 按 `sortIndex → createdAt → name` 排，池投影行没有独占 `sortIndex`、`createdAt` 又是各自入池时间，而右栏顺序是 `pool_list_entries`（`sort_index` 在前，其余按名字）——同一组指派行两边顺序对不上 | ① 自有包壳 `PoolAssignedView` 在累加式应用上再藏一条 `[&_div.min-h-8:not(:has(input))]:hidden`：没有搜索框时把那把空壳首行整行藏掉（搜索打开时行里有 `input`，`:not(:has(input))` 不命中，搜索框照常出现）。② 新增自有 hook [usePoolOrderedProviders.ts](../src/components/pool/usePoolOrderedProviders.ts)，在 `App.tsx` 把 `providers` 交给 `ProviderList` 之前按 `pool_list_entries` 的顺序重排并给每行一份临时 `sortIndex`（池条目 0..k-1 在前，本地行保持原相对顺序跟在后面）——`ProviderList` 自己的排序因此产出池的顺序；只动内存展示顺序，不写库、不增删行。`poolQueries.test.tsx` 新增 hook 用例（顺序 + 临时 `sortIndex`）；真机 Pi 页：空白减半、DeepSeek 在 Demo Vendor 之前（与右栏一致，[`screenshots/d27-middle-order-spacing.png`](screenshots/d27-middle-order-spacing.png)）。`App.tsx` 是已用满的 8 个受控触点之一（不新增文件）、命令面不变。细节见 §13.36 |

**当前假设（若与后续事实冲突，按本文变更控制更新）**

1. v1 不做 keyring，沿用明文 SQLite —— 与上游现状一致
2. `AppSpec` 现有四个能力位足以驱动全部判定，无需新增字段 —— 若需新增，枚举末尾追加并保持 I-8
3. `providers` 表结构与 `sync_current_to_live` 签名在开发期内不发生破坏性变更 —— R-1 监控
4. 分发路线未定期间，P0–P2 仍可推进（纯代码，不依赖签名）

**English**

D-1 Apple Developer ($99/yr) for macOS signing and notarization — **blocks M3**; decides whether the product serves developers or general users; M3 does not start while open. D-2 Windows code-signing certificate — its value rests on upstream being unsigned, which is **unverified**; the test is `Get-AuthenticodeSignature` returning `Valid` on a released binary (a Tauri updater `.sig` is not Authenticode); open. D-3 product name — determines `identifier`, deep-link scheme, UI copy, domain; must be settled before M4. D-4 / T-1 whether export, WebDAV, S3 and backup paths redact keys today — sets FR-9's scope and T-42's size; **resolved by T-03**: all four carry plaintext keys, only export can safely redact (§4.7).
D-10 what language the projected card speaks in the middle column — decided 2026-12-16: pool language. The `Delete` item becomes "收回/unassign" (routed to `pool_unassign`, credential stays in the pool); "cannot delete the one in use" stays upstream's job (frontend disables, backend refuses via `is_referenced` — verified, unchanged); the card's `编辑` keeps upstream semantics on purpose, because taking that away would remove the only entry to §4.3's "keep the hand edit on the agent side" exit. Cost: one new controlled touch (§4.1 item 9), NFR-1 ≤7 → ≤8. D-11 add/edit UI for pool entries — decided: reuse upstream's form, do not invent one. Both the rail's add and edit now mount `forms/ProviderForm` (every prop injectable) inside our own dialog shell; our hand-rolled five-field form is deleted as the "looks similar but does less" button our own comment forbids. Zero controlled touches; two known costs stated up front: the form reads live config for conflict hints (bypassed via `isProxyTakeover`), and fields the pool cannot carry come back as the codec's existing `lost[]`. Command surface grows 12 → 13 for `pool_translate` (pool entry ⇄ one agent's dialect).

Standing assumptions (update via §10 if facts conflict): v1 keeps plaintext SQLite with no keyring, matching upstream's status quo; the four existing `AppSpec` bits are sufficient to drive every decision, and any new bit is appended at the enum's end keeping I-8 green; the `providers` schema and the `sync_current_to_live` signature will not break during development (watched as R-1); and P0–P2 can proceed regardless of the distribution decision, being pure code with no signing dependency.

---

## 12. 附录：Verification 命令与术语 / Appendix: commands & glossary

**中文**

### 验证命令（均为本仓库真实存在的脚本）

```bash
# Rust
cargo check --manifest-path src-tauri/Cargo.toml
cargo test  --manifest-path src-tauri/Cargo.toml

# 前端（package.json scripts）
pnpm typecheck        # tsc --noEmit
pnpm test:unit        # vitest run
pnpm test:unit:watch
pnpm knip             # 死代码/未用依赖
pnpm format:check     # prettier --check

# 不变量守卫（判断逻辑只有一份，CI 与本仓库的测试跑同一份）
node scripts/downstream-guards.mjs   # I-4 + I-5 + NFR-1 触点预算 + §13.8 横幅规则；拿不到基线则 exit 2
```

> **这里原来写的是两条裸 `git diff --quiet`，其中一条指向不存在的路径**：`src-tauri/src/database/schema.rs`
> 在本仓库没有这个文件——版本梯在 [mod.rs:61](../src-tauri/src/database/mod.rs#L61)（`pub(crate) const SCHEMA_VERSION: i32 = 31;`）。
> `git diff --quiet -- <不存在的路径>` 永远返回 0，于是那条"守卫"永远绿。这正是 §13.8 说的病，
> 只不过这次中的是我们自己的文档。现在统一走脚本，且**基线取不到时非零退出**，不许静默放过。

```bash
# 追溯与状态陈述（A-7）
# 注意：分支名与目录名同名，必须用 .. 形式，否则 git 报 ambiguous argument
git log main..downstream --oneline
git diff main..downstream --stat
git status --porcelain
```

### 术语

| 术语 | 含义 |
| ------------------- | ------------------------------------------------------------------- |
| Pool / 池条目 | 与 agent 无关的一份供应商凭据记录（`provider_pool` 行） |
| 指派 / assignment | 池条目与某个 `app_id` 的关系（`provider_assignment` 行） |
| 投影 / projection | 由 pool + assignment 生成 `providers` 行的纯函数过程 |
| 扇出 / blast radius | 一个池条目当前影响的 agent 集合 |
| 漂移 / DRIFT | 投影行被手工改动、指纹不再相符的状态 |
| 受控触点 | 我们允许改动上游文件的极少数位置 |
| 线 A / 线 B | 可回上游的地基 / 下游专属的产品层（PLAN §10） |
| 理由码 | 置灰某个指派时返回的稳定枚举（如 `PROTOCOL_UNSUPPORTED_NO_ROUTER`） |

**English**

Verification commands are the real scripts in this repo: `cargo check` / `cargo test` against `src-tauri/Cargo.toml`; `pnpm typecheck`, `pnpm test:unit`, `pnpm test:unit:watch`, `pnpm knip`, `pnpm format:check` from package.json; two invariant guards using `git diff --quiet` against `src/i18n/locales` (I-5) and `src-tauri/src/database/schema.rs` (I-4); and the traceability trio `git log main..downstream --oneline`, `git diff main..downstream --stat`, `git status --porcelain` — the last is how A-7 is enforced, since state claims are verified against the repo, not against narration.

Glossary: **Pool entry** — a vendor credential record independent of any agent (`provider_pool` row). **Assignment** — the relation between a pool entry and one `app_id`. **Projection** — the pure function turning pool + assignment into `providers` rows. **Blast radius** — the set of agents a pool entry currently affects. **DRIFT** — a projected row whose fingerprint no longer matches because it was hand-edited. **Controlled touch** — one of the very few upstream files we are allowed to modify. **Line A / Line B** — upstreamable foundation vs downstream-only product layer (PLAN §10). **Reason code** — the stable enum returned when an assignment is greyed out (e.g. `PROTOCOL_UNSUPPORTED_NO_ROUTER`).

---

## 13. 实现回写（M1/M2 后端落地后） / Implementation write-back

本节是代码落地后对本文件的**纠偏**：下面每一条都是"代码已经是那样了，而本文其余部分还没跟上"。§4 各节只留指路句，规矩以本节为准（§10 变更控制的口径：规格落后于实现时，改规格并留痕，不悄悄改）。

### 13.1 逐 agent 报告从四态补成六态

§4.10(2) 与 §4.5 的四态只覆盖"**写出去之后**"的结局。判定表在**写之前**就会拒两类：`Routed`（协议不匹配、要经本地路由器）与 `Blocked`（官方卡 / 没有路由器 / 能力未登记）。把它们塞进 `SkippedDrift` 是撒谎 —— 那个状态的意思专指"没有覆盖你，因为你的手改更值钱"，而那两种情形一个字节都没碰过。

- 现在是 `appliedLive / waitsUntilSwitch / skippedDrift / needsRouter / blocked / failed`（Rust `ApplyState`，serde camelCase），如实镜像 `decide::Outcome` 的三岔 + 三种写侧结局。
- 每条非成功结局同时带 `reason`（机器码：`Reason::code()` 或 `service::reason::*`）与 `detail`（人读兜底文本，语言不保证跟随 UI 语言）。**界面渲染 `reason`，永远不翻译 `detail`** —— 这条补齐 §4.6 的"理由码 + i18n key"要求。
- **待做的界面活**：§4.6 的扇出条 `⌁2 ◌1 ⚠1 ✗1` 要补两格。符号集合上限十二个（§4.6），仍在预算内；新字形进 §10 流程，且必须先过"本机有没有这个字形"的实测（§4.6 那次 `⏻`/`⭘` 量出来没有）。

### 13.2 `AppError::PoolStillAssigned` → 前缀码

`AppError` 定义在上游 `error.rs`，而 NFR-1 的五个受控触点已用满。落地成 `dao::STILL_ASSIGNED_CODE = "POOL_STILL_ASSIGNED"`：`delete_entry` 在 `unassign_all=false` 且仍被指派时返回以它开头的文本并带名单（`POOL_STILL_ASSIGNED: claude, codex`）。**前端按前缀分支，不自己数名字**。这是对 §4.5 那行签名的唯一偏离。

### 13.3 "一次编辑扇出到每个持有者"今天有一个上限，原因在协议登记表

`native_wires()` 今天只登记三个 agent，三者原生协议互不相同（claude=anthropic / codex=openai_responses / gemini=gemini_native），而一条池条目只有一个 `wire` 字段。**所以一条条目今天最多只有一个 agent 能直连**；多持有者扇出必然要等 T-25 的路由投影。测试 `no_wire_is_direct_for_two_registered_agents_today` 钉住这个登记表形状，将来登记宽一次它就会红。

这不改需求，改的是"什么时候能真的演示 AC-11.1 的多 agent 扇出"：**T-25（路由投影）从"增强"升为 AC-11.1 多 agent 场景的前置条件**。里程碑层面 M2 的出口判据里凡是写着"多个 agent 同时收到"的，实现证据只能是"一个直连 + 其余显式 `needsRouter`"。

> 后补（§13.12）：T-25 读到底之后，这一句还要再收紧一次——"其余显式 `needsRouter`"只对**路由器转得动**的那几格成立。gemini 那一格转不动，今天报的是 `blocked` + `ROUTER_CANNOT_CONVERT`。

### 13.4 `is_current` 不能读 `db.get_current_provider()`

那是 `read_cache` 的 `get_or_load`（[providers.rs:336](../src-tauri/src/database/dao/providers.rs)），值可能来自本次保存之前，而缓存失效时机由上游掌握、不是我们能假设的。改为直接读刚写那一行的 `is_current` 列（`service::row_is_current`；那一列本来就是行属性，上游的 `set_current_provider` 就是 UPDATE 它）。这条对所有"我刚写完再读一次"的代码都成立，值得进 §9 风险登记册将来复查。

### 13.5 建表不在启动路径上

§4.8 原写"首次启动建表（关闭状态）"。实现改成**第一次真正调用 `pool_*` 写命令时** `schema::ensure`（幂等，只碰我们两张表 + 一个带前缀的 settings 键）。可见效果相同，但把"这条分支改动了用户的 `~/.cc-switch/cc-switch.db`"推迟到右栏真的可用为止 —— 在右栏画出来之前，本分支对那个库零写入。回滚口径不变（关开关 + 删两张表）。

### 13.6 命令面：设计 14 条 + 存量收拢 3 条，落地 12 条（原 14，D-9 删 2）

已落地（**15 条**：12 条 + `pool_translate`（D-11）+ `pool_all_assignments`（D-14）+ `pool_auto_collect`（D-23），`lib.rs` 里逐条注册；后文那句 12 条是 D-9 当时的历史快照）；2026-12-16 之前是 14 条，`pool_status` 与 `pool_set_enabled` 随总开关删除，见 §11 D-9 与 §13.21）：`pool_list_entries / pool_entry_holders / pool_providers_for_app / pool_create_entry / pool_update_entry / pool_delete_entry / pool_assign / pool_unassign / pool_decide` + 存量收拢那三条 `pool_inventory / pool_scan_providers / pool_adopt_providers`（§4.11 / §4.13；`pool_inventory` 是唯一不写任何字节的读命令，`pool_adopt_providers` 有写前备份）。守卫 `tests/lib/registeredCommands.test.ts` 双向盯着：注册了没人调算缺陷，调了没注册也算。

`pool_decide(app_type, wire)` 取代 §4.5 里"按 `pool_id` 问判定"的写法：判定是纯函数，参数给协议串而不是库里的条目，于是**还没入库的新条目也能先问"这家能不能给 Codex 用"**，而且 kill switch 关闭、我们自己的表还没建时它照样能用。返回 `{outcome, canAssign, reasonCode, i18nKey}`，前端因此完全不需要知道 `Wire` 与 `AppSpec` 的存在。

未落地（照 §4.5 原样待做，不算偏差）：`pool_retry_apply`（§4.10(4) 的逐 agent 重试）、`pool_detect_duplicates`、`pool_consolidate`（PLAN §4 的独立 opt-in 合并向导）。

### 13.7 验证与工具链（A-7：状态陈述对齐仓库，不复述过程）

> 逐日进度快照（今天做到哪、明确没做什么、需要人决定什么）在 [PROGRESS.md](PROGRESS.md)；本节只留**会被当作事实引用的验证结果**，不叙述过程。

- `cargo test --lib downstream::` → **67 passed / 0 failed**
- 全量 `cargo test --lib` → **5658 passed / 2 failed**：两个失败是本机 Windows 符号链接特权缺失（os error 1314，`codex_config::tests::resolve_catalog_rejects_symlink_escaping_config_dir`、`services::session_usage_grokbuild::tests::symlink_cycle_does_not_cause_stack_overflow`），单跑同样失败，与本分支无关
- `cargo clippy --lib --tests` → `src/downstream` **零告警**；`cargo fmt --check` 干净
- 前端**数据层**（`src/types/pool.ts` + `src/lib/api/pool.ts` + `src/lib/query/pool.ts`，17 个测试）已落地；`pnpm typecheck` / `pnpm knip` / `pnpm format:check` 干净，全量 `pnpm test:unit` → **5325 passed / 8 failed**，其中 7 条是我们自己的 README 横幅撞了 `readmeParity`（已修，修后该文件 39/39），1 条 `IconPicker` 在全量并发下抖、单跑绿（§13.8）
- 本节早先写过"前端一行未动，pnpm 门禁未跑"——那句按 §10 口径留痕更正：跑全量之后才暴露出 §13.8 那两条红
- 工具链：这台开发机原本没有 Rust。已在用户目录装 rustup / rustc（`%USERPROFILE%\.cargo\bin`，`--no-modify-path`，PATH 未改），所以以上都是**本地结果**：M0 的自有 CI 守卫 workflow 还没写，"CI 也绿"这句话现在还不能说

一条硬规矩（§13.20 踩过才知道）：**"验证过 Rust"这一步必须包含一次不带 `--tests` 的编译**（`cargo check --lib` 或 `cargo clippy --lib`）。`--all-targets` / `--lib`（测试）都开着 `cfg(test)`，看不见 `#[cfg(test)]` 门后面的符号，也看不见只有生产构建才会报的错。自有 workflow 的 backend job 已经加了那一步。

### 13.8 上游两条"调用点"守卫红在我们自己的提交上

这两条都不是实现 bug，而是**上游把"注册了却没人用"当缺陷**，它们各自拦住了一类我们会犯的错：

1. `tests/lib/registeredCommands.test.ts`（node-unisolated）扫 `src/**` 里传给 `invoke()` 的字面量，要求**每条注册过的命令都有前端够得着的调用点**。`06b9391d1` 只注册 11 条 `pool_*` 就收工，这条守卫全红。修法不是放宽守卫，而是补上 `src/lib/api/pool.ts` + `src/lib/query/pool.ts` + `src/types/pool.ts`（纯加性新文件，**不花受控触点**）。习惯由此定下：**注册命令与提供调用点是同一件事的两半，一批交**。
2. `tests/config/readmeParity.test.ts` 把八份 README 里每一个 `href="…"` / `src="…"` 按出现顺序逐个比对（`htmlLinks()`）。`ccd43e10c` 只给英文版顶部横幅加了一张 `<img src="…">`，其余七份各少一项 → 七条断言红。修法：横幅里的图改用 **Markdown 图片语法**（`![…](…)`），不产生 `src="…"`；横幅里也不写其它内联 HTML。这条已写进 [§4.1 第 4 条](#4-架构--architecture)，合并时照做。

共性：两条都**只在跑全量 `pnpm test:unit` 时才红**。所以 §13.7 的"没跑门禁等于没验证"不是套话——本分支两次红都是先提交、后跑全量才发现的。M0 的自有 workflow 必须把**全量** `pnpm test:unit`（不是只跑我们自己的文件）列成必过项。

### 13.9 T-02 落地：守卫只有一份实现，测试与 CI 跑同一份

三个新文件，全是加性，**没花受控触点**：

| 文件 | 职责 |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `scripts/downstream-guards.mjs` | 判断逻辑：NFR-1 触点预算（含"没登记的上游文件"）、I-5、I-4（两条形式）、§13.8 横幅规则、I-6 占比。纯函数与取 git 数据分开 |
| `tests/config/downstreamGuards.test.ts` | 28 条，喂合成输入证明"该红的会红"；另解析 workflow YAML，保证脚本不会被悄悄摘掉 |
| `.github/workflows/downstream-guards.yml` | 三个 job：不变量守卫 / 前端全量门禁 / 后端 nextest |

四条值得写下来的决定：

1. **只有一份实现**。测试 `import` 的就是 CI 执行的脚本，不是平行复刻——抄上游 `tests/config/ciWorkflow.test.ts`（它解析 `ci.yml` 后执行 workflow 里的脚本）。测试文件因为仓库 `tsconfig.json` 未开 `allowJs` 而对那份 JS 用本地 interface + `@ts-expect-error`（这条抑制会在上游开了 `allowJs` 时自己报警）；改 `tsconfig.json` 或 `knip.json` 都是动上游文件，为一条守卫脚本花掉 5 个触点之一不值。
2. **拿不到基线就 exit 2，不静默跳过**。§12 里原来那条 `git diff --quiet -- src-tauri/src/database/schema.rs` 指着一个**不存在的文件**，永远返回 0——一条永远绿的守卫比没有守卫更糟，因为它把"没人检查"伪装成"检查过了"。基线候选也刻意**不含 `origin/downstream`**：它的 merge-base 就是自己，只能看到最近几个提交，会把触点预算算少。
3. **I-4 有两种形式，都要**。硬的：`src-tauri/src/database/mod.rs` 整份不许出现在 diff 里（我们只需要读 `SCHEMA_VERSION`；原先 `pool_status` 会把它报给前端做诊断，那条命令随开关删了，硬规则本身不变）。软的：上游侧任何增删行出现 `SCHEMA_VERSION` / `user_version` 即红；**我们自己的目录跳过**——第一版没跳过，把 `downstream/schema.rs` 里"不占上游梯子"的注释和那条证明上游没被动过的断言测试也算成违规，一次误报 7 条。
4. **I-6 现在就能量**，不等 M1 出口那天临时想办法：脚本按新增行算自有占比。今天实测（基线 `upstream/main`，merge-base `f89bd58e6`）：改动 23 个文件 = 自有 21 + 触点 2（`README.md`、`src-tauri/src/lib.rs`）；新增行自有 6769、上游 29，**自有占比 99.6%**，门槛 ≥90%。

### 13.10 M1 出口四项凑齐：把证据搬到磁盘上

§9 给 M1 定的出口是四条（[§9.4 里程碑出口条件](#9-里程碑--任务分解-milestones--tasks)）。逐条对上今天的结果：

| M1 出口项 | 落在哪儿 | 结果 |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------- |
| `project()` 的 I-2 属性测试 | `project.rs` 的 `projecting_is_pure_idempotent_and_survives_hazardous_input`（3 个直连配对 × 3 个名字 × 3 个地址 × 3 份覆盖项 = **81 组**） | 绿 |
| 临时 HOME 集成测试（NFR-7） | 新文件 [`src-tauri/src/downstream/integration_tests.rs`](../src-tauri/src/downstream/integration_tests.rs) 四条 | 绿 |
| NFR-1 首次核算（≥90%） | `node scripts/downstream-guards.mjs` | **99.6%** |
| I-5 守卫绿 | 同一脚本 + `tests/config/downstreamGuards.test.ts` | 绿 |

三条值得写下来的决定：

1. **集成测试测的是单元测试证不了的那一层**。此前 71 条测试全在内存里，能证明 L1（`providers` 表里的行长什么样），证明不了"用户打开配置文件看见的那份变了"（AC-11.1 的 L2）与"删条目不碰任何生效文件"（I-7）。现在四条读磁盘：**投影出来的 claude 行经唯一被批准的写入路径，真的落成一个合法的 `~/.claude/settings.json`**（新地址与 Key 都在里面），而 codex 的 `config.toml` 里只有它自己那条的地址——这条端到端的事实以前只是推断。另外三条：手改的副本不被覆盖且生效文件跟着手改走、删条目后两份生效文件**字节相等**、装好没开开关时库里根本没有我们两张表（§13.5 的懒建表）。
2. **不为此加依赖**。属性测试本应上 `proptest`，但那是动 `Cargo.toml`（上游文件），而 5 个受控触点已用尽——改成固定输入集穷举（81 组），覆盖不如随机生成，但不引入合并面，扩空间只需往三个数组里加一行。同理测试里 `#[serial]` 用的是仓库已有的 `serial_test`，HOME 隔离用的是上游自己的 `test_support::TempUserHome`（同时改 `HOME`/`USERPROFILE`/`CC_SWITCH_TEST_HOME`），不另造一套。
3. **测试不许碰到真用户目录**。每条测试开头都断言 `config::get_home_dir() == 临时目录`——隔离一旦失效，先红在这里。跑测试前把真实的 `~/.claude/settings.json` 与 `~/.codex/config.toml` 各算一次哈希、跑完再算：**一字未动**，`~/.cc-switch/cc-switch.db` 本体哈希也未变。（跑动期间看到 `cc-switch.db-wal` 时间戳在变，对照过：那是本机开着的 `cc-switch.exe` 在写，与测试无关——一条什么都不碰的测试跑完它照样在变。）

M1 之外没做到的，别混进来读：**M0 还差 T-03**（同步/导出路径的脱敏核实），自有 workflow 也仍没真跑过一次（§13.9）；**M2 的 AC-11.1 多 agent 场景仍卡在 T-25**（§13.3），T-25 读到底之后剩下的那一半叫 **T-25b**（§13.12）。`decide()` 的理由码今天有**五个**：原来四个，加 §13.12 补的 `ROUTER_CANNOT_CONVERT`——别按 §9 的旧措辞数，也别再按 §4.4 那张表以为"有路由器就等于 Routed"。

### 13.11 前端全量的"抖动"：是排程问题，不是测试不稳定

先给结论：**默认排程下红的那 9~11 条，没有一条是断言判错**。同一文件在全量里红、单独跑绿，报的是

```
TestingLibraryElementError: Unable to find role="button" and name "Relay A"
```

这是 `findBy*` 那 **1 秒默认预算**到点的样子（不是 `Test timed out`，所以看上去像"找不到元素"）。那些测试先把数据塞进 MSW 的假后端，再等 React 把列表画出来——16 核机器上默认起 15 个 fork，每个都在装 jsdom + React + MSW，这个来回就排到 1 秒以外。**"抖动"这个词在这儿不准确：不成立的是测试的超时假设，而触发它的是我们自己选的并发度。**

同一份代码、同一台机器（16 核 / 64 GB）实测：

| 排程 | 结果 | 用时 |
| --------------------------------- | ---------------------------------------------------------------------------------------- | ---------------------- |
| 默认（≈15 fork） | 5361 条中 **11 红**（`IconPicker`、`integration/App`、`AppsPage.*`、`PiProviderForm.*`） | 197s |
| `--minWorkers=1 --maxWorkers=6` | 0 红 | 242s |
| `--minWorkers=1 --maxWorkers=50%` | **0 红 / 5361**，两跑复现 | **194s（不比默认慢）** |

三条决定与它们的边界：

1. **自有 job 用 `--minWorkers=1 --maxWorkers=50%`；不加 `--retry`、不跳测试、不改快照**。这是排程选择而不是掩盖：每一条测试照样跑、跑一次、红了照红。用 `50%` 而不是写死数字，是因为 GitHub runner 只有 4 核——写死 6 在那边反而超订。守卫测试里加了一条断言盯着这个 flag（别被后来人当"多余的参数"优化掉），也盯着不许出现 `--retry` 与 `if: failure()` 那类续命步骤。§13.9 里那个"信息性重跑"步骤随此删除——它是在还不知道病因时的临时办法。
2. **两个 flag 必须成对**。只给 `--maxWorkers` 会让 vitest 2.1 一个测试都不跑：tinypool 抛 `RangeError: options.minThreads and maxThreads must not conflict`，摘要打 `Test Files  no tests`，退出码仍是 1。单记一笔，因为报表面包的是"没测试"而不是"参数错"，谁试谁中。
3. **不改 `vitest.workspace.ts` / `vitest.config.ts`**：那是上游文件，5 个受控触点已用尽（NFR-1）。在**我们自己的** workflow 里传 flag 拿到同样结果，成本为零、合并面也为零。

同一件事在后端也有一份，读 `cargo test --lib` 的人要知道：今天全量并发下 10 红里 **8 条是 `proxy::server`**——那些测试自己起一个本地监听再连回去，满载时 `ConnectionRefused`；`--test-threads=1` 单跑 14/14 全绿。自有 workflow 的后端 job 用 nextest（逐测试进程 + `--profile ci` 的超时与重试预算），本来就不长这样，所以这里不改命令、只把"本地这条命令的红怎么读"写下来。本机没装 nextest（装它算一次全局改动，A-10 归人决定），所以 §3 那行给的是 `cargo test` 的数，不是 CI 的数。

没做的两件事，记在这里而不是忘掉：**没去把上游那些测试的 `findBy` 超时调大**（同样要动上游文件），也**没给上游提 PR**。这件事值得提——上游 CI 在 16 核 self-hosted runner 上大概率同样中招；但以 fork 的名义去开这个 PR 是人的决定（涉及"我们想以什么姿态出现在上游面前"），我不自己开。

### 13.12 路由器的真相（T-25 读出来的）

动手之前，本文对 T-25 的设想是"写 `proxy_config` 行，把一个条目投给第二个 agent"。**读码结果：`proxy_config` 不是路由表。** 它是每个 app 一行的代理开关加超时/熔断参数（[schema.rs:179-192](../src-tauri/src/database/schema.rs#L179-L192)，`app_type` 只允许 5 个取值）。真正的路由指针在**设备本地** `live-state.json`：`ModeState { mode, proxy_route, … }`（[mode/state.rs:74](../src-tauri/src/mode/state.rs#L74)），由 `mode::controller` 用写前意图 + 崩溃前滚维护（[mode/operation.rs:1](../src-tauri/src/mode/operation.rs#L1) 那段模块注释把恢复规则写全了）。请求期路由器按 `routing_providers(db, app, …)`（[mode/current.rs:77](../src-tauri/src/mode/current.rs#L77)）拿"这个 app 的当前那一行 + 故障转移队列"——**那一行存的是真上游，客户端文件里存的是 `http://127.0.0.1:15721`**。

三条后果，都不是我们原来写的样子：

**1. I-3 要被限定，不是被推翻。** "生效文件只有 `sync_current_to_live` 一个出口"在直连模式成立。某个 app 处于路由模式时，它的生效文件归 `mode::controller` 写，内容是本地代理地址；我们不写，也不该指望 `sync_current_to_live` 去写。漂移检测照样能读文件比对指纹（那是读），但"写完 L1 立刻读文件断言已生效"这类集成断言在那个模式下不成立。这条限定已写进 [downstream/mod.rs](../src-tauri/src/downstream/mod.rs) 的模块注释，免得后来人按无限定的版本写测试。

**2. `route_mode == true` 不等于"这一对协议转得动"。** 三个已登记 agent 的路由位全是 `true`（[app_config.rs:372-405](../src-tauri/src/app_config.rs#L372-L405)），可 `GeminiAdapter` 根本没实现 `transform_request`，用的是 trait 里那个恒等默认值（[providers/adapter.rs:48-50](../src-tauri/src/proxy/providers/adapter.rs#L48-L50) + [providers/gemini.rs:127](../src-tauri/src/proxy/providers/gemini.rs#L127)）——只透传；codex 侧的枚举 `CodexUpstreamFormat` 只有三个值、没有 Gemini 那一格（[forwarder.rs:77-81](../src-tauri/src/proxy/forwarder.rs#L77-L81)）。**判定表原来那行"`route_mode == true` → Routed"是在许诺一件永远不会发生的事**：右栏会对 gemini 画"等路由器"，那个路由器永远不来。新增的 [downstream/router.rs](../src-tauri/src/downstream/router.rs) 把这一问补进判定，第五个理由码 `ROUTER_CANNOT_CONVERT` 与 `PROTOCOL_UNSUPPORTED_NO_ROUTER` 分开，因为界面的引导动作完全不同（"这个 agent 没开路由" vs "开了也不会好"）。登记表如下，每格都指到上游实现里已经存在的分支——**这层不复制上游的判断**，测试 `upstream_own_predicate_agrees_on_the_codex_anthropic_pair` 直接拿上游谓词复核我们登记的那一条，上游改触发条件就会红：

| agent（客户端协议） | 路由器还能替它接 | 证据 |
| ------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| claude（anthropic） | openai_chat · openai_responses · gemini_native | `get_claude_api_format`（[providers/claude.rs:36](../src-tauri/src/proxy/providers/claude.rs#L36)）；四个串写死在 [upstream_stream_mode.rs:71-79](../src-tauri/src/proxy/upstream_stream_mode.rs#L71-L79) |
| codex（openai_responses） | anthropic · openai_chat | `CodexUpstreamFormat` 三值；anthropic 那条由 `meta.apiFormat` 触发（[providers/codex.rs:168](../src-tauri/src/proxy/providers/codex.rs#L168)、[:198](../src-tauri/src/proxy/providers/codex.rs#L198)） |
| gemini（gemini_native） | —— | 没有转换器：`GeminiAdapter` 用 trait 的恒等默认 `transform_request` |

顺带两条读码事实：`meta.apiFormat` 在 [provider.rs:644](../src-tauri/src/provider.rs#L644) 的注释写着"仅 Claude 供应商使用"，但 codex 路径确实也读它（还额外读 `settings_config.apiFormat` 和 codex `config` 里的 `wire_api`）——**注释是旧的，以代码为准**；`grokbuild` 在代理侧与 codex 同一条转换路径（[forwarder.rs:1564](../src-tauri/src/proxy/forwarder.rs#L1564)、[:1864](../src-tauri/src/proxy/forwarder.rs#L1864)），但它没在 `native_wires()` 登记，判定仍停在 `CAPABILITY_UNKNOWN`——登记它之前要先核实它的写入语义，那是 §4.3 说的最大风险点，不因为"代理侧顺手"就并进来。

**3. "接管一个 agent"这一步今天不做，因为它是一种不同性质的权力。** 上游把两件事分开了：`set_route()` 在直连模式下**只记一笔**（`RouteSwitchKind::Remembered`、`client_config_changed: false`，[controller.rs:1307-1334](../src-tauri/src/mode/controller.rs#L1307-L1334)），不碰任何客户端文件；把 app 推进代理模式是另一个显式动作 `enter_with_route()`（[controller.rs:842](../src-tauri/src/mode/controller.rs#L842)）。这个分界正好给出我们要的那道门：**池可以准备好行、可以记下路由，但把用户的 agent 接到本地代理、让它的流量经过一个 HTTP 服务，必须是用户点的一下**。理由与"中心列不许有删除标记"同源——路由指针上还挂着用户自己选的故障转移队列，池不能悄悄拿走它。

于是 AC-11.1 的多 agent 扇出还差 **T-25b**，但形状已经读到底了，不是猜：

1. 给目标 agent 写一条**描述真上游**的 `providers` 行——形状仍用 `project.rs` 那三个模板，另加 `meta.apiFormat = entry.wire.as_str()`（词表与 `Wire::as_str` 四个串一致，有测试钉住）；
2. `mode::controller::set_route(state, app, row_id)` 记下路由。直连模式下它零文件副作用，所以这一步能用一条"两份生效文件字节相等"的集成测试钉死（我们已经有那种断言，照抄即可）；
3. 界面上一个显式动作"接到本地路由"，它才调 `enter_with_route()`，而且必须先说清：这一步会换掉用户自己选的路由指针。

判定层今天已经把前半段说清楚了：`needsRouter` + `PROTOCOL_VIA_ROUTER` 是"转得动，等接管"；`blocked` + `ROUTER_CANNOT_CONVERT` 是"转不了，别等"。

还没做到的，说清楚：**workflow 本身一次也没跑过**（这批提交未推送，本机也没有 `act`）。T-02 的验收"故意改一个 locale 文件 → CI 红"目前是**在本地由测试证明的**——它把 `src/i18n/locales/zh.json` 喂进 CI 要调的那个函数并断言出红。真正红一次 Actions，要等推送之后。前端全量的抖动已由 [§13.11](#1311-前端全量的抖动是排程问题不是测试不稳定) 那对 `--minWorkers/--maxWorkers` 治住，原先那个 `if: failure()` 的信息性重跑步骤随之删掉了（它只多打一行证据，不洗绿，也不该留成"红一次也算过"的口子）。

### 13.13 挂上去才知道的：一个 import 语句就是应用启动图的一次改动（T-30..T-35 落地）

右栏组件写完、在 `App.tsx` 挂上，全量前端从 0 红变成 15 红。三条都不是组件自己的断言在闹，而是**"我们动了 App 的静态 import 图"这件事的账单**。逐条查下来，形状值得单独记，因为每一条都可以静悄悄地上线：

**1. `import i18n from "@/i18n"` 会把应用的启动链拽进组件树。** 上游 `src/App.tsx` 里**没有**一条静态 import 指向 `src/i18n/index.ts`——语言包加载由别处发起（`tests/setupTests.ts` 用一个**空资源**把全局单例 init 掉，于是不去加载的测试看到的正是键名本身）。我们的自有 bundle 最初写的是 `import i18n from "@/i18n"`，而组件挂在 `App.tsx` 上，这条 import 于是把"应用自己的 i18n init + 拉语言包"整条链挂到了 App 的静态图上：`tests/integration/App.test.tsx` 里 13 条断言依赖"那时还没加载完"，加载提前之后它们从 `nav.usage` 变成 `Usage`，全红。**改成 `import i18n from "i18next"` 就干净了**——同一个单例对象，却不去改那张图。这条不是风格问题：`@/i18n` 那个模块的副作用是"启动应用的语言加载"，谁 import 谁就替全应用提前按下了按钮。修法带一枚钉子：`tests/components/pool/poolBundle.test.ts` 里一条用例直接读我们 bundle 的源码，断言它不出现 `from "@/i18n"`。

**2. 挂在这个组件上的东西必须等 `initialized`。** 顺带修掉的第二个真问题：在 `init()` 之前 `addResourceBundle` 会让 `hasLoadedNamespace("translation")` 提前为真，react-i18next 就把"语言包还没拉完"当成已就绪渲染出来。真实启动时我们多半排在应用 init 之前（`main.tsx` 先 import 组件树），所以 `registerPoolBundle()` 现在挂到 `i18n.on("initialized")` 上等一次。外挂 bundle 不该改应用的加载语义。

**3. 界面上每一次查询，测试假后端都要有一条 handler。** `tests/setupTests.ts` 把"没有 handler 的 Tauri 命令"直接判失败（这是条好守卫——组件悄悄走错误分支比报错更糟）。右栏在每个 agent 页都读 `pool_status`，于是 24 条 App 集成用例一起红。修法是把 11 条 `pool_*` 的**惰性默认答案**加进 `tests/msw/handlers.ts`：状态=未启用、列表=空——正好是真实安装在"没人开过这个功能"时的样子，所以已有断言看见的界面与昨天一致（AC-10.1 在测试里也被顺手复用了）。

**4. 上游那条"每个字面 `t()` 键都要在 en.json 里"的检查不认识自有 bundle**，于是右栏的 38 个键被报成缺文案。这条走的是**登记过的触点 6**（[§4.1 第 6 条](#41-分层)）：只给那条检查的 `exists()` 补一支"也查我们那份"，**没有**把 `pool.*` 并进 `reference`——`reference` 同时喂着"每个英文键必须在其余七份里存在"那组用例，并进去等于要求七语翻译一份它们不发的 bundle，一条加性改动会炸出 7×38 条红。

一句总结：**"加一个右栏"在纸面上是 19 行 `App.tsx`，实际账单是 1 个 i18n 单例取法、1 次初始化时机、11 条假 handler、1 个上游测试文件。** 全部四条都在**全量**前端里才看得见——单跑我们的 `tests/components/pool` 三次全绿。这就是 [§13.8](#138-上游的两个调用点守卫在我们自己的提交上红了) 那条"fork 的 workflow 必须跑全量"的又一次兑现，也是为什么 M3 的出口不能只写"组件测试绿"。

今天的账：受控触点用掉 **5/6**（**这一行是 T-31 那晚的账；2026-12-16 之后是 6/7，多出来的一格与它的书面理由见上面第 8 条与 §13.21**）（`lib.rs` / `README.md` / `src/App.tsx` / `tests/config/localeParity.test.ts` / `tests/msw/handlers.ts`），登记表 6/6 满，NFR-1 也从 ≤5 显式提到 ≤6（[§4.1 第 7 条](#41-分层) 里那条书面理由）——**AppSpec 加位已经没有格子了**，T-37 那一格是仅剩的预留。右栏今天交到"五态 +  ⊕/⊖ 动作槽 + 自有文案 bundle + 中栏包层"，见 [§4.6](#46-右栏-rail-的视觉规约) 与 T-30..T-35 的状态。

### 13.14 真机跑一遍，才看见中文里五态塌成了三态

M3 的出口写的是"五态截图入 PR"，不是"组件测试绿"。这条差别今晚兑现了：**五张截图全部拍到，其中一张拍出一个 jsdom 结构上不可能发现的缺陷。** 过程与账单在 [`downstream/tools/README.md`](tools/README.md)，结论抄在这里：

**1. 中文里"全部已分派"和"分派了一半"曾是同一句话。** `pool.state.allAssigned_other` 与 `pool.state.partial_other` 字面完全相同，于是中文界面上这两个状态长得一模一样——五态塌成三态，而且塌得很安静：组件测试渲染的是**英文**，英文那两条本来就不同（`All 2 pooled entries are assigned…` vs `1 of 2 pooled entries are assigned…`），21 条测试全绿。**只测一种语言的文案，测不出"某个状态在另一种语言里消失了"。** 修法除了改文案，还补了一条守卫：`poolBundle.test.ts` 里现在按**每种语言**断言五态的句子两两不同（复数变形折回主干后比），并且当场把旧文案喂回去验过它真的会红（T-02 那条老教训：不能红的守卫等于没有守卫）。

**2. accessible name 起得不对称，自动化会替屏幕阅读器用户先撞上。** 开关开着的标签是"关闭"，关着的是"启用 Provider 池"——一个是动词短语、一个是光杆动词。我用 `^关闭$` 去找对话框的关闭键，结果点到了开关，把刚启用的池又关了一次。现在两边对称（`启用 / 禁用 Provider 池`）。同一趟还看见 `＋ 添加` 按钮里**加号出现两次**（文案里带一个、lucide 图标又是一个）。这两条在测试里都不可见：测试断言的是键与 `aria-label` 存在，不是"人读起来顺不顺"。

**3. 截图会自己撒谎。** PowerShell 默认 DPI-unaware，`GetWindowRect` 给的是虚拟化坐标，150% 缩放下截到的只有窗口左上 2/3——**右栏正好被切掉**，第一眼会读成"布局坏了"。真实窗口 1672×988，`SetProcessDPIAware()` 之后才拍全。判断"到底渲染没有"要看 UIA 的元素矩形（`tools/rect.ps1` 打印它），别只看图。**"我以为我看见没渲染"与"它确实没渲染"是两件事**——这条与 §13.11 那个"抖动的红其实是排程"是同一种错误。

**4. 单实例锁**：上游无条件注册 `tauri_plugin_single_instance`，锁名取 bundle identifier。桌面上装着并在跑的 CC Switch 持着那把锁，dev 构建递完参数就自我退出，**退出码还是 0**。用 `--config` 塞一份只换 identifier 的 fragment 就有自己的锁，不用去关别人正在用的应用（`tools/README.md` 第 1 节）。副作用要说：递参数那一下会让**正在运行的实例**重建/前置它的主窗口。

**5. drift 那张图顺带证了一次真东西。** 今天界面里没有编辑入口（T-36），所以手改是从库里做的：把投影行的 `ANTHROPIC_MODEL` 改成 `hand-edited-by-user`，再在界面上收回→指派。界面报"1 条池条目存在手改的副本，没有被覆盖。"，而**改完之后再查库，那串 `hand-edited-by-user` 还在**。"漂移项字节不变"（AC-11.2 的那一半）今天第一次不是只由测试说着的。

没做到的还是那些：T-32 另两档、T-33 / T-36 / T-37、workflow 真跑一次。**截图这格现在填上了**，在 [`downstream/screenshots/`](screenshots/)：`state-1-off` / `state-2-empty` / `state-3-partial` / `state-4-all-assigned` / `state-5-drift`，外加一张带中栏的整窗图看布局。

**English**

This section corrects the rest of the document against code that has already landed (commit `06b9391d1`, `src-tauri/src/downstream/`). **(13.1)** The per-agent report has six states, not four: `needsRouter` and `blocked` are refusals raised _before_ any write, and folding them into `skippedDrift` would claim "we did not overwrite you because your edit outranks ours" in cases where no byte was touched. Every non-success outcome carries a machine `reason` code plus a human `detail` fallback; the UI renders the former and never translates the latter. The rail's fan-out strip therefore needs two more cells, still inside the twelve-glyph budget, and new glyphs must pass the local glyph-availability measurement first. **(13.2)** `AppError::PoolStillAssigned` became the `POOL_STILL_ASSIGNED` message prefix, because `AppError` lives in an upstream file and the five controlled touches are spent; the frontend branches on the prefix instead of counting names. **(13.3)** Only three agents are registered in `native_wires()`, each native to a different protocol, and a pool entry carries exactly one wire — so today at most **one** agent can hold an entry directly; multi-holder fan-out is gated on T-25 (routed projection), which is promoted from enhancement to a precondition of AC-11.1's multi-agent scenario. A test pins that registry shape so widening it trips loudly. **(13.4)** Never read `db.get_current_provider()` after writing: it is a cache `get_or_load` whose invalidation we do not own; read the `is_current` column of the row just written. **(13.5)** Our two tables are created on the first real `pool_*` write rather than at startup, so this branch performs zero writes to the user's `~/.cc-switch/cc-switch.db` until the rail can actually be used; rollback is unchanged. **(13.6)** Eleven of the fourteen designed commands exist; `pool_decide(app_type, wire)` replaces the pool*id-keyed form so an unsaved entry can be judged and so the command works while the switch is off; `pool_retry_apply`, `pool_detect_duplicates` and `pool_consolidate` remain to be built. **(13.7)** Verification: 67/67 module tests, 5658 passing crate-wide with 2 pre-existing Windows symlink-privilege failures, clippy clean on our directory, `cargo fmt` clean, no frontend changes so no pnpm gates run — and since the machine had no Rust toolchain until this session installed one user-local (PATH untouched), everything above is a **local** result: our own CI guard workflow is not written yet, so "CI is green" is not a claim we may make. **(13.8)** Both upstream call-site guards went red on *our own* commits: `registeredCommands` requires every registered command to have a frontend call site (the backend commit registered 11 and stopped), and `readmeParity` compares every `href=`/`src=` across the eight READMEs (the English-only `<img src>` broke seven). Both are only visible on a **full** `pnpm test:unit`, which is why the fork's own workflow must run the whole suite. **(13.9)** T-02 landed as three additive files — one implementation of the checks, imported by the test that CI also runs (the pattern upstream itself uses in `ciWorkflow.test.ts`), `exit 2` when no baseline can be resolved, and I-4 enforced twice: `database/mod.rs` may not appear in the diff at all, and no upstream-side added line may name `SCHEMA_VERSION` / `user_version`. Measured against `upstream/main`: 2 of 5 controlled touches spent, 99.6% of added lines in our own files. The workflow itself has never run — nothing is pushed and there is no `act` here — so T-02's acceptance is proven locally, by a test. **(13.10)** M1's four exit items are on disk: an 81-case property test over the projection, four integration tests that run under a temporary HOME and read the files off disk, the NFR-1 accounting (99.6%), and the I-5 guard; no new dependencies were added to get there. **(13.11)** The frontend suite's "flakiness" was scheduling: those failures are `findBy*`'s one-second budget expiring while 15 jsdom forks compete, not an assertion disagreeing. `--minWorkers=1 --maxWorkers=50%` runs all 5361 tests green in 194 s (measured twice, no slower than the default), so the fork's job passes exactly those two flags — the pair matters, because `--maxWorkers` alone makes vitest 2.1 execute zero tests — and the guard test now forbids both a missing cap and a `--retry`-style green-wash. `vitest.workspace.ts` stays untouched: it is an upstream file and the touch budget is spent. **(13.12)** `proxy_config` is not the routing table — it is one row per app holding proxy switches and timeout/breaker settings; the routing pointer is device-local state (`ModeState.proxy_route` in `live-state.json`), maintained by `mode::controller` with write-ahead intent and crash roll-forward, and a routed agent's live file holds `http://127.0.0.1:15721` while its DB row holds the real upstream. Two consequences: I-3 needs a qualifier (in route mode the *controller* owns that agent's live file, so "assert the file after L1" is only valid in direct mode), and `route_mode == true` does not mean the pair is convertible — `GeminiAdapter` never overrides `transform_request` (identity default) and `CodexUpstreamFormat` has no Gemini variant, so the old table row promised gemini users a router that will never arrive. `downstream/router.rs` is now the pair-level registry, claude can be served from openai_chat / openai_responses / gemini_native and codex from anthropic / openai_chat, gemini from nothing; the registry is checked against upstream's own predicate rather than mirrored, and a fifth reason code `ROUTER_CANNOT_CONVERT` separates "turning routing on will not help" from "this agent's router is off". Handing an agent to the router stays unimplemented on purpose: `set_route` in direct mode only records the preference and touches no files, while `enter_with_route` is the explicit user action — and taking over the pointer that also carries the user's own failover queue needs a click, for the same reason the centre column gets no delete marker. The remaining half is T-25b: write a row describing the real upstream (`meta.apiFormat` = the entry's wire), `set_route` it, and put one explicit "attach to local router" action in the rail. **(13.13)** Mounting the rail cost far more than the 19 `App.tsx` lines it looks like, and every bill came due only in a *full* frontend run: (a) our bundle module's `import i18n from "@/i18n"` dragged the app's own i18n boot — and its locale fetch — into `App.tsx`'s static import graph, which no upstream import touched; 13 assertions in `tests/integration/App.test.tsx` depend on that fetch not having resolved yet, and all 13 flipped from `nav.usage` to `Usage`. Taking the bare `i18next` singleton is the same object without editing the app's boot graph, and a test now reads our bundle's source and forbids it from importing `@/i18n`; (b) registration must wait for `initialized`, since `addResourceBundle` before `init()` makes `hasLoadedNamespace("translation")` true early and react-i18next renders as if the locale had loaded; (c) every query the UI issues needs a fake handler — `tests/setupTests.ts` fails a test on an unhandled command — so the eleven `pool**`commands now answer inertly (off, empty) in`tests/msw/handlers.ts`, which is exactly what a real install looks like before anyone switches the feature on; (d) upstream's "every literal `t()`key must exist in en.json" check does not know about our bundle, so it got the registered touch: its`exists()`also consults our file, while`reference` deliberately stays upstream-only, because that same set feeds the "every English key exists in all seven other locales" cases. Touches spent: 5 of 6 (`lib.rs`, `README.md`, `src/App.tsx`, plus the two test-harness files) — NFR-1 was raised from ≤5 to ≤6 in writing (§4.1 item 7), the registry is full, and `AppSpec`appends no longer have a slot; no runtime file beyond`lib.rs`and`App.tsx`was touched. What shipped: five states, keyboard-usable`⊕/⊖`slot disabled until the real decision arrives, our own en/zh bundle with parity pinned, and the centre-column wrapper inserting zero DOM while the switch is off — 5384 frontend tests green in one capped run; still missing for M3: screenshots, the other two assignment tiers, the fan-out presentation, and the delete consolidation. **(13.14)** Actually launching the app paid for itself: one of the five screenshots caught a defect jsdom structurally cannot see. In Chinese,`pool.state.allAssigned`and`pool.state.partial` were *the same sentence\*, so two of the five states looked identical to a Chinese user while all 21 component tests stayed green — they render English, where the two strings do differ. Testing copy in one language cannot detect a state disappearing in another, so `poolBundle.test.ts` now asserts per language that the five state sentences are pairwise distinct, and that guard was shown to go red on the old copy. Two more things only visible by looking: the switch's accessible name was asymmetric ("Enable Provider Pool" vs a bare "Disable", which collided with a dialog's own close control and made my automation turn the pool back off), and the add button rendered the plus twice (copy plus icon). Screenshots can also lie: PowerShell is DPI-unaware by default, so `GetWindowRect` returns virtualized coordinates and on a 150%-scaled screen the capture covers only the top-left two thirds — the rail looked missing when it was simply outside the shot; check UIA rectangles (`tools/rect.ps1`) before believing a capture, the same class of error as §13.11's "flaky" reds. Upstream registers `tauri_plugin_single_instance` unconditionally and keys the lock on the bundle identifier, so the dev build exits immediately with **code 0** when the installed app is running; `--config` with an identifier-only fragment sidesteps it without touching anyone's running app (which otherwise rebuilds and focuses its own window). Finally, the drift screenshot proved something the tests only asserted: after hand-editing the projected row and re-assigning from the UI, the rail reported the drift and the edited string was still in the database — "drifted rows keep their bytes" observed in the running app. All five states are in `downstream/screenshots/`, reproducible via `downstream/tools/`.


### 13.15 右栏挂错了那一层，以及「添加」这颗最后长什么样

用户看着真窗口说了两句，两句都不是配色问题，是结构与语义。

**一、右栏原来从窗口第 0 像素起画。** T-31 把 `<PoolRail>` 挂在 `</main>` 之后（与
`<main>` 平级），于是它盖住的是**整窗右侧一竖条**，连页头那行的搜索 / ⋯ / 窗口按钮
一起——用户圈出来的正是这个："菜单栏自然延申到最右侧"。挂载点因此搬进
`renderAppPage()`：页头与页签照常铺满整窗，正文与右栏在它们下面并排成一行。
这不是样式微调，是层级选错：**页头在 `main` 里面，任何与 `main` 平级的东西都必然压住它。**

**二、「添加」不用我们自造的那颗。** 原话："请直接用原版黄色的『添加供应商』按钮"，
连同"相应的页面功能"。池头那颗现在是同一个 `variant="solid"`、同一个
`t("provider.addProvider")`（**上游的键**，不另造一句），点开同一个 `AddProviderDialog`
——对话框仍归 `App.tsx` 管，右栏只接一个 `onAddProvider` 回调，不复制一份表单，
也不接管它的状态。**页头那颗已从 `App.tsx` 删除**（2026-12-16）：以前它"池开着时让位、
池关闭时一模一样留在页头"，池没有关闭态以后那个条件恒假，留着就是一颗永不渲染的按钮，
所以把它删了，连新手引导的 `data-tour="add-provider"` 锚点一起搬进池头。代价是一格受控
触点——上游那条集成测试在页头里找这颗按钮（`tests/integration/App.test.tsx`），账记在
§4.1 第 8 条与 §13.21。

原来那颗 `size="sm" variant="outline"` + 三字段小表单没有消失，降级成池头下面一条
次级链接：它是界面里唯一真正写 `pool_create_entry` 的入口。**它必须留在界面上**——
上游守卫 `tests/lib/registeredCommands.test.ts` 把"注册了却没人调的命令"当缺陷
（§13.8），删掉这颗就等于把那条命令变成死命令。**代价要说清：池开着时，界面里那颗
主按钮做的是"给这个 agent 加一家供应商"，不是"往池里加一份凭据"**——让上游表单在池
开着时直接产出池条目（并让那一行走投影路径）是 T-32 的活，今天没做。

顺带三件小事：

- 把那颗改名「添加到池」之后，英文里它和表单提交键（当时也叫 `Add to pool`）**撞成同一个
  accessible name**，中文那版叫「加入池」，不撞。补的守卫（`poolBundle.test.ts`
  「同屏按钮的标签在每种语言里互不相同」）当场喂回旧值验过它会红。这是 §13.14 那条中文
  塌态的**反向症状**：一次只有一种语言会坏，所以每种语言都要各自断言。
- 测试里那颗按钮的断言读的是**上游真的那份 en**（`import upstreamEn from
  "@/i18n/locales/en.json"`），不是测试自己写的一句英文——上游改文案时测试跟着动，
  而不是悄悄绿着。`expectNoRawKeys` 也顺手从只盯 `pool.*` 扩到也盯 `provider.*`。
- **改 i18n JSON 不热更新**：语言包是模块加载时 `addResourceBundle` 挂上去的，HMR 只换
  组件。改完文案要重载窗口（Ctrl+R）才看得见——截图前必做一次，否则拍到的是旧句子。

**English:** two things the real window showed, both structural. (1) The rail was mounted as a
sibling of `<main>`, so it covered the whole right edge *including the page header* — hence
"let the toolbar extend to the right edge". It now sits inside `renderAppPage()`, beside the
body, under the header: anything level with `main` must overlap a header that lives inside it.
(2) "Just use the original yellow *Add Provider* button" — and what it opens. The pool head
renders the same `variant="solid"` button with upstream's own `provider.addProvider` key and
calls back into `App.tsx` to open the same `AddProviderDialog` (the dialog stays in `App`; the
rail takes one callback, it does not fork the form). Our three-field mini-form is demoted to a
secondary link under it, because it is the UI's only call site for `pool_create_entry` and the
repo's own guard treats a registered command with no call site as a defect — so the honest cost
is that while the pool is on, the rail's primary button adds a provider *for this agent*, not an
entry *to the pool*; making upstream's form produce pool entries is T-32's job. Renaming our
button to "Add to pool" then collided with the form's submit label in **English only** (Chinese
said 加入池) — the mirror image of §13.14's one-language collapse, now guarded per language and
shown red on the old value. Two small ones: the button's test assertion reads upstream's real
`en.json` rather than a string the test invented, and editing i18n JSON does **not** hot-reload
(the bundle is registered at module load), so reload the window before screenshotting.

### 13.16 那条 workflow 第一次真跑：三件事，两件红

推送之后 `Downstream Guards` 第一次被执行（run 49569649509，提交 a0213b09e，3 个 job）。
**结论按"证了什么"写，不按"绿了几格"写。**

**证到的三件事：**

1. 前端门禁（typecheck / format:check / knip / 全量 5392 条）在 **Linux** 上全绿。这条
   值一次独立验证：本地那套 `--minWorkers=1 --maxWorkers=50%` 不是"我这台 16 核机器
   上的巧合"（§13.11 那个结论本来只有一台机器的证据）。
2. `node scripts/downstream-guards.mjs` 绿——I-4 / I-5 / NFR-1 / 横幅第一次在 CI 上被
   **真证明**，此前只有本地（T-02 的验收一直是本地证的，见 §13.9）。
3. `actions/checkout@v6` + `Fetch baselines`（`git fetch --depth=2000 upstream main`）
   够脚本算出 merge-base 基线，没有触发那条 `exit 2` 的"基线取不到"分支。

**两件红：**

- **红 1：同 job 的 step 7 = `pnpm test:unit --project=jsdom tests/config/downstreamGuards.test.ts`。**
  不是断言失败——**这个 job 根本没有 `pnpm install` 步骤**，所以是 127
  `vitest: command not found`。同一 job 里 step 6（脚本本体）绿的，因为它只要 node 和
  git。"脚本绿、脚本的测试红"恰好把病因指在依赖上而不是逻辑上。已补 `Install`
  （`pnpm install --frozen-lockfile`）+ pnpm 缓存。
- **红 2：backend job 的 Clippy**（`cargo clippy --manifest-path src-tauri/Cargo.toml
  --all-targets -- -D warnings`，与上游
  [ci.yml:485](../.github/workflows/ci.yml) **逐字相同**，不是我加的更严的版本）。
  本机 Windows 上同一条命令 **exit 0**，toolchain 同为 1.95（`rust-toolchain.toml` 钉
  1.95，本地 rustc/clippy 0.1.95）；我们自己的 `src-tauri/src/downstream/*` 里**没有任何
  平台 cfg**（只有 `#[cfg(test)]`）；上游 `main` 今天的 CI 是绿的；自基线以来上游 68 个
  提交里没有 clippy / lint 字样的修复。所以最可能是**上游代码里只在 Linux 进编译单元的
  那一段**（`#[cfg(unix)]` / `target_os = "linux"` 之类）报的告警——Windows 上那段根本不
  参与 lint。GitHub 的日志端点对匿名请求 403，所以**这条还没有定论**，等 CI 那几行日志。
  两种归属的修法不同，别提前选：若是上游那段，我们既不碰上游文件（N-1 / NFR-1 预算）也
  没必要碰，该改的是这个 job 问的问题（"我们有没有引入告警" vs "这棵树有没有告警"）或
  同步一次上游；若是我们的，修它很便宜。

**纪律（这条比那两个红值钱）**：**一条没执行过的 workflow 等于没写**。它会红在
"连依赖都没装"这种最蠢的地方，而同一 job 里脚本本体照绿——本地跑过等价命令一点也证不了
job 能跑。以后新增 CI job 的验收要写成一句：**"推上去真跑一次，并把每个 job 的结论贴出来"**，
不是"本地跑过"。这条同时是 §13.9 那条"静默跳过的守卫比没有守卫更糟"的姊妹：
**没跑过的守卫和跑过的守卫之间隔着的不是信心，是执行。**

**English:** the guard workflow executed for real for the first time (3 jobs). Two of three
were red, and the interesting part is *which*: the invariant script itself passed — I-4 / I-5 /
NFR-1 / the banner rule, proven in CI rather than at my desk for the first time — and the
frontend gate passed on Linux, which independently confirms the capped-worker finding of §13.11
was not a 16-core-machine artifact. What went red: the same job's *test* of that script, because
**the job never installs dependencies** (exit 127, `vitest: command not found` — script green,
script's own test red, which localises the fault to dependencies, not logic), and `cargo clippy
--all-targets -- -D warnings`, a command copied verbatim from upstream's own ci.yml. Locally that
same command exits 0 on Windows with the same pinned 1.95 toolchain, our own `downstream/*`
contains no platform `cfg` at all, and upstream's `main` is green today — so the likely source is
a lint inside upstream code that only enters the compilation unit on Linux
(`#[cfg(unix)]`-gated blocks), which Windows never lints. The logs endpoint 403s anonymously, so
that one is **not concluded**; the two possible attributions get different fixes and I am not
picking one before reading the log. The lesson is worth more than either red: **a workflow that
has never executed has never been written.** It fails at "nobody installed the dependencies",
with the real check in the same job passing happily beside it.

### 13.17 读一遍真库才看见的四件事，以及"整库导入会把池洗掉"

用户问的是"原版填写过的 provider，本 fork 要能读取出来"。方案见 §4.11；这一节记**只有真库能告诉我们的部分**——读码读不出来的东西。

**先说测量方法（A-5 合规）**：只读打开真实库（`sqlite3.connect("file:…?mode=ro", uri=True)`），只打印**计数与列名**，任何 Key / URL / 名称都不出这台机器，也不进这份文档。跑法可复现：

```bash
python -I -c "import sqlite3,os;c=sqlite3.connect('file:'+os.path.expanduser('~/.cc-switch/cc-switch.db').replace(chr(92),'/')+'?mode=ro',uri=True);print(c.execute('pragma user_version').fetchone(),c.execute('select count(*) from providers').fetchone())"
```

**四件事：**

1. **`providers` 真库里有 4 列不在建表 DDL 里**：`cost_multiplier` / `limit_daily_usd` / `limit_monthly_usd` / `provider_type`。`database/schema.rs:58` 的 `CREATE TABLE` 只写前十几列，其余是后续迁移 `ALTER TABLE` 加的——**读码看到的那份 DDL 是历史，不是现状**。所以任何"读外来库"的实现必须按 `PRAGMA table_info(providers)` 取列交集，绝不能按我们记忆里的列序 `row.get(i)`。
2. **候选 URL 在另一张表**：`provider_endpoints(provider_id, app_type, url)`，FK 指向 `(id, app_type)` 且 `ON DELETE CASCADE`。抽取器只读 `settings_config` 会漏掉用户加过的备用地址。
3. **`universal_providers` 是 `settings` 里的一坨 JSON，不是表**（[dao/universal_providers.rs:11](../src-tauri/src/database/dao/universal_providers.rs#L11)），形状本来就是"一份凭据 + `apps{claude,codex,gemini}`"——**上游自己已经做过一次"单一事实源"**，只是没做成表。对这类卡，入池是无损的。派生行 id 恒为 `universal-{app}-{id}`（[provider.rs:1005/1069/1104](../src-tauri/src/provider.rs#L1005)），于是 `providers.id` 有三个命名空间（`pool-*` / `universal-{app}-*` / 其余），**来源可只按前缀判**，不必碰 `providers.meta`（§4.2 第 1 条）。
4. **顺手读出来的一个真风险**（下面单开一段）。

**整库换镜像的三条路径，谁赢由那份镜像是谁做的决定。** 上游换库镜像有三条：文件导入 `import_config_from_file` → `import_sql_string(_inner)`（暂存库执行 SQL → 跑**上游自己的** `create_tables_on_conn` + 迁移 → 换主库，[backup.rs:248-310](../src-tauri/src/database/backup.rs#L248-L310)）；WebDAV/S3 同步导入同一条路，只是带一份 `SYNC_PRESERVE_TABLES`；恢复备份 `restore_from_backup` 走的是 **SQLite Backup API 整张拷贝**（[backup.rs:1268-1313](../src-tauri/src/database/backup.rs#L1268-L1313)），根本不执行 SQL。共同点：**结果 = 镜像里有什么就是什么**，`create_tables_on_conn` 只认识上游那批表，`SYNC_SKIP_TABLES` / `SYNC_PRESERVE_TABLES` 里也没有我们（[backup.rs:145-164](../src-tauri/src/database/backup.rs#L145-L164)）。于是三种结局：

| 镜像出自谁 | 结果 | 谁受影响 |
| --- | --- | --- |
| **原版**（镜像里没有我们那两张表） | 两张表**和 `settings` 里我们的键一起消失** → 池回到"关闭 + 空"，界面上只是右栏变回说明板，**看不出用户自己的条目是被这次导入换掉的** | 这条最可能发生：一个同时装着原版与 fork、又用同一个 WebDAV 桶的人，从原版同步一次就够 |
| **本 fork**（表与键都在镜像里） | 池**跟着镜像一起回来**（同步导出是全表 dump，备份 API 是整张拷贝）——顺带回答了"怎么把这套东西搬到测试机"：**拷 `cc-switch.db` 就连池一起搬** | 这是好消息，值得写下来 |
| 键在、表不在（手工把 `downstream_schema_version` 留着而表被裁掉；将来改表名；被裁剪过的 SQL） | 版本键在、两张表没了 → 第一次读就报 `no such table`，看起来像我们把它清空了 | 边角，但**现在反而更好检测**（下一段）：那个签名不再需要一个开关来暴露 |

**第三种状态不用新代码就能检测**（D-9 之后换了签名）：以前是 `pool_status` 同时回 `enabled` 与 `schemaInstalled`，`enabled == true && schemaInstalled == null` 就是"键在表不在"。现在开关没了，签名更直接：**`settings.downstream_schema_version` 在、两张表不在**。而且读命令现在也 `schema::ensure`（幂等、只碰我们自己的表），所以这张表一旦丢了会在第一次读时自己补回来——真正的坏消息只剩"表里的内容被镜像换掉了"，那正是这一节写警告文案的原因。要补的只有两样：右栏据此画一条说明（文案，不是功能），加一条钉住它的测试。第一种状态检测不出来——它和"这台机器从来没人开过池"长得一模一样。要治得靠**备份**：§4.11 的入池动作写前 `create_db_backup`（FR-8）已经把这条挡住了，所以本 fork 自己写池之前一定留了恢复点。另外**别自动重建、别自动导入**——那是 §4.11 入池规矩第 1 条同一个理由：静默替用户决定库该长什么样，正是我们不在上游 `SCHEMA_VERSION` 梯子上记账的原因。

**两条修法的价不同，摆在这里选**：**(a) 零触点**——只做检测 + 文案 + 测试，风险仍在（下次整库导入照样换掉池），但用户看得见发生了什么；**(b) 一格触点**——把我们两张表登记进上游的 `SYNC_PRESERVE_TABLES`（[backup.rs:157-164](../src-tauri/src/database/backup.rs#L157-L164)），同步导入时从活库里保住它们，但**只覆盖同步那一支**（文件导入传的是 `preserve_tables = &[]`，恢复备份走 Backup API，两个列表都不适用），而且要花掉留给 T-37 的最后一格受控触点（NFR-1 预算 6/6 已满，§4.1）。所以默认走 (a)；(b) 等 D-5 决定"要不要跟原版共用一份库"之后再说——那一步定了，这几条路还剩几条活着才有意义。

**顺带一条 D-5 的事实**：因为两个 app 共用同一份 `~/.cc-switch`，如果 fork 与原版**同时开着**，就是两个进程读写同一个 WAL 库（`PRAGMA busy_timeout = 5000`，[database/mod.rs:199-200](../src-tauri/src/database/mod.rs#L199-L200)）。读安全，写超过 5 秒拿不到锁会报错。这不是我们引入的新问题（原版自己开两份也一样），但**要不要让用户同时开两份**是 D-5 要顺手答的。

**English:** four things only the live database could tell us, found by opening it read-only and printing counts and column names only (A-5: no key, URL or name leaves the machine or lands in this document). (1) `providers` has four columns the create-table DDL never mentions — `cost_multiplier`, `limit_daily_usd`, `limit_monthly_usd`, `provider_type` — added by later migrations, so the DDL in `database/schema.rs` is history rather than current state, and any foreign-database reader must select the intersection of `PRAGMA table_info` instead of trusting a remembered column order. (2) Candidate URLs live in a separate `provider_endpoints` table with a cascade FK, so reading only `settings_config` silently loses them. (3) `universal_providers` is a JSON blob in `settings`, not a table: upstream already built a single-source-of-truth card, just not as a table — adopting those cards is lossless, and their derived rows are named `universal-{app}-{id}`, which gives `providers.id` three namespaces so provenance is readable from the prefix without touching `providers.meta`. (4) A hazard worth its own heading: **the three whole-database image paths decide the pool's fate by whoever made the image.** File import and WebDAV/S3 import execute the incoming SQL into a staging database, run *upstream's own* `create_tables_on_conn` plus migrations — which do not know our two tables — and swap the main database; restore uses the SQLite Backup API and copies the image whole without executing any SQL. In every case you get exactly what was in the image, and neither `SYNC_SKIP_TABLES` nor `SYNC_PRESERVE_TABLES` mentions us. So an image made **by the original app** takes our two tables *and* our `settings` key with it — the pool silently returns to "off and empty", indistinguishable from "nobody ever enabled it here", which is the likely case for anyone running both apps against one WebDAV bucket. An image made **by this fork** brings the pool back with it (sync dumps every table, the backup API copies everything) — which also answers "how do I move this to a test machine": copying `cc-switch.db` moves the pool too. The edge case, key present but tables gone, is detectable with no new code: `pool_status` already returns `enabled` and `schemaInstalled`, and `schema::ensure` runs only on writes, so `enabled && schemaInstalled == null` **is** the signature; it needs copy plus one test. Fixing the first case properly means either living with it behind a written warning (zero touches) or registering our tables in upstream's `SYNC_PRESERVE_TABLES` — which covers only the sync branch (file import passes `preserve_tables = &[]`, restore ignores both lists) and would spend the last reserved controlled touch, so the default is the warning, and the backup the adopt step takes before writing (FR-8) is what actually protects the user. One more fact for D-5: because the two apps share `~/.cc-switch`, running the fork and the original at the same time means two processes on one WAL database with `busy_timeout = 5000` — reads are safe, a write starved past five seconds errors. Not a bug we introduce, but it is the question D-5 has to answer alongside the data directory.


### 13.18 存量收拢落地（T-44..T-46 / T-60..T-64）：读得出、收得进，以及九条只有写下来才知道的事

§4.11 与 §4.13 的"读取 + 收拢"这一半今天落地了：`downstream/codec.rs`（把原版填过的行读成语义 Draft，并记下哪些键带不进池）、`downstream/inventory.rs`（计数 / 清点 / 收拢三步 + 官方卡过滤 + 每安装盐）、`src/components/pool/PoolImportDialog.tsx`（预览）、schema v2、三条 `pool_*` 命令。**头一条设计取舍值得写在最前面：我们没有再抄一份方言知识。**能读的三家全走上游现成的读法——claude 与 gemini 走 `ClaudeProjection::of` / `GeminiProjection::of`，codex 走 `extract_codex_api_key` + `active_provider_str`——于是 §4.12 数出来的那**六份副本不会变成第七份**；剩下 16 家一律 `READ_UNSUPPORTED` 加理由码，**不猜形状**。"读不出来"是一个界面会说的话，不是一个 panic。

九条只有真写下来才知道的事：

1. **§4.11 说"沿用 `normalize_deeplink_base_url`"落不了地**：那函数是私有的，而且只 `trim` + 去尾斜杠（大小写与 `:443` 都不管，真库里 `HTTPS://X:443/v1` 与 `https://x/v1` 会判成两家）。落地是 `inventory.rs::address_key`：上游那两条 + 转小写 + 去默认端口，**路径差异保留**（`/v1` 与 `/compat` 是两家，吞掉就是误合并）。这是"复用上游"这句话每次落到私有函数上都会有的那种落差——写下来比默默改掉好。
2. **幂等不靠 `rowHash`，靠 `provider_pool.source_key` 那一列**。T-46 的 DoD 原本把幂等压在 `rowHash` 上，实现时发现它解决的是另一个问题：**"源行后来又被改了"今天判不出来**，而这需要的是投影侧的指纹（§4.3 那一套），不是入池侧的。所以 `meta` 落成扁平的 `{source, sourceApp, sourceId, readVia, lost, model, adoptedAt}`，`source_key` 建唯一索引，重复收拢只补差额。**留下的缺口写明白：源行改动无检测**，等 T-14 那套指纹复用到入池上再补。
3. **自有迁移的顺序**：加列 → 回填 → **最后**才建唯一索引。顺序反了，任何历史脏数据都会让用户机器上的迁移直接失败；SQLite 的唯一索引允许多个 `NULL`，所以"手工建的池条目"照样共存（有测试分别钉这两条）。
4. **`backup_database_file()` 自己会取连接锁**。收拢命令如果先拿我们自己的连接守卫再调它，就是自死锁——备份必须排在取锁**之前**。这条不看代码想不出来，而且它红了也不会是断言失败，是挂住。
5. **凭据全程不过 IPC**：候选只带尾四位与一个带盐指纹（盐是 `settings.pool.key_salt` 里的一次性 UUID，`rand` 不是上游依赖，所以用已经在依赖里的 `uuid`——为一格预算改上游 `Cargo.toml` 不值），提交只回 `sourceKey`，Key 由后端回库里再读一次。A-5 因此在界面上是**结构性的**，不是一句"我们不会打印它"。
6. **`i18next` 的复数只认 `count` 这个变量名**：传 `{ groups: n }` 时它查不到 `detectedGroups_one`，于是**静默**退回 `defaultValue`——英文界面上就冒出中文兜底句，不报错、不红。两处踩中（`detectedGroups` 与 `done`）。防线是那条"画面上不许出现裸文案键 / 兜底句"的断言，不是人眼。
7. **Radix 的 `Dialog` 挂在 `document.body` 的 portal 里**：测试里 `render()` 返回的 `container` 看不见对话框内容，`container.querySelectorAll` 会数出 0 个复选框。一律用 `screen.*`。
8. **默认全不勾 + 冲突组单选**这两条在界面上是**同一个** `Set<string>` 状态：冲突组里选了第二条就把第一条放下，所以"未决冲突"的判据是"这一组勾了 0 条或 ≥2 条"。零条也算未决是有意的——整组不勾是一种选择，但提交按钮上的数字为 0 时本来就点不动，界面不需要第二种"禁用来解释你没选"。
9. **满载 390 个文件时 `IconPicker` 红了一条**（1.8s 超时），单独跑与和 `integration/App` 并跑都绿。这是 §13.11 那个排程病又犯了一次，不是回归；自有 job 已经带 `--minWorkers=1 --maxWorkers=50%`，本地这条命令的红照旧不能读成回归。

还没做的按号摆回原处：T-62（逐字段并集与冲突选择器，今天只有"同地址不同 Key → 单选"这一种冲突形状）、T-63 的字段级合并、T-66（累加式家族不再报 `waitsUntilSwitch`）、T-47（外来库，仍受 D-5 门）、`provider_endpoints` 的备用地址与 `universal_providers` 那坨 JSON（§4.13-A 列的四样东西，今天只做了 `providers` 表这一样）。

**English:** half of §4.11 and §4.13 is now code — `codec.rs` reads a row the original wrote into a semantic Draft and records which keys cannot cross over, `inventory.rs` does the count / scan / adopt trio plus official-card filtering and a per-install salt, `PoolImportDialog.tsx` is the preview, the schema is at v2 and three more `pool_*` commands are registered. **The design decision worth stating first: we did not write a seventh copy of dialect knowledge.** The three agents we can read are read through upstream's own accessors (`ClaudeProjection::of`, `GeminiProjection::of`, `extract_codex_api_key` + `active_provider_str`), and the other sixteen are refused with a reason code rather than guessed at — "we cannot read this one" is a sentence the UI says, not a panic. Nine things only showed up while writing it: (1) "reuse `normalize_deeplink_base_url`" is not reusable — the function is private and only trims, so `HTTPS://X:443/v1` and `https://x/v1` looked like two vendors; we wrote `address_key` (case + default port, **paths kept distinct**, because `/v1` vs `/compat` really are two vendors). (2) Idempotency comes from the new `source_key` column with its unique index, not from `rowHash` — which was always answering a different question, and the honest gap is that **a source row edited after adoption is still not detected**. (3) Own migrations go add column → backfill → *then* create the unique index, so dirty history can never fail a user's upgrade; SQLite lets many `NULL`s coexist, so hand-made pool entries are unaffected. (4) `backup_database_file()` takes the connection lock itself, so the pre-write backup has to happen **before** we take ours or the command deadlocks — and a deadlock does not fail an assertion, it just hangs. (5) No credential ever crosses the IPC boundary: candidates carry a tail-four mask plus a salted digest (the salt is a one-time UUID in `settings.pool.key_salt`, using `uuid` because `rand` is not an upstream dependency and Cargo.toml is not worth a controlled touch), and the adopt call carries only `sourceKeys`, with Rust re-reading the credential from the row — which makes A-5 structural rather than a promise. (6) **i18next selects plural forms from a variable literally named `count`**: pass `{groups: n}` and it silently falls back to the inline `defaultValue`, putting Chinese copy on the English screen with no error anywhere — two call sites hit this, and the guard is the assertion that no raw key or fallback string may appear on screen. (7) Radix dialogs render into a `document.body` portal, so `container.querySelectorAll` finds nothing and tests must query through `screen`. (8) "Nothing is ticked by default" and "conflict groups are single-choice" share one `Set` state, so an unresolved conflict means zero-or-two-or-more picked within a group; zero counts as unresolved on purpose. (9) One `IconPicker` test timed out in the 390-file full run and passed standalone and alongside the heaviest suite — the scheduling problem from §13.11 again, not a regression. What is still open, by task id: T-62 / T-63 (field-level union and a real conflict selector — today the only conflict shape is same-address-different-key), T-66 (additive agents must stop reporting `waitsUntilSwitch`), T-47 (foreign database, still behind D-5), and three of the four sources §4.13-A lists — `provider_endpoints`, the `universal_providers` blob and the file-only entries of additive agents — of which today we read only the `providers` table.


### 13.19 第一次真库覆盖率实测：32 行里今天能收 11 行，剩下的每一行都有名字

读取器覆盖率是个**只能向真库问**的数：读码问不出"哪些形状真的存在"，夹具也只能反映我们
想象过的形状。所以有了 [`downstream/tools/measure-provider-coverage.py`](tools/measure-provider-coverage.py)
——把真库连同 `-wal` / `-shm` 复制到临时目录（**真库只被复制，不被打开写**，也不跟运行中的
原版抢 WAL 锁），逐行按读取器的规则过一遍，**只打印计数与理由码**（A-5：没有 Key、没有
URL、没有供应商名出这台机器）。跑法与那条要紧的 caveat 写在 [`tools/README.md`](tools/README.md)：
**这是规则的 Python 镜像，不是读取器本身**，界面上权威的那份数永远是 `pool_inventory`。

本机 2026-12-16 一次跑出来的数（**一台机器，不是抽样**）：

| | 行数 | 说明 |
| --- | --- | --- |
| `providers` 全表 | 32 | `user_version = 31` |
| 官方卡，排除 | 3 | 全是 `OFFICIAL_SEED_ID`（这台机器没有账号卡片、没有 `is_official_for_app` 命中的） |
| **可收拢** | **11** | claude 4 · codex 6 · gemini 1 |
| `NO_READER` | 14 | opencode 6 · pi 6 · agy 1 · mcode 1 |
| `KEY_SHAPE_NOT_PORTABLE` | 2 | claude 行的凭据在 `ANTHROPIC_API_KEY` 里 |
| `NO_STATIC_KEY` | 2 | claude 1 · gemini 1：地址与 Key 都没有 |
| `NO_ADDRESS` | 0 | **这台机器一行都没有**——那一格是给 Bedrock / Vertex 那类形状留的，今天没有真数据证明它存在 |

`11 + 18 + 3 = 32` 对得上。这一跑改了三件事：

1. **两个拒绝码从"觉得该有"变成"实测撞见"**。`KEY_SHAPE_NOT_PORTABLE` 那一格不是洁癖：
   上游 `proxy::providers::claude::extract_key` 的清单是
   `AUTH_TOKEN → API_KEY → OPENROUTER_API_KEY → OPENAI_API_KEY → GEMINI_API_KEY → BEDROCK → 顶层 apiKey`，
   而我们投影回去一律写 `ANTHROPIC_AUTH_TOKEN`（`project.rs`），也就是说把 `API_KEY` 那两行
   收进来会**把 `x-api-key` 换成 `Authorization: Bearer`**。上一版把这叫 `NO_STATIC_KEY` 是假话
   ——那两行明明填着 Key。拆码的实现在 `codec.rs::classify_missing_claude_key`，注释里写死了
   一条纪律：**分类时多看那一眼只用来分类，不用来取值**，`Draft` 里的 Key 仍然只从投影来
   （否则"读到的键 ⊆ 上游认作关键字段的键"这条就破了）。
2. **扩面的顺序有了证据**。剩下 18 行里 14 行是 `NO_READER`，其中 **12 行只在 opencode 与 pi
   两家里**。所以 T-50..T-57 该先做这两家（各 6 行），而不是按 agent 字母表或按"哪家最像
   claude"来排。这条直接改写 §4.12 里那句"先做 claude 一家拿证据"之后的排序。
3. **`Loses` 在 claude 家几乎是常态**：7 行里 6 行带着我们没建模的 env 键（`ANTHROPIC_DEFAULT_*_MODEL`
   那一族、`CLAUDE_CODE_SUBAGENT_MODEL`、`MAX_OUTPUT_TOKENS`）。于是 T-63 的预览文案不能
   "逐键列出"——每条 claude 行都会甩出七八个键名，等于没说话。要**按族归并**（`默认模型档位 ×4`、
   `会话行为开关 ×2` 这种），这是文案问题也是数据结构问题，登记进 T-63。

一个反直觉的副产品：**规则最严的那一家读得最多**。codex 那 6 行靠的是上游
`extract_codex_base_url` 那条"只读活动的 `[model_providers.<active>]`，非活动段落一律不读"
——我第一版镜像用了"任意深度找 `base_url`"，反而数出更多也**更错**的数。严格不等于少读，
严格等于读对。

还没被这次实测覆盖的：`provider_endpoints` 的备用地址、`universal_providers` 那坨 JSON、
累加式 13 家只在 agent 自己文件里的条目（§4.13-A 那四样，脚本今天只数了 `providers` 表）。

**English:** reader coverage is a number you can only ask the live database — reading the code cannot tell you which shapes actually exist, and fixtures only reflect the shapes we imagined. So `downstream/tools/measure-provider-coverage.py` copies the real database (plus `-wal`/`-shm`) into a temp directory — the real file is copied, never opened for write, so we also do not fight the running original for the WAL lock — walks every `providers` row through the reader's rules, and prints **counts and reason codes only** (A-5: no key, URL or vendor name leaves the machine). The caveat stated in `tools/README.md` matters: *this is a Python mirror of the rules, not the reader*; the authoritative number in the product is `pool_inventory`. One run on this box, 2026-12-16 (one machine, not a sample): 32 rows, `user_version = 31`; 3 official cards excluded (all `OFFICIAL_SEED_ID`); **11 adoptable** (claude 4 · codex 6 · gemini 1); 14 `NO_READER` (opencode 6, pi 6, agy 1, mcode 1); 2 `KEY_SHAPE_NOT_PORTABLE`; 2 `NO_STATIC_KEY`; and **0 `NO_ADDRESS`** — that bucket exists for Bedrock/Vertex-shaped rows which this library simply does not contain. Three things changed because of it. (1) Two refusal codes went from "we thought this case deserves its own name" to "we met it": upstream's claude `extract_key` accepts `AUTH_TOKEN → API_KEY → OPENROUTER → OPENAI → GEMINI → BEDROCK → top-level apiKey`, while our projection always writes `ANTHROPIC_AUTH_TOKEN`, so adopting an `ANTHROPIC_API_KEY` row would silently turn `x-api-key` into `Authorization: Bearer` — calling that "no static key" was a lie about a row that plainly has one. The classifier's comment pins the discipline: **the extra look is for classifying, never for taking a value**; the Draft's key still comes only from the projection. (2) The backlog now has evidence: of the 18 refused rows, 14 have no reader and **12 of those live in just two agents, opencode and pi** — so T-50..T-57 should start there rather than alphabetically. (3) `Loses` is the norm in claude rows (6 of 7 carry unmodelled env keys — the `ANTHROPIC_DEFAULT_*_MODEL` family and friends), so T-63's preview must group them by family instead of listing keys, or every claude row will dump eight names and say nothing. One counter-intuitive by-product: **the strictest rule read the most** — codex's six rows come from upstream's "only the active `[model_providers.<active>]` section, never a leftover one"; my first mirror searched for `base_url` at any depth and counted more rows that were simply wrong. Strictness is not less reading, it is correct reading. Still uncovered by this measurement: `provider_endpoints`, the `universal_providers` blob, and the entries that exist only inside the 13 additive agents' own files.

### 13.20 门禁里没有一步是"不带 `cfg(test)` 的"：应用本体编不过而全绿

**症状**：`cargo test --lib` 全绿，`cargo clippy --all-targets` 全绿，自有 workflow 两步全绿——
而 `cargo clippy --lib`（不带 tests）报 `E0432: no is_official_account_card_id in database`。
也就是说 `cargo build` 编不出应用。

**原因**：上游那个符号的再导出写着 `#[cfg(test)]`（`database/mod.rs` 里
`pub(crate) use dao::providers_seed::is_official_account_card_id;` 上面就是那行 gate），
而我们生产代码里的 `inventory.rs` import 了它。`dao` 模块本身是私有的，所以生产侧根本没有路径
能拿到它。

**为什么所有门禁都没抓到**：`cargo test --lib`、`cargo clippy --all-targets`、
`cargo nextest --lib` 全都开着 `cfg(test)`。**我们前后两套门禁里没有任何一步编译过
"不带测试的 lib"**，而那正是 `cargo build` 要的目标。这一条比它修掉的那个洞更值钱：
凡是 import 上游符号，都要用 `cargo check --lib` 验一次，"测试里能用"不等于"存在"。

**补法**（都做了）：自有 workflow 的 backend job 在 Format check 与 Clippy 之间加一步
`cargo check --manifest-path src-tauri/Cargo.toml --lib`（只 `check` 不 `-D warnings`：这条
要抓的是"编不过"，不是替上游代码的告警负责）；本地验证清单里把 `cargo clippy --lib`（不带
`--tests`）排在 `--all-targets` 前面。判定本身改成用两份**导出的料**复原
（`OFFICIAL_ACCOUNT_CARD_INFIX` 中缀 + `AppType::all()` 登记表 + 后缀 16 位十六进制），不手抄名单，
也接受"比上游略宽"——宽出来的方向是多排除，而排除是安全方向。

**顺带一条同类更正**：`cargo fmt --all -- --check` 当时对我们自己的 `commands.rs` /
`model.rs` / `schema.rs` 报 diff，也就是说那三个文件是带着没格式化的形状提交进去的，而
PROGRESS §3 早先写着"fmt 干净"。原因是我跑的那条命令不带 `--all`。**"我跑过"和"门禁会跑的那条"
不是一回事**，这一条与上面那条是同一个病的两个面。

**同一个病的前端版，2026-12-16 也到账了**：`pnpm format:check` 一跑红 6 个文件，其中 4 个是
上一批（`6597513c9`）提交时就不合 prettier 形状、那批没跑这条门禁带进来的，2 个是拆开关那批
写出来的。这条不是"文档里的一格"：`downstream-guards.yml:91` 与上游 `ci.yml:237` 都跑它，
上一批要是推上去，自有 CI 会在 Format check 那一步直接红。**本批起的固定收尾五条**：
`cargo fmt --all -- --check` · `cargo clippy --lib` · `pnpm format:check` · `npx tsc --noEmit` ·
`npx knip`——每条都要跑**门禁那条**（带 `--all`、不带 `--tests`、就是 workflow 里那行命令），
不是本地顺手那条。归属与逐条查法在 PROGRESS §3。

**English:** the symptom was a green suite and an app that does not build. `cargo test --lib`, `cargo clippy --all-targets` and `cargo nextest --lib` were all green, our own workflow's two backend steps were green, and `cargo clippy --lib` (without tests) failed with `E0432: no is_official_account_card_id in database` — i.e. `cargo build` could not build the application. The reason: upstream gates that re-export behind `#[cfg(test)]` in `database/mod.rs`, `dao` itself is private, and our production `inventory.rs` imported it anyway. Why nothing caught it: every gate we have — before and after — compiles with `cfg(test)` on, so **not one step ever built the lib the way `cargo build` does**. The lesson is worth more than the bug: any time we import an upstream symbol, `cargo check --lib` is the check that proves the symbol exists outside tests. Both fixes landed — a `cargo check --lib` step wedged between Format check and Clippy (plain `check`, not `-D warnings`, because this step polices "does not compile", not upstream's lint output), and `cargo clippy --lib` before `--all-targets` in the local routine. The predicate itself is now rebuilt from two *exported* pieces (the account-card infix plus the `AppType::all()` registry, with the 16-hex-digit suffix constraint) rather than a hand-typed name list, accepting that we are slightly wider than upstream in the safe direction (excluding more). One correction of the same family while we are here: `cargo fmt --all -- --check` reported diffs in our own `commands.rs`, `model.rs` and `schema.rs`, meaning those three were committed unformatted while PROGRESS §3 claimed formatting was clean — because the command I ran had no `--all`. "I ran a check" and "the check the gate runs" are not the same sentence, which is the same disease in a second place. The frontend twin of the same disease landed the next day: `pnpm format:check` went red on six files - four of them committed unformatted by the previous batch (`6597513c9`, which never ran that gate), two written by the switch removal. It is not a cosmetic line: both our own workflow (`downstream-guards.yml:91`) and upstream's CI (`ci.yml:237`) run it, so had that batch been pushed our CI would have failed at Format check. The standing close-out from then on is five commands, each run **as the gate runs it** (`--all`, no `--tests`, the exact line from the workflow): `cargo fmt --all -- --check`, `cargo clippy --lib`, `pnpm format:check`, `npx tsc --noEmit`, `npx knip`.

### 13.21 把开关拆了：一句"这个开关不需要"删掉一整套东西

人看着右栏顶上那颗开关说：**"禁用 provider 池这个开关不需要，要始终保持有 provider 池的状态。"**
这不是删一个 `<Switch>`——那个开关是一把总闸，前后端有一整串东西是为它存在的，
所以这一节的用处是把账列全（将来谁想"再加个开关吧"，先照这张单子往回加）：

| 拆掉的 | 在哪 | 原来为什么在 |
| --- | --- | --- |
| `pool.downstream_enabled` 键 + `pool_enabled` / `set_pool_enabled` | `downstream/mod.rs` | kill switch 的本体，缺键即关闭 |
| `pool_status` / `pool_set_enabled` | `commands.rs` + `lib.rs` 注册 | 开关自己要先画得出来，所以状态读不受闸；写是唯一的启用入口。**命令面 14 → 12** |
| `write_gate` 与各命令头上的 `enabled(&state)` | `commands.rs` | 关闭时读返回空、写拒绝（AC-10.1） |
| `usePoolStatus` / `useSetPoolEnabled` / `poolKeys.status` / `PoolStatus` 类型 / `api.status` / `api.setEnabled` / 各查询头上的 `enabled` 参数 | 前端数据层 | 同上；`enabled` 参数曾遍布每个 hook |
| 顶上那颗 `Switch` + `HoverTip`、`off` 那一态、关闭态说明板 | `PoolRail.tsx` / `poolState.ts` | 五态 → **四态** |
| `pool.enable` / `pool.disable` / `pool.off.*` 文案 | `i18n/pool/{en,zh}.json` | 开关与说明板的话。`off.detected` 那四条没删，**搬进 `empty.*`**（首次运行那句人话仍要说），en 的动词顺手统一成 Import（zh 一直是"收拢"） |
| 两条 msw 惰性默认答案 | `tests/msw/handlers.ts` | 假后端也得跟着改口：十四 → **十二条**，默认从"功能未启用"改成"池存在且为空" |

**接手 NFR-4 的三条**（条条可测，不是口号）：① 没被点的动作不写——启动路径零自动行为；
② 只写我们自己的两张表 + 三个带命名空间的 settings 键，`providers` 行永不直接改；
③ 生效文件只走 I-3 那一个出口。**代价也要说明白**：少了一个"出事先关掉"的现场止血阀，
剩下的止血手段是换回上游版本；而且**建表时机提前了**——读命令现在也 `schema::ensure`
（右栏一挂载就查条目，表不在就是第一屏一个 `no such table`），所以"用户没点过任何开关之前
库里一个字节都不变"这句话换成了"第一次打开应用会建出我们自己的两张表"。写侧仍然不在
启动路径上、仍然不自动跑任何东西。

**收获一：`cargo clippy --lib` 第二次上场就抓到东西。** `schema::installed_version` 的唯一
生产读者是刚被删掉的 `pool_status`，于是它在**生产构建里成了死码**，而 `cargo test --lib` /
`--all-targets` 全都看不见（测试还在用它）。标成 `#[cfg(test)]` 并写明"只有测试在用"这件事
要在不带 `--tests` 的构建里可见——§13.20 那条规矩第一次兑现。同一条规矩还顺手澄清了一处：
`integration_tests` 里那条"新库里没有我们的表"的用例改名为 `..._until_we_use_them`，
因为"用到"现在包含读。

**收获二：搬一颗按钮的位置，在这个仓库里等于改一条上游测试。** "添加供应商"从页头搬进
池头是上次按人的话做的（§13.18），当时页头那颗留着一个恒假条件（池开着时让位）；
开关一拆，恒假变成永真不存在，上游那条 `App.test.tsx` 集成用例就在页头里找不到按钮了。
三个走法（放回页头 / 留在池头并改那条测试 / 两处都给）里人挑了**留在池头**，于是
NFR-1 从 ≤6 提到 ≤7，理由写在 §4.1 第 8 条。真正值钱的那句是流程里的：**凡"把上游的
东西换个地方摆"，落笔那天就要问"上游有没有测试钉着这个位置"**——这次隔了一天，靠测试
变红才发现，而它红的时候已经是一次提交在即的改动了。

**顺带修一处假话**：`pool.onboarded_at` 的注释写着"存在与否决定首次运行那张卡画不画"，
而界面从来不看它（空态判的是 `readableRows > 0`）。注释改回真话。键留着，理由也写进去了。

今天的账：受控触点 **6/7**（`README.md` / `lib.rs` / `App.tsx` / `localeParity.test.ts` /
`msw/handlers.ts` / `App.test.tsx`）；自有占比仍 98.7%；`cargo test --lib downstream::`
**118 passed**（121 条里删了 **7** 条开关用例——`commands.rs` 三条、`mod.rs` 四条；补上 **4** 条：1 条自有键命名空间钉 + 3 条源码核对「哪些命令必须先建表 / 哪一条绝不建表 / 那个开关别再回来」）；前端 pool 那一圈 **6 文件 58** 条、pool+config **56 文件 1522** 条，再加上 `integration/App` 是 **57 文件 1552** 条（那 30 条全绿）。

**English:** the ask was one sentence — "the disable-pool switch is not needed, the pool should always be there" — and it deleted a whole subsystem, so this section is the inventory in case anyone ever wants the switch back: the `pool.downstream_enabled` key plus `pool_enabled`/`set_pool_enabled`; the `pool_status` and `pool_set_enabled` commands (the command surface went 14 → 12); `write_gate` and every `if !enabled` in the read paths; the frontend's `usePoolStatus`, `useSetPoolEnabled`, `poolKeys.status`, the `PoolStatus` type and the `enabled` argument on nearly every hook; the `Switch` and its tooltip, the `off` rail state and the explanation card (five states → four); the `pool.enable`/`pool.disable`/`pool.off.*` copy (four of those strings survived, moved under `empty.*`, because the first-run sentence still has to be sayable — and English now says *Import* where it used to mix Import and Consolidate); and the two MSW defaults (fourteen commands → twelve, "feature off" → "pool exists and is empty"). Three testable rules replace the "off means not deployed" clause: nothing writes unless a hand clicked it, we write only our own two tables plus three namespaced settings keys, and live files still have exactly one author (I-3). The cost is stated in the same breath: there is no on-the-spot kill switch any more (the fallback is reverting to upstream — everything we add is additive), and **table creation moved earlier**, because reads now `schema::ensure` too (a rail that mounts and queries entries against a missing table shows `no such table` on the first screen). "Nothing in the database until someone enables it" became "opening the app the first time creates our two tables"; the write side is still off the startup path. Payoff one: `cargo clippy --lib` — added a day ago for the §13.20 hole — caught `schema::installed_version` as dead code in the *production* build, its only non-test reader having just been deleted; every `--tests`-flavoured gate was blind to it. Payoff two, and the one worth keeping: **moving a button costs a controlled touch.** The yellow "Add provider" had been relocated into the pool head on the human's earlier instruction, with the page-header one left behind a condition that was always false while the pool defaulted to off; delete the switch and the condition is gone, and upstream's `App.test.tsx` — which clicks that button *inside `#content-area header`* — genuinely went red (`Unable to find an element with the role "button"`). Given three ways out, the human chose "keep it in the pool head", so NFR-1 goes 6 → 7 with the reason written up in §4.1 item 8. The lesson is procedural: **any change that relocates something upstream owns has to ask the same day whether an upstream test pins that location** — this one found out a day late, via a red suite with a commit half-written. One lie also got fixed: `pool.onboarded_at`'s comment claimed the first-run card branches on it; the UI never reads it (the empty state looks at `readableRows`). Today's tally: touches 6/7, own-code share still 98.7%, `cargo test --lib downstream::` 118 green (seven switch tests went away — three in `commands.rs`, four in `mod.rs` — and four took their place: one pinning that our settings keys carry our namespace, plus three source-scan tests for "every command touching our tables must build them first", "the one write-free command must never build them", and "the kill switch stays deleted"), 6 files / 58 pool frontend tests, 56 files / 1522 across pool+config, and 57 files / 1552 once `integration/App` (30/30) joins.

### 13.22 中栏那张卡改口说池的话，编辑器换成上游那一扇（D-10 / D-11）

> **更正见 §13.23**：这一节（和上一条提交信息）里"不给 `ProviderForm` 退方言就会白屏"那句 **说重了**——那台表单不会崩。教训与订正在下一节。这一节其余的账不变。


人看真机截图看了三件事，都是同一句话的三个面：**中栏那张投影卡只有「删除」，没有「收回」；
在用中的本来也不该能删；添加供应商要用原版那张界面；进了池之后还得能把输入界面调出来改。**
前两条合成决策 **D-10**（投影卡的动作改口说池的话），第三条合成 **D-11**（编辑器复用上游那张表单，
删掉我们自造的小表单）。存储格式与"实时翻译到各 agent"的实现逻辑按人要求写成了给人读的三张表，
在 §4.14。

**D-10 分两半，贵的不是行为那半。** 分流是免费的——中栏那套回调由 `App.tsx` 自己递给 `ProviderList`，
`onDelete` 里加一个 `isPoolRowId(id)` 分支就够（受控 2 早已花掉）。但**标签**不在我们手里：那颗
菜单是 `ProviderCardActions.tsx` 自己画的，它今天连 `provider.id` 都没收到。三个走法
（`menuItems` 里塞一条 / `ProviderCard` 多传一行 `providerId` / 我们重画整张卡）里挑了第二个：
**一行代码买"这个项目说话的方式"**，代价是 NFR-1 从 ≤7 提到 ≤8（§4.1 第 9 条写的是这笔账，
写在那一行落笔之前）。守卫今天的实测就是 **8/8 满**。

**两处刻意不动，写下来免得被"顺手统一"掉**：① 卡上的「编辑」仍是上游语义——它就是 §4.3 说的那条
"手改留在 agent 那一侧"的出口，改它等于把 override 那条路堵死；② "正在使用中不能删"仍由上游
那两条守卫管（前端 `presentation.ts` 的 `deleteDisabledReason` + 后端 `mode::current::is_referenced`），
我们不重做删除，只做分流。

**D-11 删掉的是我们自己那颗"看起来像但功能小一号"的表单。** 复用是零触点的：`forms/ProviderForm`
的 props 全可注入，我们只 import 它，不改 `AddProviderDialog.tsx` 也不改 `EditProviderDialog.tsx`。
**没走的那条路也记一笔**：外层那颗 `AddProviderDialog` 更"原版"（自带 modeView 分支与预设选择），
但预设那一格在池里没有对应概念，要藏就得加 prop——那是第 9 格。于是今天直接借表单，
预设那一格**根本不存在**，不是被藏起来的。命令面为此 **12 → 13**：新加的 `pool_translate`
一条命令装两个方向（回填走 `project()`、提交前解码走 `codec::read()`），加两条就是两份方言知识（违 I-8）。

**一条差点发出去的崩溃。** `ProviderForm` 对没有方言的 agent 是**直接 throw** 的
（源码里写着 `should not receive`），而 19 家里今天只有 3 家有方言。对话框如果照当前窗口
那家 agent 挂载表单，在 claude-desktop 里点那支笔不是"少个功能"而是白屏。所以表单语言是
**问出来的**（`pool_decide`），而且判定回来之前**不挂载**——晚一点再换语言会重灌表单、
冲掉用户正在打的字。退到"这个协议的老家人"时，界面上方那句话把它说出来。

**往返测试抓到的两件事**（这条测试的存在理由就是抓这两件）：
① codex 的地址在投影时被补成 `…/v1`，回读带回来的就是补过的那一份——幂等（第二遍不再变），
但不是原样，所以期望值**按方言各写一遍**，不取并集；
② `lost[]` 今天对 claude 是空的，对 codex 是 `model_reasoning_effort`、对 gemini 是 `env.GEMINI_MODEL`——
**那两个字段是我们自己的模板写进方言的**，回读时池里没有对应的列，于是这两家每次保存都会提醒一次
"这几个字段留在 agent 侧"。听着烦，但比静默丢掉诚实；接进 `override_json` 是 **T-73**。

**守卫抓到了我自己的一次越界，所以这一段先写它。** 卡片菜单那三条断言我先写进了
`tests/components/ProviderCardActions.test.tsx`——那是**上游的文件**，动它就得登记成第 9 格。
守卫的报错原文是「NFR-1：改到了没登记的上游文件」（上面那句「8/8 满」是**在那次运行之前**写的，
读起来像已经核过，其实没有——同一类错在 §13.20 已经道过一次歉）。两条路：抬到 ≤9，或者把这几条
搬进自有文件。搬。`tests/components/pool/PoolProjectionCardMenu.test.tsx` 里 import 的是同一个组件、
传的是同一组 props，**证的东西一个字没少**，而 NFR-1 停在 ≤8。值得记的是这条守卫的脾气：
它不跟你讨论"测试文件算不算上游"，它只看 diff 里那个路径有没有登记——所以
"只是加几行测试"这句话在这个仓库里也要花格子，除非花在自己的文件里。

**T-70 那个洞是真机跑出来的**：上游的删除只删它自己那张卡，我们的接线毫发无损地留在原地，
于是右栏一直画着"已指派"，中栏却什么也没有。读侧现在逐条回报 `projected`，那一行自己道歉并给一颗
「重新投影」（= 再 `pool_assign` 一次，幂等）。两条纪律：**刻意不是第五态**（四态另有截图与测试钉着，
而这是"某一行数据不一致"，不是"这个 agent 与池的关系"），**刻意不自动补**（自动补 = 替用户决定要不要这一行）。
**T-71** 同源：指派之后中栏那张卡要切一次页才出现，因为我们的失效只覆盖 `["pool", …]`，
漏了上游那把 `["providers", appType]`。**T-68**（中栏计数条）一并落地。

今天的账（全部实测）：守卫 **8/8 满**，上游新增 454 行、自有 16191 行（还没算这批文档）= **97.3%**，算上文档 98.6% 上下——终值不写死，跑一行 `node scripts/downstream-guards.mjs` 就有；`cargo test --lib downstream::` **125 passed / 0 failed**
（+6：`commands.rs` 三条往返与拒绝码，`integration_tests.rs` 三条真库行为）；`cargo fmt --all -- --check` ·
`cargo clippy --lib` · `tsc --noEmit` · `prettier --check` · `knip` 全清（knip 抓到 `translateRefusalCode`
是个没人用的导出，改成一处用它，而不是删掉它）；前端（搬进自有文件之后重跑）`tests/components/pool` **5 文件 47 条**、`pool + config + lib` **88 文件 1751 条**、
`components + hooks + utils` **275 文件 3313 条**、`integration + contexts + i18n + icons + tray-panel + types`
**12 文件 153 条**，三批各自全绿。中间有一次同样的 `components + hooks + utils` 跑出 **5 红**，
命令原样重跑就 3312/3312 全绿——那 5 条的文件名这次没留下，所以只能说"与 §13.11 同一类"，
不能说"与本批无关"。两条新踩的坑记下来：**这套测试机器跑出来的界面是中文**（OS locale），
所以断言里写死英文句子会在别人机器上红、写死中文句子在这台机器上红——钉"说了哪句话"要两种语言各写一遍；
`App.test.tsx` 里的 `ConfirmDialog` 是替身，它丢掉 `confirmText`，标题与按钮文案的覆盖只能落在组件测试里。

**English:** the human looked at the live window and made three observations that are one sentence said three ways: *the projected card only offers "delete", never "unassign"; something in use should not be deletable in the first place; adding a provider should use the original form; and once an entry is in the pool, the form has to come back for editing.* The first two became decision **D-10** (the projected card speaks pool language), the third became **D-11** (reuse upstream's form, delete our mini-form). The storage format and the translation-to-each-agent logic were written up as three tables for a human reader in §4.14. D-10 splits, and the expensive half is not the behaviour: routing is free, because `App.tsx` hands the centre column's callbacks to `ProviderList` and one `isPoolRowId(id)` branch does it — but the *label* is not ours, it is drawn by `ProviderCardActions.tsx`, which never even received `provider.id`. Of the three ways out, we took "`ProviderCard` passes one more prop": **one line buys the way this project talks**, and it moves NFR-1 from ≤7 to ≤8 with the argument written into §4.1 item 9 *before* the line was written. The guard's measured number today is **8/8, full**. Two things deliberately did not change, recorded so nobody "tidies" them: the card's *Edit* keeps upstream's semantics — it is §4.3's exit for hand edits on the agent side — and "cannot delete what is in use" stays upstream's own pair of guards; we only route, we do not re-implement deletion. D-11 deleted our own "looks similar but does less" form. The reuse costs zero touches because every prop of `forms/ProviderForm` is injectable: we import it and touch neither `AddProviderDialog` nor `EditProviderDialog`. The road not taken is on record too — the outer `AddProviderDialog` looks more like the original, but its preset picker has no pool counterpart, and hiding it would need a prop, i.e. slot 9; so the picker simply **does not exist** here rather than being hidden. The command surface grows **12 → 13** for one command carrying both directions (encode via `project()`, decode via `codec::read()`), because two commands would mean two copies of dialect knowledge (I-8). One crash nearly shipped: `ProviderForm` **throws** for agents without a dialect ("should not receive"), and only 3 of 19 agents have one — so mounting the form in the current window's agent would give a white screen in claude-desktop, not a missing feature. The form's language is therefore *asked* (`pool_decide`) and the form is **not mounted** until the answer arrives (re-labelling mid-typing would wipe the user's input); when we fall back to a wire's home agent, the copy above the form says so. The round-trip test earned its keep twice: codex's address comes back normalized to `…/v1` (idempotent — the second pass does not drift — but not identical, so expectations are written per dialect instead of unioned), and `lost[]` is empty for claude but `model_reasoning_effort` / `env.GEMINI_MODEL` for codex / gemini — **fields our own template writes into the dialect**, which the pool has no column for, so those two agents get a "these fields stay on the agent side" note on every save. Annoying, honest, and scheduled as **T-73**. The guard caught one of my own overreaches, so this section starts with it: the three card-menu assertions first went into `tests/components/ProviderCardActions.test.tsx` — an **upstream file**, which would have made it slot 9. The violation said it plainly ("NFR-1: touched an unregistered upstream file"), and the "8/8 full" written above was written *before* that run, which reads like a checked claim and was not (the same species of error §13.20 apologised for). Two ways out: raise the budget to 9, or move the assertions into our own file. We moved them. `tests/components/pool/PoolProjectionCardMenu.test.tsx` imports the same component with the same props, so **nothing is unproved** and NFR-1 stays at ≤8. The point is the guard's temperament: it does not argue about whether a test file counts as upstream, it only asks whether the path in the diff is registered — so "it is only a few lines of tests" costs a slot here too, unless you spend it in your own file. **T-70** came from the live run: upstream's delete removes only its own card, our wiring survives untouched, and the rail kept drawing "assigned" over an empty centre column; reads now report `projected` per row, that row apologises and offers *Re-project* (one more idempotent `pool_assign`) — deliberately **not** a fifth rail state and deliberately **not** auto-healed. **T-71** is the same family: the new card only appeared after switching pages because our invalidation covered `["pool", …]` and missed upstream's `["providers", appType]`. **T-68** (the centre-column count strip) landed with it. Today's measured tally: guards 8/8 at 8/8 slots, 454 upstream-added lines against 16,191 own (97.3% before this batch's docs, ~98.6% with them - the live number is one command away, so it is not hard-coded here); `cargo test --lib downstream::` **125 passed / 0 failed** (+6: three round-trip and refusal-code tests in `commands.rs`, three real-database behaviours in `integration_tests.rs`); `cargo fmt --all -- --check`, `cargo clippy --lib`, `tsc --noEmit`, `prettier --check` and `knip` all clean (knip caught `translateRefusalCode` as an unused export; the fix uses it in one place rather than deleting it); frontend **5 files / 47** for the rail component tests and **88 files / 1751** for pool+config+lib, **275 files / 3313** for components+hooks+utils, **12 files / 153** for integration+contexts+i18n+icons+tray-panel+types, each batch green. An earlier identical run of the middle batch showed **5 reds** that went green on a re-run of the exact same command; the file names were not captured, so all this entry can claim is "the §13.11 family", not "unrelated to this batch". Two traps worth writing down: **this machine renders the UI in Chinese** (OS locale), so an assertion hard-coded to the English sentence goes red elsewhere and one hard-coded to Chinese goes red here — pin *which sentence is said* with both languages; and the `ConfirmDialog` inside `App.test.tsx` is a stub that drops `confirmText`, so title and button copy can only be covered by component tests.


### 13.23 编辑态的模板那一格：开关查清了，人决定不花钱（外加两处我说过的话要说错）

人这一批提了两条：**编辑 provider 时要沿用"添加"那套厂商模板 / 自定义模板的输入界面**；
**界面文字顺手改英文，对话用中文**。

**先说"顺手"那条：改的是兜底，不是语言。** 我们自己的文件里 22 处内联 `defaultValue` 从中文换成英文
（`PoolImportDialog` 16 / `PoolRail` 6 / `WindowControls` 1），并且**逐句与 `src/i18n/pool/en.json` 对齐**——
同一句话不许有两个版本（兜底句和 bundle 里的句子差一个破折号，就等于私下抄了一份，迟早各改各的）。
`App.tsx` 里另有 21 处中文兜底，**没动**：那些行是上游的（Pi / OMO / 迁移 / 排序），改它们 = 替上游决定文案，
而守卫只看路径不看行数，自有占比还会因此被稀释。语言本身按人的选择**随系统**：解析链是
`localStorage["language"]` → 系统语言 → 后端 `settings.language`，所以改 `DEFAULT_LANGUAGE = "zh"` 那一行
**影响不到已经存过偏好的窗口**——"把代码默认值改成英文就能让你这台变英文"这句话是假的，
谁下次再说它，先来看这行。要看英文：设置 → 语言，点一次，走的是应用自己的写入路径。

**再说模板那条：先查开关，再报价，人说不买。** 通用表单里那台选择器写的就是
`presetSelector = !initialData && <ProviderPresetSelector/>`（`ProviderForm.tsx:2795`）。也就是说
"添加供应商沿用原版模板界面"**今天已经成立**，用的是上游那台机器；而编辑必须带初值回填，同一道门
就把模板关掉了。要留住 = 一个默认关闭的 prop + 另外两处 `!initialData`（`:1024` / `:1250`）一起放开
= 第 9 格（8/8 满）。0 触点的替代（自己渲染 `ProviderPresetSelector`）不干净：`presetEntries` 的 id 是
预设数组的**下标**，`AddProviderDialog` 与 `useProviderCategory` 都按下标回查，抄一份迟早错位。
人定：**不买**。今天换厂商模板走两步——新增一条（有模板）+ 把旧的收回。决定进 §11 D-12，翻案 = 1 格（T-75）。

查的过程里挖出两件没写下来就会变成"以为"的事：**(a)** 这条门只是**通用表单**的，
kimi / qoder / copilot / claude-desktop 有各自的分支、各自渲染自己的选择器（`KimiProviderForm.tsx:397` 等）——
我们今天的三门方言（claude / codex / gemini）都走通用表单，加第四门时要回来对一遍。
**(b)** 回填失败时（这家 agent 表达不出条目 → `pool_translate` 拒）`initialData` 也是 `undefined`，
于是**编辑态反而露出模板机、表单却是空的**。今天不拦（不点保存什么都不写，上方那句红字把话说完），
但加了一条用例把它钉住：将来谁拿"编辑态没有模板"当不变式去改上游，那条会先红。

**两件我说过的话要说错，在这里认**：

1. §13.22 与上一条提交信息里我写"`ProviderForm` 对没有方言的 agent 直接 `throw`，不退方言就白屏"。
   **读宽了。** `ProviderForm` 在 `:412-427` 按 `appId` 分发给各家自己的表单（claude-desktop 有
   `ClaudeDesktopProviderForm`），唯一的 `throw` 在 `:453`，是 claude-desktop 落进通用表单时的**不可达守卫**。
   不退的真实后果是**空表 + 假话**：没方言 → `pool_translate` 拒 → 没东西回填，而字段名说的是另一个 agent 的话。
   退这一门语言仍然必要，所以**代码逻辑一行没改**，改的是说它的三处注释与那条用例的名字。
   错因值得单独记：我说"会崩"之前只 grep 了 `throw`，没读那个组件的**入口分支**。教训——断言"会崩"要读分发，
   不是读报错文案。
2. 同一节我还写过"预设那一格因此根本不存在"。也不准：新建时它在（就是上游那台），只有编辑时被关闭。

**守卫又抓到我自己一次，连着第二批，同一条。** 那"23 处"里有一处在
`src/components/shell/WindowControls.tsx`，而 `src/components/shell/` **不是我们的目录**——
`OWN_PATH_PATTERNS` 那 12 条里压根没有 `shell`，那颗文件是上游的（上游 `fe99cae4e` 就带着它）。
守卫原样报「改到了没登记的上游文件」，那一行已撤回，实数 22。上一批我记过这条守卫的脾气
（它不跟你讨论"只是加几行测试"算不算上游），这一批我又**没查表就动手**：脑子里装的是
"shell 那排是我们这轮新加的"，手里就没去数 `OWN_PATH_PATTERNS`。事实是这轮从没改过 `shell/`，
`AppGlyph.tsx` 之类只是我们 import 的上游件。**同一课第二次交学费**，值得写死一条纪律：
**动任何 `src/` 下的文件之前，先在 `scripts/downstream-guards.mjs` 的自有路径表里 grep 那个目录**，
不要凭"这是我们做的界面"这种印象。守卫量的是分支尖端，撤回前那次运行照旧看不见未提交的改动
——这也是为什么每次都是"提交之后才红"。

**测试**：`PoolRail.test.tsx` 里那颗表单 stub 现在把 `initialData` 传没传暴露成 `data-initial`——
新建必须 `none`（模板在）、回填成功必须 `yes`（模板被关）、回填失败必须 `none`（露出模板机）。
为什么钉这三条：这道门是**上游的内部语义**，界面上没有任何东西会说"你刚把模板机弄没了"；
哪天我们"顺手"在新增时也塞一个空对象当初值，那台机器会整台静默消失。

今天的账：守卫仍 **8/8**（这批一格没花，自有占比不变）；前端 `tests/components/pool` **5 文件 48 条**、
`WindowControls + FullScreenPanel + ModalDragStrip + FirstRunNoticeDialog` **4 文件 47 条**全绿；回归面 `components + hooks + utils` **275 文件 3314 条**、`config + lib` **83 文件 1704 条**全绿；
`tsc --noEmit` 与 `prettier` 全清。本地提交，**未推**（A-10）。

**English:** two asks this batch — *editing should reuse Add's vendor-template form* and *make the UI copy
English while you're in there*. The second was answered at the fallback layer only: 23 inline `defaultValue`
strings in our own files went English and were aligned **word for word with `en.json`** (a fallback sentence
that differs from the bundle by one em dash is a silent second copy of a sentence). The 21 Chinese fallbacks in
`App.tsx` are upstream's lines and were left alone. Language itself still follows the system, per the human's
call — and the claim "flip `DEFAULT_LANGUAGE` and your window turns English" is false, because the resolution
order is `localStorage["language"]` → system locale → backend `settings.language`, and a window that already
stored a preference never reads the constant. On templates: the gate is `presetSelector = !initialData && …`
(`ProviderForm.tsx:2795`), so Add already shows upstream's real picker and Edit hides it because it must
prefill. Keeping it in Edit costs a 9th controlled touch (plus the two other `!initialData` sites);
re-implementing it is worse (preset ids are array indices other code looks up). The human said don't buy it:
two steps today — create with a template, unassign the old one (D-12 / T-75). Digging it up surfaced two facts
that would otherwise stay folklore: the gate belongs to `ProviderFormFull` only (per-agent forms render their
own selector), and when the prefill itself fails the edit dialog *does* show the picker over an empty form —
now pinned by a test instead of by an assumption. And two sentences I had written were wrong: the form does
**not** throw for dialect-less agents (`:412-427` dispatches per agent; the `:453` throw is an unreachable
guard), so the real cost of not falling back is an empty form plus labels in another agent's words, not a white
screen; and "the preset slot simply doesn't exist" was wrong too — it exists on Add. Logic unchanged in both
cases; the comments and one test name now say what's true. The lesson is specific: before claiming "this
crashes", read the component's dispatch, not its error string.

### 13.24 池与 agent 解耦（D-14）· 两步新建与模板身份（D-13）· 这一批的四次真红

这一批落地的是人定的两条：**D-13**（新建先选厂商模板再填表，模板建时记下、编辑不换）与
**D-14**（右栏是池自己的视图；池头那颗「添加供应商」落池不落中栏）。

**右栏现在不收 `appType`。** 它读的是新加的 `pool_all_assignments`（全部接线，逐行带
`projected`），所以切 agent 时它一个字节都不变；每行画持有者，指派与收回都显式选 agent。
编辑对话框说哪门方言也改了口径：由**这条的协议**决定（`anthropic → claude`、`openai_* → codex`、
`gemini_native → gemini`），不再问"当前 agent 说不说得通"。`pool_decide` 那条查询从对话框里
拿掉了——它现在只归中栏与指派菜单。

**命令面 13 → 14**，多出来的就是那一条只读命令。它顺带带回了两个 dao 函数（我先停了子代理、
撤了它写到一半的东西，后来想清楚"19 次读不如一次读"又捡回一半——`pool_decide_many` 没要）。
**撤掉又捡回来的东西要写下来**，否则下一个人会以为它从来没存在过。

**四次真红都是这一批自己撞出来的，一条条写在这里：**

1. **我把注释写进了 JSX 子节点。** `App.tsx` 里我写了 `// 右栏是…` 然后 `<PoolRail />`——JSX
   子节点里的 `//` 不是注释，是**文本**，prettier 把它排成三行，照原样会画到界面上。
   守卫 `tests/config/localeParity.test.ts` 的 `has no CJK text in JSX` 当场红了。这条守卫存在的
   理由就是它；这次是我第一次被它抓到。
2. **新集成用例漏了 `#[serial]`。** 同文件其余用例都靠 `isolated_home()` 串行，漏了它就并发改
   HOME，于是**别人的刹车断言**（"HOME 隔离没生效——再往下跑就会写真实用户目录"）红了。
   那条红不是别人的 bug，是我的用例把它撞出来的；补上 `#[serial]` 即绿。
3. **步骤机的退路在 Radix 的 portal 下早判了一拍。** `DialogContent` 是 portal 出去的，比父组件
   的 effect 晚一拍挂载，所以 `open` 翻真的那一拍选择器还没登记、退路就把步骤推到了第 2 步——
   "先选厂商"直接没了。判据从"表单该挂"改成"**host 真的挂上了**"（`host !== null`）；
   上游那台外壳没有这层 portal，所以它只看计数就够了。
4. **"点不动的那一家"断言写错了判据。** Radix 的菜单项点不动时给的是 `aria-disabled` +
   `data-disabled`，不是 `disabled` 属性；`toBeDisabled()` 只认后者。改断言，不改组件。

**数字**：`cargo test --lib downstream` **128 passed / 0 failed**（+1）；`cargo clippy --lib` ·
`cargo fmt --all -- --check` 无警告；`tsc --noEmit` · `prettier --check` · `knip` 干净；前端
`tests/components/pool` **5 文件 62 条**、`components + hooks + utils` **275 文件 3328 条**、
`config + lib + integration + …` **95 文件 1857 条**全绿。守卫仍是 **8/8**（这批一格没花）。
本地提交，**未推**（A-10）。

**English:** D-13 (create = pick a vendor template first, then fill the form; the template identity
is written once at creation and `update_entry` does not even read it) and D-14 (the rail is the pool's
own view: it takes no `appType`, reads the new `pool_all_assignments` command, and both assign and
unassign pick an agent explicitly; the rail's add button now opens the pool dialog, so an entry lands
in the pool instead of a private provider row in the centre column). The centre column is unchanged -
it was always an agent's view, so its count strip stays per-agent. Command surface 13 to 14. Four real
reds, all self-inflicted and all worth keeping: a `//` comment inside JSX children is *text* (the
`has no CJK text in JSX` guard caught it before it shipped); a new integration test without `#[serial]`
tripped another test's "HOME isolation did not take" brake; the two-step fallback fired one commit too
early because Radix portals the dialog content (fixed by waiting for the step host to mount); and a
wrong assumption that Radix menu items use the `disabled` attribute. One thing was reverted and then
half-resurrected - a stopped subagent's `pool_decide_many` stayed out, its `all_assignments` came back
as the reason for command 14 - and that is written down so nobody later assumes it never existed.

### 13.25 原版的整页 + 我们的提交（D-15）· A 版留下的三个洞

人看了真机，说我们那个弹窗"不够完善"，要**直接用原版的页面**，并提醒"选好供应商、填完基础信息后
是要存进池的，不是直接给 agent"。查下来这件事比想的省：**原版两个页面本来就收 `onSubmit`**
（[AddProviderDialog.tsx:45](../src/components/providers/AddProviderDialog.tsx#L45)、
[EditProviderDialog.tsx:35](../src/components/providers/EditProviderDialog.tsx#L35)）——页面自己一个字都不写，
写不写、写到哪儿由调用方说了算。所以池把原版整页挂起来，只把提交换成"解成统一语言 → 写池"
（[usePoolEntrySink.ts](../src/components/pool/usePoolEntrySink.ts)），**上游一行没改**。

于是自造的那个弹窗、它的两步外壳、顶部那条"模板在首次创建时确定"一并删掉了：D-13 那一版的
"两步"本来就是复刻上游的步骤机，现在用的是上游自己那台；"模板条"是我们画的，原版页面里本来就有
`PresetBar`。**复刻的东西被原件换掉，是这一批最值的一件事。**

失败要抛：原版页面是"提交成功才关"，所以解码被拒、写入失败时 sink 抛出去，门留在原地、用户填的
东西还在，只弹一句人话。

**A 版留着三个洞，人定"先 A 后 B"：**

1. **「统一供应商」那一类不进池。** 它是唯一绕过 `onSubmit` 的路：点下去开的是上游自己的
   universal 表单。也就是说 A 版里"点了一个分类、结果没进池"仍然可能发生——这正是人这次要消灭的
   事，所以 B 版第一件事就是关掉它。
2. **模板身份记不下了。** 原版交出来的 payload 里没有 `presetId`（它只把 `presetCategory` 变成
   `category`）。这不是"忘了传"，是那一格压根不在 payload 里——**D-13 那条"模板在首次创建时确定"
   在 A 版因此失效**。有一条用例把这件事钉在原样上，免得下一个人以为它在工作。
3. **claude 那一页会读 live 算 `claudeLiveBase`**，保存前可能走冲突流程。池不写任何生效文件，
   这条路要么验一下不挡路，要么 B 版里关掉。（编辑页没这个问题：`EditProviderDialog` 本来就有
   `isProxyTakeover`。）

**这批撞到的两件小事**：我把 `pool.add`（原来是一句"添加到池"，D-14 撤了那条链接）改成了对象，
`poolBundle.test.ts` 里那条"同屏按钮标签互不相同"盯的三个键已经不存在（表单换成原版之后，
按钮文案来自上游 locale），改成盯同一行上并排的三颗（指派 / 收回 / 编辑）；另一条是我自己写错的
断言——编辑提交时解码收到的是**预填的那份**配置（条目自己的地址），我写成了另一份。

**数字**：`cargo test --lib downstream` **128 passed / 0 failed**（这批没动 Rust）；
`tsc --noEmit` · `prettier --check` · `knip` 干净；前端 `tests/components/pool` **5 文件 60 条**、
`components + hooks + utils` **275 文件 3326 条**、`config + lib + integration + …` **95 文件 1857 条**
全绿；守卫 **8/8**（这批一格没花）。本地提交，**未推**（A-10）。

**English:** the human looked at our own add dialog on the real window and said it was not good enough -
use the original page, and remember that what it produces lands in the pool, not in an agent. It turned out
that is cheaper than expected: both original pages already take an `onSubmit` prop, so the pool mounts them
as-is and only swaps the submit for "decode the dialect into the pool's unified fields, then write the pool"
(`usePoolEntrySink`). Zero touches; our hand-rolled dialog, its re-implemented two-step machine and the
"template fixed at creation" strip are gone - the copy was replaced by the original. Failures throw, because
the original page only closes after a resolved submit. Version A leaves three holes (universal providers
bypass `onSubmit` and never reach the pool; the payload has no `presetId`, so D-13's template identity is
void in A; the claude page still reads live config and may run the conflict flow) and the human chose
"A first, B if it hurts" - B is one default-off prop on `AddProviderDialog` (T-78).

### 13.26 指派一键给当前 agent（D-16）

D-14 把指派做成了「指派给 ▾」菜单，人用下来一句话："指派按钮不应弹出选择列表，应该直接指派给当前左侧
选中的 agent"。照做：**「指派」一颗按钮、一次点击，对象就是左栏选中的那家**；接不了时禁用并把理由写在
提示里，已经持有时也禁用并说明。「收回」保持选持有者——收回的对象常常不是当前这家。

于是右栏里**随 agent 变的只剩这一颗按钮的对象**；列表、持有者、计数仍与 agent 无关（D-14 的承诺没动）。
菜单没了，`usePoolDecisions`（一次问 N 家判定的那条查询）也就没人用了，一并删掉——不留没人调的东西。
`downstream/screenshots/d14-assign-menu-with-reasons.png` 那张图因此变成历史图（和五态那批一样），
README 里标了。

三条用例钉住：一键指派给当前 agent 且**没有菜单**；当前 agent 接不了时按钮禁用、理由在 accessible
name 里；当前 agent 已持有时禁用并说明。

**English:** the assign button no longer opens a picker - one click assigns to the agent selected in the
left rail (D-16). Blocked and already-held cases keep the button visible but disabled, with the reason in
its tooltip / accessible name. Unassign still picks a holder, because the one you want to unassign is often
not the agent you are looking at. The only thing in the rail that still varies with the selected agent is
that button's target; the list, the holders and the counts stay agent-independent (D-14). The now-unused
`usePoolDecisions` hook went with the menu, and the menu screenshot became a historical one.

### 13.27 指派的顺序写反了，接线成了假的（T-25b 落地 · T-70 的另一半）

真机现象：给 Codex 指派一条 anthropic 条目，右栏说「Codex 的那份副本被删掉了 · 重新投影」，
而**中栏里没有那张卡**。库里查出来是两件事叠在一起：

```
provider_assignment:  pool-b987…(DeepSeek) → codex     ← 接线在
providers:            codex 下只有 codex-official        ← 那一行压根没有
```

**第一件：指派先写接线、再投影。** 协议不匹配时投影被拒（那时是 `needsRouter`），接线却已经落库——
库里于是自相矛盾："已指派"却没有副本。§13.1 那句"被拒的组合在**任何写入发生之前**就被拒"是这个
顺序的唯一依据，之前写反了。现在指派**判定先行**：不可指派的组合一个字节都不写，接线也不写。

**第二件：读路径把"接线在 + 行不在"一律按 T-70 画成"被删掉了"。** 可这里的东西**从来没建出来过**，
说"被删掉了"是撒谎；而那颗「重新投影」会再撞一次同样的墙。读路径现在多报一个事实：
`ever_projected`（接线行上的指纹在不在——`model.rs` 里那句话"`None` = 从未投影"本来就是现成的）。
投影过又没了才叫"被删掉了"；一次都没成功过就说"还没投影出来过"。

**T-25b 随之落地**：路由投影真的写出那一行。标记就是**上游协议串本身**——
`meta.apiFormat = entry.wire.as_str()`（§13.12 的登记表就是这么写的）：上游读它决定路由怎么改写协议
（`codex_provider_uses_anthropic` 那一族），前端读它决定这张卡要不要经本地路由（`providerNeedsRouting`）。
写出去的那一行描述的是**真上游**，不是路由器地址——路由器地址是设备本地状态，不进这一行，所以这一行
在中栏里就是一张普通的卡。

`needsRouter` 这个状态的意思跟着变：不再是"什么都没写"，而是"**写好了，但它要经本地路由器才生效**"。
右栏因此多画一行「X 的那一份要经本地路由器」，并给一颗**显式**的「接入本地路由」——§13.12 那句
"接管路由指针要一次点击"照旧算数，所以这一步不自动做，它走上游那条命令
（`set_proxy_takeover_for_app`），我们只调不改。

中栏为什么会有那张卡：中栏读的就是 `providers` 表，T-71 的失效早就接好了。之前没有卡，**是因为那一行
压根没写出来**，不是界面没刷新。

新测试钉住：不可指派的指派不写接线（连接线也不留）、路由投影写出那一行（带协议标记、行里没有
路由器地址）、`ever_projected` 的两种语义各归各的桶、路由投影那一行带标记而直连那行不带、判定结果与
判定表对不上时开发构建当场炸。

**验证**：downstream 那 132 条全过（这一批新增 6 条、改写 1 条；改前是 127 条）；`cargo clippy --all-targets -- -D warnings` 干净；
`cargo fmt --all --check` 干净；前端全量 5435 条全过；守卫脚本绿（受控触点 8/8 未动，自有行占比 97.5%）。
整 crate 那一趟：**5723 通过 / 2 失败**，那两个失败是 §13.7 早就记着的 Windows symlink 权限
（os error 1314，需要 Developer Mode 或管理员），与本批无关。

> 顺带记一笔本机的环境坑：**带着 `HTTP_PROXY/HTTPS_PROXY/ALL_PROXY`（指向 127.0.0.1:7897）跑那一趟时，
> `proxy::server` 的六个用例会红** —— reqwest 把测试自己的本地请求也带上了系统代理，于是连到
> `127.0.0.1:1` 被拒。去掉这三个变量它们全过。CI 上没有这些环境变量，所以那边是绿的。

**遗留**：老版本留下的假接线（接线在、行不在、指纹不在）还躺在库里。界面现在会说实话（"还没投影出来过"
+ 一颗「重新投影」），点一次就补上；或者「收回」把它解掉。我们**不自动清**——替用户决定删哪一行不是
我们的选项（同 §13.12 的那条纪律）。

**English:** the assign path wrote the wiring before projecting, so a refused pair left a wiring with no
row behind it, and the read path reported that as "the copy was deleted" (T-70) - a diagnosis that was
simply false, and whose "re-project" button led back to the same wall. Assign now decides first and
writes nothing at all when the pair is refused; the read path reports `ever_projected` so "deleted" and
"never projected" stop sharing one sentence. T-25b lands with it: routed projection writes the row with
`meta.apiFormat` = the entry's wire, describing the real upstream (not the router address, which is
device-local state), so the card really shows up in the centre column. `needsRouter` now means "written,
but served through the local router", and the rail offers one explicit "attach to the local router"
action - taking over the route pointer still takes a click (§13.12).

### 13.28 真机复验：新 exe 起来，两条假接线当场补上（中栏终于有那两张卡）

§13.27 落地之后，重建并重启了 dev 实例（`identifier` 换成 `com.ccswitch.desktop.dev`，`CC_SWITCH_TEST_HOME`
指到 `%TEMP%\ccswitch-devhome`，所以它和系统里那个原版各写各的库），然后在真窗口里把这件事走了一遍。

**先看右栏**：DeepSeek / Kimi 那一行现在说的是「Codex 的那一份**还没投影出来过**」，不是「被删掉了」；
那颗「重新投影」也真的在了。Demo Vendor 那一行说的是「要经本地路由器」，配一颗「接入本地路由」——
它投影过，所以没有「重新投影」。

**点两下「重新投影」**（DeepSeek、Kimi 各一下）之后，库里长出的是这两行：

```
providers:
  pool-b987…(DeepSeek)  app_type=codex  meta={"apiFormat":"anthropic"}
      config: base_url = "https://api.deepseek.com/anthropic"     ← 真上游
      settings_config 里没有 127.0.0.1                            ← 路由器地址不进这一行
  pool-2138…(Kimi)      app_type=codex  meta={"apiFormat":"anthropic"}
```

接线行的指纹也填上了（`projected_hash` 不再是 `None`）。**中栏于是有那两张卡了**——Demo Vendor、DeepSeek、
Kimi 三张并排，每张都带「需要路由」的角标和那句「这张卡只能经路由使用：终端会直连卡上的地址，拿不到路由
提供的凭据和格式转换」。这正是 §13.27 那句"中栏为什么会有那张卡：中栏读的就是 `providers` 表"。

**顺手在真机上又看见一处自相矛盾**：状态条说「**有 0 条**需要看一眼」，而栏里的状态明明是 attention。
原因是计数只把 `missing` 和 `drifted` 加了起来，忘了 `notProjected`——状态判了要人看一眼，计数却当没这回事。
现在计数是 `union(missing, notProjected)` 再加 `drifted`（同一条池条目两种毛病只数一次）。钉在用例里。

**验证**：`tests/components/pool/PoolRail.test.tsx` 26 条全过（新增 1 条钉计数）；前端全量 **5436 条全过**
（比 §13.27 那趟多 1 条，就是新钉的那条）；守卫脚本绿（受控触点 8/8、自有行占比 97.5%）。真机证据：
本段写的每一句都是窗口里读出来的（UIA 自动化 dump + 直接读 dev 库），不是推出来的。

**遗留**：三张卡都还要经本地路由器才生效——「接入本地路由」这一步**故意没有自动做**（§13.12：接管路由
指针要一次点击）。点它走上游那条 `set_proxy_takeover_for_app`，我们只调不改。

> 这一步在**这台机器上**我们没有替用户按：系统里那个原版正占着 `127.0.0.1:15721`
> （`netstat` 看得到 LISTENING 的 PID 32088），dev 实例再按下去就是两个实例抢同一个端口。
> 这是"两个实例并存"那一串共享资源里的一条，和协议无关。

截图： [`screenshots/d25b-routed-projection-in-centre.png`](screenshots/d25b-routed-projection-in-centre.png)
（中栏三张卡，每张带「需要路由」；右栏三条接线，每条一句「要经本地路由器」+ 一颗「接入本地路由」）。

**English:** the new dev exe came up (isolated home + its own identifier, so it does not touch the installed
original's files), and the rail now says "never projected" instead of "deleted" for the two stale wirings.
Clicking "re-project" on each of them wrote the codex rows with `meta.apiFormat` = the entry's wire and
`base_url` = the real upstream - no router address in the row - and the centre column finally shows the
DeepSeek and Kimi cards next to Demo Vendor, each tagged "needs the router". One more contradiction surfaced
while watching it: the state line read "0 entries need a look" while the state was attention, because the
count forgot the never-projected bucket; it now counts the union of "missing" and "never projected" plus the
drifted ones. The three cards still need the local router to serve traffic - attaching the route pointer
deliberately stays one explicit click (§13.12).

### 13.29 「收回」也改成一键给左栏当前选中的 agent（D-17）

真机现象：行上的「收回」是「收回 ▾」菜单，得点开再挑一家；人指出 agent 就是左栏选中的那个。
这和 D-16 对「指派」说的是同一件事，所以同一个形状：**不弹列表，一键作用于当前 agent**。

改动只在 `PoolEntryGlobalRow.tsx` 一颗按钮上：

- 当前 agent 持有（`enabled` 的持有者里有它）→ 可点，`aria-label` 是「从 X 收回」
  （`pool.row.unassignFromCurrent`），点了直接 `pool_unassign` 那一家；
- 没有持有（含接线停用 `enabled = false`）→ 禁用，提示说「X 没有持有这条」
  （`pool.row.notHeld`）；
- 别的 agent 拿着时同样禁用——持有者徽标一直逐家列着，信息没有丢。

`UnassignMenu` 与它那几个 `DropdownMenu*` 引用一并删掉。文案：`pool.row.unassignFrom`
（「从…收回」）成了孤儿键，删；新加 `row.unassignFromCurrent` 与 `row.notHeld`，en/zh 对齐。
三段注释（`PoolEntryGlobalRow` 文件头、`PoolRail` 文件头、`PoolRailProps`）里 D-14 那句
"指派与收回都要显式选 agent"改成："动作的对象是当前 agent，列表、持有者、计数仍与 agent 无关"。

**0 受控触点、命令面不变**（只动我们自己的组件、bundle 与测试）。

**验证**：真机（重启 dev 实例后 UIA dump）：三条条目上那颗按钮都读作「从 Codex 收回」，菜单没了；
切到 Claude Code 后三颗都读作「从 Claude Code 收回 — Claude Code 没有持有这条」（禁用），切回 Codex
恢复。截图 [`screenshots/d17-unassign-one-click.png`](screenshots/d17-unassign-one-click.png)。
`tests/components/pool/PoolRail.test.tsx` **27 条全过**（改写 2 条：收回一键、没持有时的禁用与理由；
原「停用的持有者不进回收菜单」改成「当前 agent 不算持有」）；前端全量这一趟在本机被无关文件的
超时打红（§13.11 的老毛病，逐条见 §13.30 末尾）；`pnpm typecheck`
干净；守卫脚本绿（受控触点 8/8、自有行占比 97.5%）。

**English:** the row's "收回" (unassign) was still a dropdown listing the real holders. The user pointed out
that the agent is simply the one selected in the left rail - the same point as D-16 for assign - so it is
now a one-click button on the current agent: enabled when that agent holds the entry, disabled otherwise
with a tooltip saying so (including a disabled wiring). The holder chips still list every holder, so no
information is lost. `UnassignMenu` and its dropdown imports are gone; the orphan key `row.unassignFrom`
is replaced by `row.unassignFromCurrent` and `row.notHeld`. Zero controlled touches, no command changes.

### 13.30 Hermes 能指派了；池行加上图标、去掉行下提示（D-18 / D-19）

人切到左栏的 Hermes 之后看到三行「指派」全是灰的。查下来不是 bug 而是**设计里的空白**：
池只登记了 claude / codex / gemini，其余 16 家 `CAPABILITY_UNKNOWN` 显式拒。这次把 Hermes 登记进去
（D-18），并顺手照人说的改了两处行样式（D-19）。

**Hermes（D-18）**——四处一起：

- `decide::native_wires("hermes")` = `anthropic` / `openai_chat` / `openai_responses`，对应 Hermes 自己的
  `api_mode` 枚举（`anthropic_messages` / `chat_completions` / `codex_responses`，`hermesProviderPresets.ts:57`）；
  `bedrock_converse` 与 `gemini_native` 没有对应，继续拒。
- `codec::read_hermes`（`READABLE_APP_IDS` 加 `hermes`）：`base_url` / `api_key` / `api_mode` / `models`
  （数组或字典两种形状都认）。存量 Hermes 行因此能被 `pool_scan_providers` 收拢。
- `project::hermes_config`：`{ base_url, api_key, api_mode, models? }`——`hermes_config.rs` 的
  `custom_providers[]` 条目。模型名只从条目的 `meta.model` 或 override 的 `model` 来；没有就不写 `models`
  （Hermes 表单的默认配置本来就没有那一格）。
- 累加式应用没有"当前项"：`apply_one` 把 additive 当 live 候选（投影完就 `sync_current_to_live` 到
  `~/.hermes/config.yaml`），`unassign` 走上游 `ProviderService::remove_from_live_config` 把 live 摘掉；
  投影行带 `meta.liveConfigManaged = true`（上游 `ProviderList.tsx:233` 靠这一位分「已添加 / 可添加」，
  不写的话行会落在「可添加」组里）。

**行样式（D-19）**：行上画 `ProviderIconBox`（条目的 `icon` / `iconColor`，没有就退回首字母）；
行下的两句常驻提示删掉——「还没有 agent 持有」整句与「…要经本地路由器 · 接入本地路由」整段
（连同 `AttachRouteButton` 与 `useModeActions` 引用、`poolState` 的 `routed` 桶、三个孤儿 i18n 键）。
保留的只有**出错时才出现**的那一行（写被拒 / 失败的理由）与两类纠正状态（被删掉 / 从没投影过 · 重新投影）。
接路由的入口回到上游自己的连接模式栏（直连 / 路由 / 聚合）。

**验证**：`cargo test --lib downstream::` **138 条全过**（新增 5 条 Rust：`decide` 的 hermes 三协议、
`codec` 的 api_mode 映射与两种 models 形状、`project` 的 hermes 模板、`service` 的 hermes 行与 live 候选、
`integration_tests` 的指派→live YAML→收回全链）；`cargo clippy --all-targets -- -D warnings` 与
`cargo fmt --all --check` 干净；前端 `tests/components/pool/` 67 条全过；`pnpm typecheck` 干净；
守卫脚本绿（受控触点 8/8）。**真机**：切到 Hermes 后三颗「指派给 Hermes」可点；点下去 dev 库出现
`app_type='hermes'` 的投影行（`api_mode: anthropic_messages`），dev home 的 `.hermes/config.yaml`
出现对应的 `custom_providers` 条目；截图见 [`screenshots/d18-hermes-assign-icons.png`](screenshots/d18-hermes-assign-icons.png)。

> **前端全量这一趟的红，与本批无关（实测）**：本机当时有别的重活（WSL、VS Code、若干常驻服务，CPU 占用采样
> ~30%），整跑的三趟（23:16 / 23:23 / 23:44）分别红 18 / 22 / 32 条，**红的全是上游的
> jsdom 用例**（PiProviderForm、AppsPage、IconPicker、App integration 等），而且每次红的集合都不同、
> 全是 `Test timed out in 5000ms` / `Unable to find ...`；单跑 `App.test.tsx` 那条 "routes a pooled card"
> 一次过（11.8s——平时只要 1–2s），说明是机器慢不是断言变假。池的 67 条与 `pnpm typecheck` 不受影响。
> 这是 §13.11 记过的排程问题的老样子。


**English:** switching the left rail to Hermes showed every "Assign" button disabled. That was the registry
refusing 16 agents on purpose, not a bug; Hermes is now registered (D-18): three wires mapped to its own
`api_mode` enum, a codec reader, a projection template for `custom_providers[]`, and additive-app live
semantics (assign syncs `~/.hermes/config.yaml`, unassign removes it via upstream `remove_from_live_config`,
and the projected row carries `meta.liveConfigManaged = true` so upstream groups it under "Added"). Per D-19
pool rows now render the provider icon and drop the two always-on hint lines under each row ("no agent holds
this yet" and "served through the local router · Attach to local router"); only error/repair lines remain.

### 13.31 所有左侧 agent 都能指派 / 收回；行色标出当前 agent 的指派状态；收回不再被假漂移绊住（D-20 / D-21 / D-22）

人换到 Pi 页看到右栏的「指派」全是灰的，说"指派和收回要对任何左侧 agent 都生效"；同时要
去掉每个 provider 下面的持有者徽标与提示文字，改用**一个颜色**在切 agent 时表示"已指派 / 未指派"。
落地三件事：**注册表补全（D-20）**、**行色（D-21）**、以及真机实测揪出来的**两条收回缺陷（D-22）**。

**19 家全部登记（D-20）。** `decide::native_wires` 从 4 家扩到 19 家（D-20 表里是逐家协议表）；
`project::project` 给每家补一张模板，单测 `every_registered_agent_projects_an_upstream_valid_row`
把每家自己协议下的投影**过一遍上游校验器**并做指纹幂等 / serde 往返；
`override_keys` 只认每家真带得动的字段（模型名 = `model`，claude-desktop / agy / codebuddy 不认）。
写 live 的出口：上游 `sync_current_to_live` 照旧管切换式与 OpenCode / OpenClaw / Hermes / ZCode；
它**刻意跳过**的 8 家（Pi / Mcode / Kimi / Dsh / Omp / Codebuddy / Copilot / Qoder）以及总同步只刷新
已存在卡片的 WorkBuddy，由 `write_live_direct` 逐家调上游自己的写入函数（`pi_config` / `omp_config` /
`kimi_config` / `dsh_config` / `mcode_config` / `codebuddy_config` / `workbuddy_config` /
`copilot_config` / `qoder_models`）——I-3 的"不自己拼文件"不变。

**行色（D-21）。** 右栏每一行按**左栏当前 agent** 上色：已指派 = 绿边 + 淡绿底 + 绿点（sr-only 文本
`Assigned to <app>`），未指派 = 普通边框 + 灰点；切 agent 时跟着变（`data-assigned-to-current`）。
逐家持有者徽标（`data-holder`）与行下那句常驻提示（`pool.drift.pending`）都删了；出错时的理由行
与"被删掉 / 从没投影过 · 重新投影"照旧保留。文案 `row.assignedToCurrent` / `row.notAssignedToCurrent`
进自有 bundle（en / zh）。

**收回的假漂移（D-22 ①）。** 真机上 Hermes 点收回：接线没了、live 的 `custom_providers` 和库里那行
还在。原因不在收回本身：启动时 `import_hermes_providers_from_live` 会把 live 读回的
`{ name, _cc_source }` 写回库，而我们投影的形状没有这两个字段 → 指纹对不上 → 收回被判成
"被手改过"（§4.3 的 Drift 分支只解接线、不动行）。修法是把投影直接落成上游读回的**固定点**：
Hermes 补 `name` / `model`（有模型时）/ `_cc_source`；逐家核对读回形状，顺手修了同类偏差——
Dsh 投影成 `displayName` / `baseURL` / `apiKeyEnv`（`CC_SWITCH_DSH_<ID>`）/ `headers` / `limit:{}`，
Codebuddy 补 `id`，ZCode 去掉 `source` 并把模型写成 `{limit:{}}`。一条集成测试
`every_additive_agent_survives_a_list_round_trip_before_unassign` 把 13 家累加式应用逐个走完
`assign → ProviderService::list → import_*_providers_from_live → unassign`，断言库行、live 与接线都没了。

**收回 Kimi（D-22 ②）。** Kimi 的 `config.toml` 有一条上游不变量：`default_model` 所指的那家不能被
摘掉（`kimi_config::apply_provider_unchecked` 的守卫；上游自己删当前那家也吃同一句拒绝）。池的
`unassign` 现在先看默认模型是否正归这条：是的话，经上游 `switch_and_commit` 把默认交给 Kimi 里
另一家（官方登录优先，其次别的供应商），再 `remove_from_live_config`；**一家都没有**时如实返回
`KIMI_DEFAULT_IN_USE`（红色理由显示在行下，说明"先在 Kimi Code 里登录官方账号或加另一家"），
库里的行与接线一个字节不动。任何 `remove_from_live_config` 的失败都改成返回 `failed` 结果
（`LIVE_SYNC_FAILED` + 原文）而不是抛给前端静默——旧代码就是这样让 Kimi 那次"什么都没发生"。

> **已知边界（上游不变量，不是池的缺口）**：全新 Kimi 配置里一家都没有时，上游的公开写口无法把
> `default_model` 清空（任何 `switch_and_commit` 都至少留一家）。上游自己的删除在这一步也拒绝同一句；
> 池镜像同样的行为并给出理由。只要 Kimi 里有任何另一家（登录过 Kimi Code 的用户都有官方账号），
> 收回会自动把默认交过去然后摘掉。

**验证**：`cargo test --lib -- downstream::` **147 条全过**（新增：`kimi_unassign_hands_the_default_over_or_reports_it_cleanly`、
`every_additive_agent_survives_a_list_round_trip_before_unassign`、`pi_assignment_…`、`mcode_assignment_…`）；
`cargo clippy --all-targets -- -D warnings` 与 `cargo fmt --all --check` 干净；前端
`tests/components/pool/` **68 条全过**；`pnpm typecheck` 干净；守卫脚本绿（受控触点 8/8，自有行占比 97.5%）。
**真机**：切到 Pi 页，DeepSeek 行为绿（已指派给 Pi）、另两行灰，收回后 `.pi/agent/models.json` 的
`providers` 清空、接线与库行消失；Hermes 指派 → 收回后 `.hermes/config.yaml` 的 `custom_providers` 清空；
Kimi 指派 → 收回（只剩一家）显示红色理由且两边不动；再指派第二家条目后收回默认那家，默认模型自动
交给另一家、被收回那家从 live 与库里摘掉。截图：[`screenshots/d20-all-agents-assignable.png`](screenshots/d20-all-agents-assignable.png)
（Pi 页：已指派绿 / 未指派灰、无徽标无提示）、[`screenshots/d21-assigned-color.png`](screenshots/d21-assigned-color.png)
（Kimi 页：单家时收回的理由）。

**English:** every left-rail agent is now registered in the decision table (D-20) with its own projection
template verified against upstream's own validators, and the 9 additive apps upstream's master sync skips
(or only refreshes) are written live through their existing write functions (`write_live_direct`). Pool rows
now colour themselves by whether the agent selected in the left rail holds them (green = assigned, grey =
not), and the per-row holder chips and hint sentence are gone (D-21). Real-app testing exposed two unassign
bugs (D-22): Hermes read back its live file at startup with `name` / `_cc_source` fields our projection
lacked, so the fingerprint mismatched and unassign treated the row as hand-edited; projections for Hermes,
Dsh, Codebuddy and ZCode were made exact fixed points of upstream's read-back shape and one integration test
walks all 13 additive agents through assign -> list -> import_from_live -> unassign. For Kimi, whose
upstream guard refuses to remove the provider owning `default_model`, unassign now hands the default to
another live provider via `switch_and_commit` first, and when none exists reports `KIMI_DEFAULT_IN_USE`
under the row without touching DB or live (mirroring upstream's own refusal; a config can never be emptied
through upstream's public API). Live-removal failures are reported as `failed` outcomes instead of being
thrown silently.

### 13.32 池成为全部 agent 已有 provider 的去重并集（D-23）

人在 Claude Code 页指出：正用着的 MiniMax 没出现在池里。查下来有两层缺口：**读取器只有四家**
（`codec::READABLE_APP_IDS` = claude / codex / gemini / hermes，其余 15 家一律 `NO_READER`），
**而且只有人点「收拢…」才读 `providers`**——原版已经填过的 provider 只要不是那四家、或者人没点过
收拢，就永远进不了池。

**19 家都有读取器。** `codec::read` 给 15 家各补一支"投影模板的逆"：claude-desktop 读
`env`；grokbuild 委托 `grok_config::extract_model_config`（TOML 解析与字段表不抄）；agy 读
`env` + `gateway.wireProtocol`（缺省 = `genai`，与 `agy_direct` 同一条规矩）；opencode 由 `npm`
包名定协议；openclaw / pi / omp 共用 `baseUrl` + `api` + `apiKey`（pi / openclaw / omp 同一形状）；
mcode / dsh 读 `options.baseURL` + `api`（dsh 认读回形状的顶层 `baseURL`）；kimi 读
`provider.{type,base_url,api_key}`；copilot 读 `provider` 卡（旧环境变量形状先过上游
`convert_legacy_settings`）；workbuddy / codebuddy 剥掉行里存的 `/chat/completions` 后缀（与其他家
一样以基础地址入池，投影回去也不会叠两个后缀）；zcode 由 `kind` 定协议；qoder 由 `protocol` 定协议。
读不出来的行仍报具体理由码（`NO_STATIC_KEY` / `NO_ADDRESS` / `UNKNOWN_WIRE` / …），不猜。
`render_then_read_gives_back_the_same_facts` 扩成 19 家 × 每家模板支持的全部协议，逐对断言
`project → codec::read` 读回同样的 `(base_url, api_key, wire)`。

**自动收拢成去重并集。** `inventory::auto_collect` 扫全部 `providers` 可读行，身份 =
`(归一化地址, 协议, Key)`：每个身份的第一条源行建一条池条目（`provider_pool.source_key` 照旧），
后来别的 agent 上出现同一身份的源行写进新表 `provider_pool_source(source_key, pool_id, collected_at)`
并进同一条——**不新建第二条**，这就是"去重并集"。schema v2 → **v3**（纯新增一张表，老库幂等升级）；
`dao::delete_entry` 在同一个 SAVEPOINT 里级联删掉这条目的映射（不留悬空映射）；`dao::source_mapping`
与 `dao::collected_source_keys` 把两处落点合成一份"收过没有"的判据，扫描与手动 `adopt` 共用同一份
身份判据与映射（手动勾两个同身份的源行也只会得到一条池条目）。这仍只是"把已有凭据搬进池"：
不指派（FR-1）、不改 `providers` 源行（§4.11 规矩 1）、不碰生效文件（I-3 完全不参与）。

**每次运行都跑。** 两处入口，都是同一条幂等路径：① 启动序列里（上游 live 导入与 OMO 导入之后）
`inventory::auto_collect_on_startup`；② 右栏每次挂载发一次新命令 `pool_auto_collect`（**命令面
14 → 15**），补上"运行中别的 agent 里新增了 provider"的情况。真的有新可读行时才先整库备份
（`has_pending_collection` 只读预检），无事可做时纯读零写入；靠 `collected_source_keys` 幂等，
重跑只进 `already`。

**不进并集的东西**（逐条有理由）：官方卡（`Excluded`：种子 id / 账号卡 id / 各家官方谓词 /
`category == "official"`；`cn_official` 这类第三方预设不是官方）、我们的投影行（`pool-` 前缀）、
读不出的行（OAuth / 无静态 Key / `x-api-key` 形状 / Bedrock 类无地址 / 未知协议）。**删掉一条池条目
之后**，下次自动收拢会从仍持有它的源行重新收拢回来——并集的定义就是"agent 已有的 provider"。

**验证**：`cargo test --lib -- downstream::` **153 条全过**（新增：19 家 × 各家协议往返的 `render_then_read_gives_back_the_same_facts`、`every_agent_in_app_type_all_has_a_reader_and_no_reader_is_unused`、`every_reader_refuses_an_empty_row_with_a_specific_reason`、`auto_collect_builds_a_deduped_union_across_agents`、`auto_collect_keeps_same_address_with_another_wire_or_key_apart`、`deleting_a_pool_entry_drops_its_mappings_and_next_run_rebuilds_the_union`、`manual_adopt_dedupes_by_identity_too`、`pending_check_is_read_only_and_false_once_everything_is_collected`）；前端 `tests/components/pool/` 69 条 + `tests/hooks/poolQueries.test.tsx` 11 条 + `tests/lib/poolApi.test.ts` 12 条 + `tests/lib/registeredCommands.test.ts` 1 条全过；`pnpm typecheck` 干净；
守卫脚本绿（受控触点 8/8，自有行占比 97.5%）。**真机**：开发实例启动日志 `✓ Provider pool auto-collected: 1 new, 0 merged into existing entries`——Claude Code 页的 MiniMax 自动入池（`source_key = claude:<id>`，`meta.collectedBy = auto`），右栏 4 条条目里能看到它（[`screenshots/d23-auto-collected-union.png`](screenshots/d23-auto-collected-union.png)）；再往 dev 库里塞一条同地址同协议同 Key 的 kimi 行，切走再切回池视图（触发 `pool_auto_collect`）后 `provider_pool_source` 记下 `kimi:kimi-minimax-dup → pool-96f6…`，池条目数仍是 4（去重并集，不是第二批）。

**English:** the pool is now a deduplicated union of the providers every agent already has (D-23). All 19
agents got a codec reader (the inverse of their projection template, delegating to upstream extractors
where one exists), and a round-trip test walks 19 agents x every wire their template supports through
project -> read. `inventory::auto_collect` scans every readable `providers` row and keys identity by
(normalised address, wire, key): the first row of an identity creates a pool entry, later rows for the
same identity are recorded in the new `provider_pool_source` table (schema v3) and merged into that entry.
It runs on every startup (after upstream's live imports) and again whenever the pool rail mounts
(`pool_auto_collect`, command surface 14 -> 15); it backs up the database first only when there is
something new, is idempotent, and writes nothing when there is nothing to do. Official cards, projected
`pool-` rows and unreadable rows stay out of the union; deleting an entry cascades its source mappings,
so the next run re-collects it from the agent rows that still hold it.


### 13.33 Kimi 的池条目收不回来的原因；失败理由改成弹窗（D-24）

人发来 Kimi Code 页与右栏两张图：池条目 Demo Vendor 已指派给 Kimi Code，点「收回」后行下面冒出红字"Kimi Code 正在用这条的模型，而 Kimi 配置里没有别的供应商可以接过去……"，条目也没收回。

**原因（不是池的收回逻辑坏了）。** Kimi Code 的 `config.toml` 有一条上游不变量：`default_model` 指向的那家供应商不能被摘掉——上游的
`kimi_config::apply_provider_unchecked` 会拒绝（"Select another default model in Kimi Code before removing this model
or provider"），上游自己删当前那家也吃同一句拒绝。池在 D-22 已经做了能做的：`yield_kimi_default` 先看默认是否正归这条，
是的话在 Kimi 已有供应商里找另一家（官方登录优先），经上游 `switch_and_commit` 把默认交过去，再用
`remove_from_live_config` 摘掉（集成测试 `kimi_unassign_hands_the_default_over_or_reports_it_cleanly` 覆盖了这条成功路）。
这台 dev home 的 `.kimi-code/config.toml` 里只有池投影出来的这一家（没有登录过 Kimi Code 官方账号），默认交不出去，
于是返回 `KIMI_DEFAULT_IN_USE`，库里的接线、providers 行与 live 文件全都原样不动——否则会出现"库里说没指派、Kimi
却还在用它"的两边不一致。上游没有"把 Kimi 配置清空"的公开写口；要清空只能直接改写 `config.toml`，池不这么做（I-3）。
可行路径：在 Kimi Code 里登录官方账号或添加另一家供应商后再收回；或者先用池把第二条指派给 Kimi，再把默认那条收回。

**界面（人明确要求的）。** 失败 / 被拒的理由不再画在池行下面：`PoolEntryGlobalRow` 里那个 `[data-outcome]` 的红字 `<p>`
删掉，新增 `src/components/pool/PoolOutcomeDialog.tsx`（复用上游 `ui/dialog`，`zIndex="alert"`），在 `PoolRail` 的
assign / unassign `onSuccess` 里看到 `state === "failed" | "blocked"` 就打开，标题「操作未完成 / Action not
completed」、上下文「条目名 · agent 名」、理由句（仍按 `pool.reason.<code>` 翻译，不在组件里重抄判定）、关闭按钮。
新文案 `pool.alert.title` / `pool.alert.close` 进自有 bundle（en / zh 同步）。

**验证**：前端池相关测试 93 条全过（`PoolRail.test.tsx` 新增一条：`failed` 的收回打开 dialog、行内不再有
`[data-outcome]` 也不出现理由句）；`pnpm typecheck`、守卫脚本绿。**真机**：dev 窗口切到 Kimi Code 点 Demo Vendor 的「收回」，
弹窗显示「操作未完成 · Demo Vendor · Kimi Code」与理由原文，行下不再有红字（截图
[`screenshots/d24-unassign-error-dialog.png`](screenshots/d24-unassign-error-dialog.png)）。

**English:** the Kimi entry could not be unassigned because Kimi's own config guard (`kimi_config::apply_provider_unchecked`)
refuses to remove the provider that owns `default_model`; the pool already hands the default to another Kimi provider when one
exists (`yield_kimi_default`), but the dev home's Kimi config contains only the projected pool provider, so there is nobody to
hand it to and the pool reports `KIMI_DEFAULT_IN_USE` without touching DB or live (upstream has no public API to empty a Kimi
config, and the pool does not rewrite live config files itself - I-3). Signing in to Kimi Code or adding another provider there
(or assigning a second pool entry to Kimi first) makes unassign work. The failure/blocked reason is no longer drawn under the
provider row: a new `PoolOutcomeDialog` (Radix Dialog, alert z-index) shows the title, entry/app context, the translated reason
and a close button, opened by `PoolRail` whenever an assign/unassign outcome is `failed` or `blocked`.


### 13.34 去掉累加式应用中栏的「已添加 / 可添加」分组标题（D-25）

人贴 MiniMax Code 页截图，把中栏的「已添加 · 1 (?)」与「可添加 · 0」两行圈起来：「红框里的文字没有意义了，可以去掉」。

这两行是上游 `ProviderList` 的 `buildAdditiveSections` 生成的 `providerCard.section.added` / `available`
标题（累加式应用把供应商分成"写进配置的 / 还没添加的"）。池接管后它们与右栏的池状态重复，也不再有意义；
但 `ProviderList.tsx` 与 `presentation.ts` 是上游文件，受控触点 8/8 已满、不动它们。

做法在自有包壳 `PoolAssignedView.tsx`：`appHas(appType, "additive")` 为真时给包层加
`[&_div:has(>h2)]:hidden [&_section>div.pt-1]:hidden`（Tailwind 3.4 arbitrary variant，真机 WebView2 已验证生效）——
`ProviderList` 里唯一直接含 `<h2>` 的容器就是 `renderSectionTitle`，所以只藏标题（含 `?` 帮助图标）与
分组标题外圈的 `pt-1` 留白；同一行里的搜索框、卡片、空态文字都不动。切换式应用（claude / codex / …）不加这个
class。包层新增 `data-pool-assigned-view={appType}` 与 `data-hide-additive-headings`，`PoolRail.test.tsx` 新增一条
钉住"mcode 有、claude 没有"。**验证**：池相关前端测试 95 条全过；`pnpm typecheck`、守卫脚本绿；dev 窗口 MiniMax Code
页两条分组标题消失，布局与右栏不变（截图 [`screenshots/d25-no-additive-headings.png`](screenshots/d25-no-additive-headings.png)）。

**English:** the two group headings "Added · N / Available · N" above the cards on additive-mode apps come from
upstream `ProviderList` (`buildAdditiveSections`). They no longer mean anything once the pool rail exists, and
`ProviderList.tsx` / `presentation.ts` are upstream files outside our touch budget. `PoolAssignedView` therefore adds
Tailwind classes `[&_div:has(>h2)]:hidden [&_section>div.pt-1]:hidden` to its shell when `appHas(appType, "additive")`
is true, hiding only the `renderSectionTitle` containers (the only divs directly containing an `h2`) and their padding;
the search row, cards and empty-state text are untouched, and switch-mode apps do not get the class.


### 13.35 OpenCode 已在 live 配置却显示「还没有添加供应商。」——live id 缓存没有失效（D-26）

人在 OpenCode 页圈出「已添加」分组里的空态虚线框："这个框不对"：右栏 DeepSeek 明明是已指派给 OpenCode 的池条目，
`opencode.json` 里也写着它，中栏那张卡却带 `+`（可添加）、上面还画着"还没有添加供应商。"。

原因在缓存：`ProviderList` 的 `isInConfig` 对 OpenCode / OpenClaw / Hermes / ZCode 不看 `providers.meta`，而是
各自一条查询（`opencodeLiveProviderIds` 等，Pi / Omp 是 `currentState`）。池的指派 / 收回 / 编辑 / 删除过去只失效了
`["providers", appType]`，这些查询在停留同一页时不重取，于是一直拿"指派之前"的答案——卡被分进可添加，空的已添加分组
画出空态框。

修法在自有数据层 `src/lib/query/pool.ts`：`invalidateAdditiveLiveIds` 把九把 key 一并失效，接进指派 / 收回 / 编辑 /
删除四条写路径的 `onSuccess`。`poolQueries.test.tsx` 新增一条：指派与收回后都失效了
`opencodeLiveProviderIds`、`openclaw/liveProviderIds`、`hermes/liveProviderIds`、`zcode/liveProviderIds`、`pi/currentState`。
**验证**：池相关前端测试 95 条全过，`pnpm typecheck`、守卫脚本绿；dev 窗口 OpenCode 页收回再指派 DeepSeek，卡落进
「已添加」（按钮变「移除」）、空态虚线框消失（截图 [`screenshots/d26-opencode-live-ids-refreshed.png`](screenshots/d26-opencode-live-ids-refreshed.png)）。

**English:** the empty "no providers added yet" box on the OpenCode page showed because OpenCode (like OpenClaw,
Hermes and ZCode, plus Pi/Omp current state) decides "in live config" from its own live-id query rather than
`providers.meta`. Pool assign/unassign/update/delete only invalidated `["providers", appType]`, so those
queries stayed stale on the same page and the assigned card was drawn as available. `src/lib/query/pool.ts`
now invalidates all of those additive live-id / default-model / current-state keys on every pool write; verified
live on the OpenCode page (card lands in added with a remove button, empty box gone).


### 13.36 中栏上方空白收紧；中栏顺序跟着右侧池走（D-27）

人贴 Pi 页截图，红框指出中栏「指派给 Pi」计数条与第一张卡之间的大块空白，并要求"中间栏的 provider 排序需要以
右侧 provider 池的排序为准"（当时中栏 Demo Vendor 在 DeepSeek 之前，右栏次序是 DeepSeek、Demo Vendor…）。

**空白（①）。** D-25 只藏了分组标题本身，上游为"把第一个分组标题抬到搜索行"留的 `flex min-h-8 items-center gap-3`
空壳行仍在，加上外层 `pt-4` 与 `space-y-4`，看上去就是一大块空的。`PoolAssignedView` 的累加式 class 上再加
`[&_div.min-h-8:not(:has(input))]:hidden`：没有输入框时整行不占位；点开搜索后行里出现 `input`，选择器不命中，搜索框
照常显示（`min-h-8` 全仓只有这一处）。空白大约减半。

**顺序（②）。** 上游 `ProviderList` 用 `sortProvidersForDisplay`（`sortIndex` → `createdAt` → 名字）排序，池投影行的
`sortIndex` 为空、`createdAt` 是各自入池时间，而右栏是 `pool_list_entries` 的次序（`sort_index` 在前，其余按名字），
两边自然对不上。新增自有 hook `usePoolOrderedProviders`：在 `App.tsx` 把 `providers` 传给 `ProviderList` 之前，把命中的
池条目按池里先后放到最前（每行给临时 `sortIndex = 0..k-1`，本地行依次拿 `k..` 保持原有相对顺序）——上游自己的排序
于是稳定产出池的顺序。只改内存里的展示顺序，不写库、不增删行。**验证**：池相关前端测试 96 条全过（新增
`usePoolOrderedProviders` 用例断言键顺序与临时 `sortIndex`）；`pnpm typecheck`、守卫脚本绿；dev 窗口 Pi 页空白收紧、
DeepSeek 在 Demo Vendor 之上，与右栏顺序一致（截图
[`screenshots/d27-middle-order-spacing.png`](screenshots/d27-middle-order-spacing.png)）。

**English:** (1) after D-25 hid the additive section headings, upstream's empty lifted-title row (`flex min-h-8`) still
occupied space; `PoolAssignedView` now hides it when it contains no input (`div.min-h-8:not(:has(input))`), while the search
row reappears as soon as it has an input. (2) upstream `ProviderList` sorts by `sortIndex -> createdAt -> name`, which did
not match the pool rail's `pool_list_entries` order for projected rows; a new `usePoolOrderedProviders` hook reorders the
`providers` map in `App.tsx` before handing it to `ProviderList` and assigns temporary `sortIndex` values following pool
order (pool rows first 0..k-1, local rows after in their previous relative order). Display-only; nothing written. Verified on
the Pi page (screenshot `d27-middle-order-spacing.png`).

---

*本文与 PLAN.md 同处 `downstream/`，上游永不创建该路径 → 零合并冲突。文档中的状态陈述截至 2026-12-16：`downstream/` 文档、`src-tauri/src/downstream/` 后端（含本批新增的 `codec.rs` 与 `inventory.rs`）、前端数据层与右栏、M0 的守卫三件套（T-02）、M3 的右栏与真机截图都在本地分支 `downstream` 上提交。远端 fork 停在 `9b7bdc799`（那 4 个文档提交是人点头推的，A-10 一次授权只管一次）；之后这一串提交（代码 `6597513c9` · 文档 `9703d2db7` · 修构建洞 `5b0607f3d` · 实测与脚本 `69a35ff2c`，再加今天拆开关这一批）**都在本地，等一句话再推**。自有 workflow 此前已真跑过一次（§13.16：三 job，两红）。§13 是最近一次实现回写（§13.16 = CI 首跑，§13.17 = 存量 provider 读真库，§13.18 = 存量收拢落地，§13.19 = 真库覆盖率实测，§13.20 = 不带 cfg(test) 的构建洞，§13.21 = 拆掉那个总开关（D-9），§13.22 = 投影卡改口 + 编辑器换成上游那张（D-10 / D-11），§13.30 = Hermes 可指派 + 行样式（D-18 / D-19），§13.31 = 19 家都可指派 / 收回、行色与读回固定点（D-20 / D-21 / D-22），§13.32 = 全部 agent 已有 provider 的去重并集（D-23），§13.33 = 收不回来的原因 + 失败理由改成弹窗（D-24），§13.34 = 去掉累加式应用的「已添加 / 可添加」分组标题（D-25），§13.35 = OpenCode 的 live id 缓存未失效（D-26），§13.36 = 中栏空白收紧 + 顺序跟池走（D-27））。逐日进度见 [PROGRESS.md](PROGRESS.md)。*
