# CC Switch 下游分支计划 / Downstream Branch Plan

> **文档对象 / Audience**：本仓库下游分支的贡献者与后续维护者。
> **状态 / Status**：计划阶段。除"补全 git 历史"已执行外，本文列出的仓库操作**均未执行**，见 [§11](#11-待决问题与待批动作--open-questions--pending-actions)。
> 基线 / Baseline：`v4.0.53` = `8f0a0e4`（2026-12-12）

本文记录把 [farion1231/cc-switch](https://github.com/farion1231/cc-switch) 作为上游、建立可长期同步的下游分支，并在其上实现 Provider Pool 的完整决策与方案。所有数字为在本地实测得到，测量方法见 附录 A。

---

## 目录 / Contents

1. [目标与内在冲突](#1-目标与内在冲突--goals-and-their-tension)
2. [上游现状分析](#2-上游现状分析--upstream-status)
3. [许可与合规](#3-许可与合规--license--compliance)
4. [分支策略与同步流程](#4-分支策略与同步流程--branching--sync)
5. [冲突热区与代码放置规则](#5-冲突热区与代码放置规则--hot-zones--placement-rules)
6. [Provider Pool 设计](#6-provider-pool-设计--provider-pool-design)
7. [实施分期](#7-实施分期--implementation-phases)
8. [分发](#8-分发--distribution)
9. [社区与贡献机制](#9-社区与贡献机制--community--contributing)
10. [回上游路径](#10-回上游路径--upstreaming)
11. [待决问题与待批动作](#11-待决问题与待批动作--open-questions--pending-actions)
- 附录 A
- 附录 B

---

## 1. 目标与内在冲突 / Goals and their tension

**中文**

本项目有三个目标，它们**互相拉扯**，方案必须先承认这一点：

| 目标 | 要求什么 | 与什么冲突 |
| --- | --- | --- |
| 被更多用户采用 | 独立身份：自己的名字、签名、更新通道 | 与"回上游"冲突——差异化功能恰是上游最不会收的 |
| 允许他人参与贡献 | 可跑的 CI、贡献机制、清晰的产品边界 | 与"借上游名字获取初始流量"冲突——挂别人名字的贡献者会漂回上游方向 |
| 改动可并入上游主线 | 放弃产品形态，只贡献可分解的地基 | 与"被更多用户采用"冲突——地基被收走后差异化只剩 UI |

核心矛盾一句话：**右栏 Provider Pool 是本下游存在的理由，但它与上游自己的「统一供应商」功能正面重叠，且需要新建数据表**——而上游有自动化机制拒绝非维护者的 schema 变更（见 [§10](#10-回上游路径--upstreaming)）。

解法是把工作拆成两条线（[§10](#10-回上游路径--upstreaming) 详述）：可被上游吸收的**地基**，和本仓库专属的**产品层**。这是唯一能让三个目标同时成立的结构——不靠 merge 技巧，靠持续把自己的改动变成上游代码。

**English**

This project has three goals that **pull against each other**; any plan must start by acknowledging it:

| Goal | Requires | Conflicts with |
| --- | --- | --- |
| Adoption by more users | Its own identity: name, code signing, update channel | Upstreaming — the differentiating feature is the one upstream least likely to accept |
| Open to contributors | Working CI, contribution mechanics, a clear product boundary | Riding on upstream's name — contributors recruited under someone else's brand drift back to upstream's direction |
| Merging changes into upstream mainline | Giving up the product form; contributing only decomposable foundations | Adoption — once the foundation is absorbed upstream, differentiation is only the UI |

One sentence: **the right-rail Provider Pool is this downstream's reason to exist, yet it directly overlaps upstream's own "Universal Provider" feature and needs new database tables** — and upstream automates the rejection of non-maintainer schema changes ([§10](#10-回上游路径--upstreaming)).

The resolution is to split the work in two ([§10](#10-回上游路径--upstreaming)): a **foundation** upstream can absorb, and a **product layer** that stays ours. This is the only structure under which all three goals hold — not through merge cleverness, but by steadily turning our changes into upstream code.

---

## 2. 上游现状分析 / Upstream status

**中文**

上游是一个成熟且高速演进的项目。以下实测事实决定了本计划的每一项约束：

| 项目 | 实测值 |
| --- | --- |
| 提交数 / tag 数 | 4348 / 110（本地补全历史后测得） |
| 发布节奏 | `v4.0.42`(11-25) → `v4.0.53`(12-12)：**18 天 12 个 release，约 1.5 天一个** |
| 支持的 agent | `AppType` 枚举 **19 个**变体（[app_config.rs:324](../src-tauri/src/app_config.rs)），README 标题只列 12 个 |
| 每个 agent 的能力声明 | `AppSpec { additive, local_proxy, route_mode, stack }`（[app_config.rs:351](../src-tauri/src/app_config.rs)）——**已有元数据，Provider Pool 直接复用** |
| 数据库 | SQLite `~/.cc-switch/cc-switch.db`，`SCHEMA_VERSION = 31`，编号迁移梯 |
| 代码规模 | Rust ~497 文件 / 45 万行；前端 ~583 文件 / 18.9 万行 |
| 协议转换 | 本地路由已实现 Anthropic Messages ↔ OpenAI Chat ↔ OpenAI Responses ↔ Gemini Native 四向转换，含 model_mapper 与各类整流器 |

**两个关键问题（即本项目的机会）**

1. **供应商天然按 agent 存重复**。`providers` 表主键是 `(id, app_type)`（[schema.rs:58](../src-tauri/src/database/schema.rs)）。同一供应商配给 Claude Code 和 Codex 就是两行，API Key 存两份。这是"重复维护"的存储层根因。
2. **已有半成品，且骨架不可扩展**。项目已存在「统一供应商」(Universal Provider)，但：
   - `UniversalProviderApps { claude, codex, gemini }` 是**三个硬编码 bool**（[provider.rs:838](../src-tauri/src/provider.rs)），19 个 agent 里只覆盖 3 个
   - `UniversalProviderModels` 同样写死三份
   - 存储为 `settings` 表下一个 `universal_providers` **JSON blob**（[dao/universal_providers.rs:12](../src-tauri/src/database/dao/universal_providers.rs)），无表、无索引、无外键，每次保存重写整坨
   - UI 藏在"添加供应商"弹窗内部（[AddProviderDialog.tsx:672](../src/components/providers/AddProviderDialog.tsx)），全仓仅 4 个 i18n key 提到它

   结论：需求要的不是给它加几个 bool，而是**换掉骨架并让它取代自己**。

**English**

Upstream is a mature, fast-moving project; every measured fact below constrains this plan:

| Item | Measured |
| --- | --- |
| Commits / tags | 4348 / 110 (after completing local history) |
| Release cadence | `v4.0.42` (Nov 25) → `v4.0.53` (Dec 12): **12 releases in 18 days, ≈1 per 1.5 days** |
| Supported agents | **19** `AppType` variants ([app_config.rs:324](../src-tauri/src/app_config.rs)); README headline lists 12 |
| Per-agent capability flags | `AppSpec { additive, local_proxy, route_mode, stack }` — **existing metadata the Provider Pool reuses directly** |
| Database | SQLite at `~/.cc-switch/cc-switch.db`, `SCHEMA_VERSION = 31`, numbered migration ladder |
| Size | Rust ~497 files / 450k LOC; frontend ~583 files / 189k LOC |
| Protocol translation | The local router already converts Anthropic Messages ↔ OpenAI Chat ↔ OpenAI Responses ↔ Gemini Native, plus model mapping and request rectifiers |

**Two problems, i.e. our opportunity**

1. **Providers are duplicated per agent by construction.** The `providers` table's primary key is `(id, app_type)` ([schema.rs:58](../src-tauri/src/database/schema.rs)). One vendor configured for both Claude Code and Codex is two rows, with the API key stored twice. This is the storage-level root cause of duplicate maintenance.
2. **A half-finished feature already exists, and its skeleton does not scale.** "Universal Provider" is implemented, but:
   - `UniversalProviderApps { claude, codex, gemini }` is **three hardcoded booleans** ([provider.rs:838](../src-tauri/src/provider.rs)) — 3 of 19 agents
   - `UniversalProviderModels` is likewise hardcoded to three
   - Storage is a single **JSON blob** under the `universal_providers` key of the `settings` table ([dao/universal_providers.rs:12](../src-tauri/src/database/dao/universal_providers.rs)) — no table, no index, no foreign keys, whole blob rewritten on every save
   - Its UI is buried inside the Add-Provider dialog ([AddProviderDialog.tsx:672](../src/components/providers/AddProviderDialog.tsx)), referenced by only 4 i18n keys repo-wide

   Conclusion: the requirement is not to add a few booleans but to **replace the skeleton and supersede it**.

---

## 3. 许可与合规 / License & compliance

**中文**

上游为 MIT（[LICENSE](../LICENSE)，`Copyright (c) 2025 Jason Young`）。MIT 明文允许 `use, copy, modify, merge, publish, distribute, sublicense, and/or sell`。**没有 copyleft、没有"改动必须开源"、没有"必须通知作者"、没有 CLA。**

唯一义务：分发时保留版权行与许可文本。

需要区分的不是版权而是另外三件事：

1. **商标**。MIT 不授予任何商标权利，上游 README 还明写"唯一官网 ccswitch.io"。一旦分发，继续沿用 `CC Switch` 名称、Logo、官网表述 = 让人误认为官方或获官方认可。**必须改名**，同时这也是一般商标法下的实际风险面。相关标识包括：`identifier: "com.ccswitch.desktop"`、Deep Link scheme `ccswitch://`。
2. **自动更新指向作者签名**。[tauri.conf.json:70-76](../src-tauri/tauri.conf.json) 的 updater endpoints 指向 `dl.ccswitch.io` 与上游 GitHub Release，`pubkey` 是作者的 minisign 公钥。不改的后果是双向的：你的 fork 会向用户推送**作者签名的官方构建**（装着装着被原版覆盖）；而你自己构建的包拿不到他的私钥，验签必然失败，自动更新直接废掉。必须整套换成自己的（[§8](#8-分发--distribution)）。
3. **上游 README 里的赞助商与联盟链接**是其收入来源。README × 8 是热区文件，本就不该改；上游 README 保持原样。本仓库自己的 README 重写为独立产品的说明，不必搬移赞助区块。

**English**

Upstream is MIT ([LICENSE](../LICENSE), `Copyright (c) 2025 Jason Young`). MIT expressly permits `use, copy, modify, merge, publish, distribute, sublicense, and/or sell`. **No copyleft, no obligation to open your changes, no duty to notify the author, no CLA.**

The sole obligation: keep the copyright line and license text in distributions.

What you must actually manage is not copyright but three other things:

1. **Trademarks.** MIT grants no trademark rights, and upstream's README asserts ccswitch.io as the only official site. Once you distribute, keeping the `CC Switch` name, logo, or official-site framing implies official status. **Rename.** Affected identifiers include `identifier: "com.ccswitch.desktop"` and the `ccswitch://` deep-link scheme.
2. **The updater points at the author's signature.** In [tauri.conf.json:70-76](../src-tauri/tauri.conf.json) the endpoints are `dl.ccswitch.io` and upstream's GitHub Release, and `pubkey` is the author's minisign key. Leaving it fails both ways: your fork serves **official builds signed by the author** (users silently revert to the original), while your own builds cannot be signed with his private key, so signature verification always fails. Replace the whole mechanism ([§8](#8-分发--distribution)).
3. **Sponsor and affiliate links in upstream's README are the author's income.** Those 8 READMEs are hot-zone files anyway; leave them untouched. Write your own README for your own product — you do not have to carry the sponsor block over.

---

## 4. 分支策略与同步流程 / Branching & sync

**中文**

### 三条 ref 布局

```
upstream/main      上游，只 fetch，永不 push
origin/main        本 fork 的 main，永不产生自有提交，只 --ff-only 快进 → 干净基线
origin/downstream  下游分支，全部自有提交在此
```

多一条镜像 `main` 换来的性质：**"我改了什么"永远精确可答**

```bash
git log main..downstream --oneline      # 全部自有提交
git diff main..downstream --stat        # 全部自有差异
```

> **命名注意（实测）**：分支名 `downstream` 与本目录 `downstream/` 同名，因此 `git diff main downstream`（空格分隔）会因同时可解释为**修订与路径**而报 `ambiguous argument`。一律用 `..` 形式或显式 `refs/heads/downstream`。嫌啰嗦可把分支改名 `downstream/main`——路径 `downstream/main` 不存在，歧义自动消失。

### 一次性准备

> 历史补全已在本地完成（原本 depth=1）。**2026-12-14 更新**：下列步骤按状态分栏，本地已完成的不再重复执行。

**已完成（本地，无需重做）**

```bash
git tag -a downstream-base-v4.0.53 'v4.0.53^{}' -m "下游基线 / downstream baseline"   # 已打，注：需解引用附注标签
git switch -c downstream v4.0.53                                                        # 已建，自有提交在此
git config rerere.enabled true && git config rerere.autoUpdate true                     # 已开
git config --local user.email "sunjohn2002-ai@users.noreply.github.com"                 # 已设（仓库级，未动全局）
```

**待执行 —— 前半段必须你本人点鼠标**（`gh` CLI 未安装，且建仓库属 A-10 需明确同意的外发动作）

```bash
# A. 在 GitHub 上：farion1231/cc-switch → Fork → Create fork（保留 fork 网络，见 §8 单向门说明）
#    然后 Settings → Features 勾选 Issues 与 Discussions（fork 默认关）

# B. 本地：先解除"误推上游"的能力，再改名 —— 顺序不能反
git remote rename origin upstream
git remote set-url --push upstream DISABLED-never-push-to-upstream      # 物理断掉 push
git remote add origin https://github.com/<USER>/<REPO>.git
git config remote.upstream.fetch '+refs/heads/*:refs/remotes/upstream/*'
git config remote.origin.fetch   '+refs/heads/*:refs/remotes/origin/*'  # 必须是 remotes/*，见下方红字
git config --get-all remote.origin.fetch                                # 落地前先自查这一行

# C. 对齐远端，再推自有分支
git fetch --dry-run origin && git fetch origin
git switch main && git merge --ff-only origin/main     # fork 的 main 是上游最新，本地 main 落后 → 快进而不是 push
git switch downstream && git merge main                # 自有分支追平基线（当前差距实测 18 个提交）
env -u HTTPS_PROXY -u HTTP_PROXY -u ALL_PROXY git push -u origin downstream --follow-tags
```

> **不要 `git push origin main`。** fork 建立时 GitHub 已把上游最新（实测 `f89bd58e6`）作为 fork 的 `main`，而本地 `main` 停在基线 `8f0a0e4`（v4.0.53，落后 18 个提交）。往回推会被拒（non-fast-forward），强推则把你自己 fork 的默认分支弄成落后状态。**基线用标签 `downstream-base-v4.0.53` 锚定，不用 `main`**；`main` 的职责是"永远等于上游最新"。
>
> **代理注意（实测：间歇性，不是必然）**：本机 git 被用户级环境变量 `HTTP(S)_PROXY/ALL_PROXY` 指向一个本地环回代理，它对较大流量的 TLS 传输会**间歇**截断——此前补全历史时连续报 `schannel: failed to receive handshake`；但 2026-12-14 复测，带着这些环境变量跑 `git ls-remote` 是 `exit=0`、正常返回全部 tag。所以推不动时先重试，别立刻断定代理坏了；确认为代理问题时再用上面的 `env -u …`，或一次性设 `git config --global http.https://github.com.proxy ""`（属改全局配置，需你批准）。
>
> **为什么 `remote.origin.fetch` 必须是 `refs/remotes/*`**：`+refs/heads/*:refs/heads/*` 是 bare-mirror 写法，前导 `+` 表示强制，于是普通 `git fetch origin` 会**移动你的本地分支指针**。若远端 `downstream` 曾落后于本地（force-push、另一台机器 reset、推送中断），这一次 fetch 就会让未推送的提交变成孤儿。fetch 只准写 `refs/remotes/<name>/*`；动本地分支要靠**显式 merge**。本文件早期版本写过 mirror 写法，已在 2026-12-14 修正。
>
> **fork 是单向资产**：GitHub 文档明写离开 fork 网络是永久性的，且不能重新接回（"Leaving the fork network is permanent and the new repository cannot be reconnected"）。所以若将来 D-3 定了新名字要独立品牌，**做法是新建第二个仓库推同一段历史，不要 detach 这个 fork**（detach 连 issue/star/PR 通道一起失去，且不可撤销）。

### 每周同步

```bash
git fetch upstream --tags
git switch main && git merge --ff-only upstream/main && git push origin main
git switch downstream && git merge main        # --ff-only 失败 = 上游 force 过，停手排查
cargo check --manifest-path src-tauri/Cargo.toml
cargo test  --manifest-path src-tauri/Cargo.toml
pnpm typecheck && pnpm test:unit
git push origin downstream
git config downstream.merged-upstream $(git rev-parse upstream/main)
```

### 为什么是每周而不是跟版

上游 1.5 天一个 release（[§2](#2-上游现状分析--upstream-status)）。"跟着 release 走"等于每天合并一次，不现实。**固定每周**，配合 `rerere`（i18n 那类重复冲突解一次就永久记住）。攒一周的冲突量远小于每天被打断的成本。

### 四条纪律

1. `git merge --ff-only` 失败即停手，不硬合。
2. **绝不 rebase 已推送的 `downstream`。** 下游历史是你唯一可依赖的东西。
3. **纯 merge 提交先落地，适配修复单独提交。** 混在一起将无法判断报错来自上游还是你。
4. 合坏了 `git merge --abort`；镜像分支干净，所以 `downstream` 上回退总是安全的。

### 机制保证什么、不保证什么

- **保证**：merge 双向保历史，你的提交不会被覆盖；冲突只在同一段行双方都改过时出现。GitHub 网页的 *Sync fork → Update branch* 等价于对 `main` 的快进，结构上碰不到 `downstream`。
- **不保证同步是自动的**。fork 不会自动带上新提交，"随时追随"是你手动 fetch + merge 的持续义务。
- **不保证语义**。上游改了函数签名或调用约定，你这边**没有文本冲突**，merge 干净通过——然后编译不过，或更糟：编译过了但行为变了。上游核心路径正在活跃重写（近 800 提交窗口：`tray.rs` 51 次、`services/provider/mod.rs` 39 次、`proxy/handlers.rs` 34 次、`proxy/forwarder.rs` 32 次）。**没有工具能让这一步免费**；每次合并后跑编译与测试，是把"静默行为漂移"降级成"编译错误"的唯一办法。

**English**

### Three-ref layout

```
upstream/main      upstream; fetch only, never push
origin/main        this fork's main; never gains own commits, --ff-only only → clean baseline
origin/downstream  downstream branch; all our commits live here
```

The extra mirror buys the property that **"what did we change" is always exactly answerable**:

```bash
git log main..downstream --oneline    # every downstream-only commit
git diff main..downstream --stat        # the full delta vs upstream
```

### One-time setup

> History completion is already done locally (it was a depth=1 clone).

Use the command block above: rename `origin` → `upstream`, add your remote, set both fetch refspecs to the **remote-tracking** form (the clone arrived single-branch), disable pushing to `upstream`, enable `rerere`, tag the baseline, branch off the tag.

> **Why the refspec must target `refs/remotes/*`, never `refs/heads/*` (corrected 2026-12-14).** An earlier revision of this document carried `remote.origin.fetch = +refs/heads/*:refs/heads/*`, which is the **bare-mirror** form and is a data-loss bug in a working clone: the leading `+` means force, so an ordinary `git fetch origin` moves your **local branch pointers** to match the remote. If the remote's `downstream` were ever behind your local one — after a reset, a force-push from another machine, or a partial push — that fetch would silently orphan your unpushed commits. Fetch must only ever write `refs/remotes/<name>/*`; you move a local branch by **merging**, deliberately, after seeing what arrived. Verify with `git config --get-all remote.origin.fetch` before the first fetch, and prefer `git fetch --dry-run` when unsure.

### Weekly sync

See the command block. `--ff-only` failure means upstream force-pushed — stop and investigate rather than forcing.

### Weekly, not per-release

Upstream ships a release every ~1.5 days ([§2](#2-上游现状分析--upstream-status)); tracking releases means merging daily, which is not sustainable. Use a **fixed weekly** cadence with `rerere` enabled (repeated i18n-style conflicts are memorized after one resolution). A week's worth of conflicts costs far less than being interrupted daily.

> Naming note: the branch `downstream` and the directory `downstream/` share a name, so `git diff main downstream` fails with `ambiguous argument` (a token that is both a revision and a path). Always use the `..` form or `refs/heads/downstream`; renaming the branch to `downstream/main` removes the ambiguity outright.

### Four rules

1. Stop if `git merge --ff-only` fails; never force.
2. **Never rebase a pushed `downstream`.** That history is the one thing you can rely on.
3. **Land a pure merge commit first; fix fallout in a separate commit.** Mixed together you cannot tell whether an error came from upstream or from you.
4. On a bad merge, `git merge --abort`; because the mirror branch is clean, rewinding `downstream` is always safe.

### What the mechanism guarantees, and what it does not

- **Guarantees:** merge preserves both histories; your commits are never overwritten; conflicts arise only where both sides changed the same lines. GitHub's *Sync fork → Update branch* is a fast-forward on `main` and structurally cannot touch `downstream`.
- **Does not guarantee it happens automatically.** A fork does not pick up new commits by itself; "always current" is a standing manual duty.
- **Does not guarantee semantics.** If upstream changes a signature or calling convention, your call site has **no textual conflict**, merges cleanly, and then fails to build — or worse, builds and behaves differently. Upstream's core paths are actively being rewritten (last 800 commits: `tray.rs` 51, `services/provider/mod.rs` 39, `proxy/handlers.rs` 34, `proxy/forwarder.rs` 32). **No tool makes this free.** Compiling and testing after every merge is the only way to downgrade "silent behavioral drift" into "compile error".

---

## 5. 冲突热区与代码放置规则 / Hot zones & placement rules

**中文**

近 800 个上游提交中，触碰各热区文件的**提交占比**（非行数）：

| 热区 | 命中率 | 全历史改动次数 |
| --- | ---: | ---: |
| `src/i18n/locales/*.json` × 9 | **18.8%** | 822–920 |
| `src-tauri/src/lib.rs` | 7.6% | 415 |
| `src/config/*ProviderPresets.ts` | 6.1% | 214–327 |
| lockfiles（Cargo / pnpm） | 4.8% | 165 / 218 KB |
| `src-tauri/src/database/schema.rs` | 2.4% | 128 |
| **至少命中一个（并集）** | **32.5%** | — |

其它高频文件：`README.md` 241、`ProviderForm.tsx` 223、`src/types.ts` 215、`tauri.conf.json` **142**、`CHANGELOG.md` 136、`app_config.rs` 74、`commands/mod.rs` 57、`appSpecs.ts` 13。

> 注意：**Tauri 命令注册表在 `src-tauri/src/lib.rs:1640` 的 `generate_handler!` 宏里（113 条），不在 `commands/mod.rs`。**

### 放置规则（按优先级）

1. **自有功能一律新增文件 / 新增模块。**
2. **文案不碰那 9 个 locale 文件。** [src/i18n/index.ts](../src/i18n/index.ts) 使用 resource bundle 机制，运行时 `addResourceBundle(lang, "downstream", {...})` 挂自己的命名空间即可。这是本仓库投入产出比最高的一条——9 个 locale 各自被改 822–920 次，18.8% 的上游提交在同时改全部 9 份。
3. **新命令追加到 `generate_handler!` 列表末尾。** 最廉价的加性冲突，rerere 记一次永久自动解。
4. **自有表不进 `SCHEMA_VERSION` 编号梯。** 上游把版本号视为维护者专属资源（[§10](#10-回上游路径--upstreaming)）。做法：新建 `downstream_schema.rs`，用独立的 `CREATE TABLE IF NOT EXISTS` + 自己在 `settings` 里记版本，在 `Database::init()` 之后挂钩一次，完全不碰 `schema.rs`。
5. **`*ProviderPresets.ts` 躲不掉**——它正是下游最想加东西的地方，且没有单一汇聚点（8 个文件各自 import，消费者本身也热）。只能把改动做成冲突友好的形状：**追加到导出数组末尾**，让 git 视为稳定位置的纯新增 hunk。
6. **版本三件套让上游赢**：`package.json` / `src-tauri/Cargo.toml` / `tauri.conf.json` 的 version 字段永远接受上游值。`tauri.conf.json` 因集中了 identifier / version / updater，会是我们最热的常设冲突点——建议把对它的自有改动做成**构建期 patch 脚本**，而非直接改仓库内文件。
7. `CHANGELOG.md` 让上游赢，自有变更记录写 `downstream/CHANGELOG.md`。
8. 自有文档只写在 `downstream/`（本目录）——上游永不创建此路径，零冲突。
9. 自有应用（若有）追加到 `AppType` 枚举末尾。

### 成本对比

| 改动形状 | 每周合并的实际感受 |
| --- | --- |
| 全放新文件 + 稳定位置追加接线 | 每 3 次合并碰上 1 次小冲突，rerere 后接近全自动。**可持续** |
| 往 9 个 locale 加 key、往 presets 中间插、往 schema 梯加号 | 每 3 个上游提交撞 1 次，每次手解 9 份翻译 + 版本号 + CHANGELOG。**约三周后会放弃同步上游** |

**English**

Share of the last 800 upstream commits touching each hot file (commit count, not line count):

| Hot zone | Hit rate | Edits, full history |
| --- | ---: | ---: |
| `src/i18n/locales/*.json` × 9 | **18.8%** | 822–920 |
| `src-tauri/src/lib.rs` | 7.6% | 415 |
| `src/config/*ProviderPresets.ts` | 6.1% | 214–327 |
| Lockfiles (Cargo / pnpm) | 4.8% | 165 / 218 KB |
| `src-tauri/src/database/schema.rs` | 2.4% | 128 |
| **Union (at least one hit)** | **32.5%** | — |

Also frequent: `README.md` 241, `ProviderForm.tsx` 223, `src/types.ts` 215, `tauri.conf.json` **142**, `CHANGELOG.md` 136, `app_config.rs` 74, `commands/mod.rs` 57, `appSpecs.ts` 13.

> **The Tauri command registry is the `generate_handler!` macro at `src-tauri/src/lib.rs:1640` (113 entries) — not `commands/mod.rs`.**

### Placement rules, in priority order

1. **New capabilities go in new files / modules.**
2. **Never touch the 8 locale files.** [src/i18n/index.ts](../src/i18n/index.ts) uses resource bundles, so `addResourceBundle(lang, "downstream", {...})` at runtime gives you your own namespace. Highest leverage rule in this repo: those files were edited 822–920 times each and 18.8% of upstream commits change all eight at once.
3. **Append new commands to the end of `generate_handler!`.** The cheapest additive conflict; rerere memorizes it after one resolution.
4. **Keep our tables out of the `SCHEMA_VERSION` ladder.** Upstream treats version numbers as a maintainer-only resource ([§10](#10-回上游路径--upstreaming)). Add `downstream_schema.rs` with its own `CREATE TABLE IF NOT EXISTS` plus a version marker in `settings`, hooked after `Database::init()`, never editing `schema.rs`.
5. **`*ProviderPresets.ts` is unavoidable** — it is exactly what a downstream wants to extend, and has no single aggregation point (8 files import it; those consumers are hot too). Make the edit conflict-shaped instead: **append to the end of the exported array** so git sees a pure addition at a stable location.
6. **Upstream wins on the version trio**: accept upstream's value for `package.json`, `src-tauri/Cargo.toml`, and `tauri.conf.json`'s version. `tauri.conf.json` concentrates identifier / version / updater and will be our hottest standing conflict — apply our changes via a **build-time patch script** rather than editing the tracked file.
7. Upstream wins `CHANGELOG.md`; keep ours in `downstream/CHANGELOG.md`.
8. Our own docs live only under `downstream/` (this directory) — a path upstream will never create, hence zero conflict.
9. Append any new `AppType` variants at the end of the enum.

### Cost comparison

| Shape of your changes | What weekly merges feel like |
| --- | --- |
| All new files, wiring appended at stable points | One small conflict every ~3 merges, near-automatic after rerere. **Sustainable** |
| Keys added to 9 locales, presets inserted mid-array, new schema ladder number | One conflict every 3 upstream commits; each requires hand-resolving 9 translations + version + CHANGELOG. **You give up syncing upstream within about three weeks** |

---

## 6. Provider Pool 设计 / Provider Pool design

**中文**

### 需求

把所有 LLM provider 信息做成一个与 agent 无关的池，指派给左侧各编程 agent；同一 provider 可指派给任意 agent，不重复维护 provider 信息。

### 让此事比便宜得多的前提

真正的障碍不是数据结构而是**协议**（Kimi 提供 OpenAI Chat 格式，Claude Code 要 Anthropic Messages 格式），而**协议转换上游已经建好了**。加上每个 agent 已在 `AppSpec` 里声明了自己的能力。指派时只需判定：

```
pool 条目的 wire_protocol  ==  目标 agent 需要的格式 ?
  ├─ 匹配   → 直连：写该 agent 的配置文件
  └─ 不匹配 → 该 agent 需 route_mode=true，交给它的本地路由转换
              若该 agent 不支持路由 → 置灰并说明原因
```

### 数据模型：加一层投影，不推翻现有 19 个 editor

`services/provider/` 下有 19 套 editor / direct 模块，全部从 `Provider` 结构读数据。改动它们的代价就是本 fork 的合并地狱。因此：

```
provider_pool（新表，应用无关的一份真实凭据）
  id, name, base_url, api_key, wire_protocol, category,
  icon, icon_color, notes, meta, sort_index
        │
        ▼
provider_assignment（新表，指派关系 + per-agent 差异）
  PK (pool_id, app_id)
  enabled, is_current, sort_index, in_failover_queue
  override_json     ← 仅该 agent 需要的差异：模型档位映射、thinking 参数、别名
        │
        ▼
providers 表（保持原样，退化为"渲染后的投影"）
        │
        ▼
19 个既有 editor 原封不动地消费
```

`providers` 由 pool + assignment **生成**，下游全链路零改动；新增代码是纯加法。

**为什么不扩 `UniversalProvider`**：per-app 布尔三元组到 19 个 agent 会变成 19 个字段 × 每 agent 一套模型配置的结构体，每加一个 agent 都要改数据结构；JSON blob 存储也没有并发安全。让它退役，把它的 UI 入口迁到新右栏。

### schema 迁移

见 [§5 规则 4](#5-冲突热区与代码放置规则--hot-zones--placement-rules)：`downstream_schema.rs` + 独立版本标记，不进 `SCHEMA_VERSION` 梯。唯一上游文件触点是在 `lib.rs` 加一行初始化调用（加性 1 行）。

### 右侧栏 UI

新增 `src/components/pool/ProviderPoolRail.tsx`，可折叠，约 320–380px，位于供应商卡片列表右侧。

- **上下文来自左栏**：当前选中的 agent 即"指派目标"，右栏顶部显示「指派到：Claude Code · 路由中」，复用现有状态徽章样式
- **每行显示**：名称 · 协议徽章（Anthropic / OpenAI / Responses / Gemini）· 已指派 agent 的小图标串（复用 `shell/AppGlyph.tsx`）
- **三种指派方式**：点行上目标 agent 图标切换；**拖 pool 条目到左栏某 agent** = 指派、拖出 = 撤销（项目已在用 `@dnd-kit`，复用现成拖拽上下文）；批量勾选一键指派
- **不可指派的情况必须显式禁用并说明原因**，全部判定来自现成 `AppSpec`：官方订阅卡（官方供应商不走本地路由，Codex 的 OpenAI Official 除外）、`route_mode=false` 且协议不匹配、启动式卡片（Copilot 官方登录、Antigravity 不写配置文件）

**三条安全语义是池化新引入的风险，必须做进 UI，非可选项**：

1. **撤销指派 ≠ 删除 pool 条目。** 默认只解除接线，不删凭据。
2. **修改 Key / Base URL 前显示扇出面**：「该供应商正被 5 个 agent 使用，改 Key 会同时改这 5 处」。池化的固有代价——以前改错一个 Key 只影响一个 agent。
3. **修改必须真的到达已指派的 agent，并且说清到达在哪一层。** 池化把"一处改动，多处生效"变成承诺，于是"我改了为什么没变"成为最可能的一类投诉。生效分三层：库内投影（全部已指派 agent，同事务，可保证）→ 各 agent 的本地配置文件（仅当该条目正是它的当前项，同一次保存内，可保证）→ **运行中的 agent 进程是否重读**（取决于各 agent 自身，**不可保证**，只能标注"待重启"）。上游自己就为第三层写了横幅并承认无法探测桌面端/编辑器扩展是否在运行——我们不得替别人的进程做无法验证的承诺。落地见 DEV-PLAN §4.10 与 AC-11.1。

### 存量收拢：保守，不自动合并

跨 agent 重复行可用「`base_url` + `api_key` 归一化相同」启发式识别，但这**会误合用户的有意区分**——同一中转站在不同 agent 用不同 Key 是完全正常的用法。

做成迁移向导：「检测到 N 组重复配置」→ 逐组确认 → 一键收拢，收拢前走既有备份机制（`create_db_backup`）。**默认不勾选。**

### 凭据集中风险

池化后一个 API Key 只存一份，泄露影响面从 1 个 agent 变成 19 个。数据库为明文 SQLite。

**P3 待核实项**：`export_config_to_file`、WebDAV 同步、S3 同步、`create_db_backup` 四条路径在池化后携带的凭据密度都变高了——目前**尚未核实其是否脱敏**。至少要保证导出默认脱敏 pool key，并留显式的"包含密钥"勾选项。

**English**

### Requirement

Turn all LLM provider information into an agent-agnostic pool, assignable to the agents in the left rail; one provider can be assigned to any agent without duplicating provider data.

### Why this is cheaper than it looks

The real obstacle is not the data model but **protocols** (Kimi speaks OpenAI Chat, Claude Code needs Anthropic Messages) — and **the protocol translation already exists upstream**. Combined with each agent's existing `AppSpec`, assignment needs only one decision:

```
pool entry's wire_protocol == format required by target agent ?
  ├─ match     → direct: write into that agent's config file
  └─ mismatch  → agent needs route_mode=true; hand to its local router
                 agent without routing → grey out, with the reason
```

### Data model: add a projection layer, do not disturb the 19 editors

`services/provider/` holds 19 editor/direct modules, all reading the `Provider` struct. Changing them *is* the merge hell. So:

```
provider_pool (new table — one credential, app-independent)
        │
        ▼
provider_assignment (new table — assignment + per-agent differences)
        │
        ▼
providers (unchanged schema, demoted to a rendered projection)
        │
        ▼
the 19 existing editors consume it, untouched
```

`providers` rows are **generated** from pool + assignment; nothing downstream changes and all new code is additive.

**Why not extend `UniversalProvider`:** a per-app boolean triad becomes a 19-field struct × per-agent model config at this scale, requiring a struct change for every new agent; and the JSON-blob storage has no concurrency safety. Retire it and move its entry point to the new rail.

### Schema migration

See [§5 rule 4](#5-冲突热区与代码放置规则--hot-zones--placement-rules): `downstream_schema.rs` with its own version marker, outside the `SCHEMA_VERSION` ladder. The only upstream-file touch is one additive initialization line in `lib.rs`.

### Right rail UI

New `src/components/pool/ProviderPoolRail.tsx`, collapsible, ~320–380px, right of the provider card list.

- **Context comes from the left rail**: the selected agent is the assignment target; the rail header shows "Assigning to: Claude Code · Routing", reusing the existing status-badge style
- **Per row**: name · protocol badge (Anthropic / OpenAI / Responses / Gemini) · small icon strip of already-assigned agents (reuse `shell/AppGlyph.tsx`)
- **Three ways to assign**: click the target agent icon on a row; **drag a pool entry onto a left-rail agent** to assign, drag out to unassign (the project already uses `@dnd-kit`); bulk checkbox assignment
- **Impossible assignments must be greyed out with a reason**, all decided from existing `AppSpec`: official subscription cards (official vendors cannot use the local router, except Codex's OpenAI Official), `route_mode=false` with a protocol mismatch, launch-only cards (Copilot official sign-in, Antigravity write no config)

**Three safety semantics are new risks created by pooling and are mandatory in the UI:**

1. **Unassigning ≠ deleting the pool entry.** By default only the wiring is removed; the credential survives.
2. **Show the blast radius before changing Key / Base URL**: "This vendor is used by 5 agents; changing the key changes all 5." An inherent cost of pooling — previously a wrong key broke one agent.
3. **An edit must actually reach the agents that hold the entry, and say which layer it reached.** Pooling turns "change once, applies everywhere" into a promise, which makes "I changed it, why did nothing change" the likeliest class of complaint. Effect has three layers: the in-DB projection (all assigned agents, same transaction — guaranteeable) → each agent's local config file (only when that entry is its current one, within the same save — guaranteeable) → **whether the running agent process re-reads its config** (depends on each agent — **not guaranteeable**, only labelable as "relaunch pending"). Upstream already prints a banner about that third layer and admits it cannot detect whether the desktop app or an extension is running; we must not make an unverifiable promise about someone else's process. See DEV-PLAN §4.10 and AC-11.1.

### Consolidating existing rows: conservative, never automatic

Duplicates across agents can be detected heuristically (normalized `base_url` + `api_key`), but this **will wrongly merge deliberate distinctions** — using different keys for the same relay in different agents is perfectly normal.

Ship a migration wizard instead: "N duplicate groups detected" → confirm group by group → consolidate, taking a `create_db_backup` first. **Unchecked by default.**

### Credential concentration

Pooling stores one API key instead of N, so a leak's blast radius grows from 1 agent to 19. The database is plaintext SQLite.

**To verify in P3**: the export path (`export_config_to_file`), WebDAV sync, S3 sync and `create_db_backup` all carry a higher credential density after pooling — **whether they redact today has not been checked**. At minimum, exports must redact pool keys by default with an explicit opt-in "include secrets" checkbox.

---

## 7. 实施分期 / Implementation phases

**中文**

| 期 | 内容 | 交付判据 |
| --- | --- | --- |
| **P0 数据层** | `provider_pool` + `provider_assignment` 两张新表、`downstream_schema.rs`、DAO、投影函数（pool + assignment → `providers` 行） | 一份配置可指派给 ≥3 个 agent 并真实生效（无 UI） |
| **P1 服务层** | 指派/撤销命令、协议判定、不匹配时挂到该 agent 路由、扇出查询 | Tauri 命令层可用；判定逻辑有单测 |
| **P2 右栏 UI** | rail、拖拽指派、禁用原因、扇出警告 | 与截图界面并排可用，左栏选 agent 即切换指派上下文 |
| **P3 收拢与安全** | 迁移向导、导出脱敏、退役 `UniversalProviderPanel` | 存量重复可安全收拢；导出默认脱敏 |

每期独立可交付。P0 完成即打通核心用例。

**English**

| Phase | Scope | Done when |
| --- | --- | --- |
| **P0 Data layer** | Two new tables, `downstream_schema.rs`, DAOs, projection (pool + assignment → `providers` rows) | One config assignable to ≥3 agents and actually effective (no UI) |
| **P1 Service layer** | Assign/unassign commands, protocol decision, attaching to the agent's router on mismatch, blast-radius query | Tauri commands usable; decision logic unit-tested |
| **P2 Right rail UI** | Rail, drag-to-assign, disabled reasons, blast-radius warning | Usable beside the current UI; selecting a left-rail agent switches assignment context |
| **P3 Consolidation & safety** | Migration wizard, export redaction, retire `UniversalProviderPanel` | Existing duplicates can be consolidated safely; exports redact by default |

Each phase ships independently; the core use case works at the end of P0.

### 改动面与冲突暴露 / Footprint

| 触点 | 类型 | 冲突暴露 |
| --- | --- | --- |
| `src-tauri/src/downstream_schema.rs` | 新增 | 0 |
| `src-tauri/src/services/pool/` | 新增 | 0 |
| `src-tauri/src/commands/pool.rs` | 新增 | 0 |
| `src/components/pool/` | 新增 | 0 |
| 自有 i18n bundle | 新增 | **0（不动那 9 个 locale）** |
| `lib.rs`（`generate_handler!` 末尾 + 初始化调用） | 加性 2 行 | 该文件 415 次改动，靠 rerere |
| `App.tsx`（挂载右栏） | 小改 | 近 800 提交已跌出前 20，冷却中 |
| `AppSpec`（若需加"可否入池"位） | 枚举末尾追加 | 74 次，低频 |
| **不动**：`schema.rs`、9 个 locale、19 个 editor、presets | — | 规避掉 32.5% 并集热区的大头 |

整个功能只有 3 个上游文件触点，且全是最廉价的加性冲突。这个形状是刻意选择的。

---

## 8. 分发 / Distribution

**中文**

**"更多用户"的真门槛是签名与分发，不是代码。**

[release.yml](../.github/workflows/release.yml) 暴露的上游分发成本：

```
secrets.APPLE_CERTIFICATE / APPLE_CERTIFICATE_PASSWORD
secrets.APPLE_ID / APPLE_PASSWORD / APPLE_TEAM_ID
notarytool（macOS 公证）
secrets.TAURI_SIGNING_PRIVATE_KEY + _PASSWORD → latest.json
```

- **macOS**：需 Apple Developer 账号（$99/年）+ 证书 + 公证。否则用户下载本仓库的包会被 Gatekeeper 拦住，需右键→打开→再右键，对普通用户等于劝退。
- **Windows**：从 secret 名单中**看不到 Authenticode 证书**，据此推断上游的 MSI 也未签名（会触发 SmartScreen）。**这是机会**：一张代码签名证书（约 $100–400/年）即可在 installer 体验上超过原版。
- **自动更新**：`tauri signer generate` 生成自己的 minisign keypair、自己托管 `latest.json`、替换 `pubkey` + `endpoints`。
- **Homebrew**：上游是 `brew install --cask cc-switch`，需建自己的 tap 或另提 cask。
- **改名**（[§3](#3-许可与合规--license--compliance)）：同时是商标问题和增长问题——挂着别人名字的第三方分叉，用户没有理由选它而非原版。README 第一行写 lineage。
- **上游 7 个 workflow 需在下游删除或替换**：`release.yml` 缺签名 secret 必失败；`wsl2-nightly.yml` 是定时任务，会在本仓库公开反复刷失败记录。这同时也消掉一个冲突源。

> **诚实评估**：签名、分发、issue 处理、用户支持的工作量大于 P0+P1+P2 的代码总量，而且它是"更多用户"的唯一实际瓶颈。代码是这件事里最便宜的部分。

**English**

**The real barrier to adoption is signing and distribution, not code.**

Upstream's distribution cost, read off [release.yml](../.github/workflows/release.yml): the block above — Apple certificate + Apple ID/team credentials, `notarytool`, and a minisign key that signs `latest.json`.

- **macOS**: requires an Apple Developer account ($99/yr) plus certificate and notarization. Without it Gatekeeper blocks the download and users must right-click → Open → right-click again, which effectively deters non-developers.
- **Windows**: **no Authenticode certificate appears in the secret list**, so upstream's MSI is most likely unsigned too (SmartScreen warning). **This is the opening**: one code-signing certificate (~$100–400/yr) would beat the original on installer experience.
- **Auto-update**: `tauri signer generate` for your own minisign keypair, host your own `latest.json`, replace `pubkey` + `endpoints`.
- **Homebrew**: upstream is `brew install --cask cc-switch`; you need your own tap or a separate cask.
- **Rename** ([§3](#3-许可与合规--license--compliance)): both a trademark matter and a growth matter — users have no reason to pick an unnamed third-party fork over the original. State lineage in README line 1.
- **Delete or replace upstream's 7 workflows on the downstream branch**: `release.yml` fails without the signing secrets; `wsl2-nightly.yml` is scheduled and will publicly spam failures in this repo. This also removes a conflict source.

> **Honest assessment**: signing setup, distribution, issue triage and user support outweigh the combined code of P0+P1+P2, and they are the only real bottleneck to adoption. The code is the cheapest part of this.

---

## 9. 社区与贡献机制 / Community & contributing

**中文**

- **不需要 CLA。** MIT 意味着每个贡献天然继承 MIT，「贡献者 → 本仓库 → 上游」的许可链自动通畅（MIT→MIT 兼容）。这是选择这个上游项目最大的红利。
- **建议只加 DCO**（`Signed-off-by` + probot app）：成本近乎零、对贡献者友好，且足够支撑日后把贡献转赠上游——那时你能对维护者说清每行代码的来源。
- **复用上游 5 个 issue 模板**（`bug_report` / `feature_request` / `question` / `doc_issue`）改写为自有版本，加 PR 模板写明「本仓库改动不预设要进上游」。
- **本仓库同样需要一道 SCHEMA_VERSION 守卫**——我们有完全一样的版本号分配问题，直接抄上游 `schema-version.yml` 的思路。
- **CI 必须先跑通**，否则贡献者提 PR 无法判断好坏。脚本现成：`pnpm typecheck`、`pnpm test:unit`、`pnpm knip`、`cargo test`。
- **把 P0 拆成 3–5 个可独立完成的 issue 挂 `help wanted`**（例："两张新表 + DAO"、"pool→providers 投影函数"、"协议判定纯函数 + 单测"），比笼统招人有效得多。
- **关于 AI 生成代码的口径要早定**。上游 [CONTRIBUTING.md:501](../CONTRIBUTING.md) 明写「没有事先讨论的"路过式 PR"——**尤其是 AI 生成的**——可能会被直接关闭」。回上游时需正面说明人审与测试覆盖；本社区也应尽早定同样口径，否则后期维护成本全落在维护者身上。

**English**

- **No CLA needed.** Under MIT every contribution inherits MIT, so the chain "contributor → this repo → upstream" is clear (MIT→MIT compatible). The biggest dividend of forking this particular project.
- **Add only a DCO** (`Signed-off-by` + probot app): near-zero cost, contributor-friendly, and sufficient to hand contributions upstream later — at which point you can tell maintainers where every line came from.
- **Reuse upstream's 5 issue templates** (`bug_report` / `feature_request` / `question` / `doc_issue`) rewritten for this project, plus a PR template stating "changes here do not presuppose going upstream".
- **We need our own SCHEMA_VERSION guard** — identical version-allocation problem; copy the approach in upstream's `schema-version.yml`.
- **CI must work first**, or inbound PRs are unjudgeable. Scripts already exist: `pnpm typecheck`, `pnpm test:unit`, `pnpm knip`, `cargo test`.
- **Break P0 into 3–5 independently finishable issues tagged `help wanted`** ("two new tables + DAOs", "pool→providers projection", "protocol decision as a pure function + unit tests"). Far more effective than a vague call for contributors.
- **Set a policy on AI-generated code early.** Upstream's [CONTRIBUTING.md:501](../CONTRIBUTING.md) states that drive-by PRs with no prior discussion — *"especially AI-generated ones"* — may be closed unreviewed. When upstreaming, address this head-on (human review, test coverage); set the same expectation here early or maintenance cost lands entirely on you.

---

## 10. 回上游路径 / Upstreaming

**中文**

**措辞纠正**：我们**无法**把自己的分支合并进上游，只有上游维护者能合并。我们能做的是提 PR。

**两条线**

**线 A — 上游能吃下的地基**（目标是真被合并）

1. 协议判定：`wire_protocol × AppSpec` → 直连还是走路由。纯函数、无表、无 UI，最容易过审
2. 把 `UniversalProviderApps` 的三个硬编码 bool 换成 `AppSpec` 驱动——上游自己有动力做，因为每加一个 agent 都要改这个结构体
3. 把 universal providers 从 `settings` blob 迁到真表——这是上游的技术债（现在每次保存重写整坨 JSON），指出问题本身就是贡献

**线 B — 本仓库专属**（不打算回贡献）：右栏 rail、拖拽指派、收拢向导、扇出警告。

线 A 每被合并一块，merge 上游后自有 diff 就少一块——**冲突面积单调下降**。

**正确顺序**

1. 先用上游的 `feature_request.yml` 开 issue，描述**问题**（统一供应商只支持 3 个 agent、配置存在 settings blob 里、跨 agent 重复维护），**不要先贴实现**
2. 需要新表时，先 @ 维护者索要 schema 版本号——[schema-version.yml](../.github/workflows/schema-version.yml) 会**自动关闭**任何非 owner/collaborator 修改 `SCHEMA_VERSION` 的 PR，其自动回复明文要求先联系维护者（`@farion1231`、`@funkpopo`、`@YUZHEthefool`、`@Owlbay`、`@SaladDay`）
3. 分小 PR：地基 → 判定 → UI。UI 大概率不收，这是正常结果
4. **不要把右栏 Pool 作为整体 PR**——它与上游自己的「统一供应商」方向冲突，且需要新表

上游 [CONTRIBUTING.md:466](../CONTRIBUTING.md) 与 [:501](../CONTRIBUTING.md) 的口径：**新功能先开 Issue 讨论**；不适合项目方向的 PR 可能被关闭。

**English**

**Wording correction**: we **cannot** merge our branch into upstream; only upstream maintainers can merge. What we can do is open PRs.

**Two lines of work**

**Line A — foundation upstream can absorb** (goal: actually merged)

1. Protocol decision: `wire_protocol × AppSpec` → direct vs routed. Pure function, no tables, no UI — easiest to accept
2. Replace `UniversalProviderApps`' three hardcoded booleans with `AppSpec`-driven lookup — upstream has its own incentive, since every new agent forces a struct change
3. Move universal providers from the `settings` blob to a real table — this is upstream's technical debt (the whole JSON blob is rewritten on every save); merely identifying it is a contribution

**Line B — ours, not for upstreaming**: the right rail, drag-to-assign, consolidation wizard, blast-radius warning.

Every Line A piece that gets merged removes a chunk of our diff on the next upstream merge — **the conflict surface shrinks monotonically**.

**Correct order**

1. Open a `feature_request.yml` issue upstream describing the **problem** (Universal Provider supports only 3 agents; config lives in a settings blob; duplicate maintenance across agents). **Do not paste your implementation first.**
2. If new tables are needed, ask a maintainer to allocate a schema version first — [schema-version.yml](../.github/workflows/schema-version.yml) **auto-closes** any PR from a non-owner/non-collaborator that changes `SCHEMA_VERSION`, and its canned reply explicitly instructs contacting maintainers (`@farion1231`, `@funkpopo`, `@YUZHEthefool`, `@Owlbay`, `@SaladDay`)
3. Send small PRs: foundation → decision → UI. The UI being declined is a normal outcome.
4. **Never submit the right-rail Pool as a single PR** — it collides with upstream's own Universal Provider direction and needs new tables.

Upstream's [CONTRIBUTING.md:466](../CONTRIBUTING.md) and [:501](../CONTRIBUTING.md): **open an issue before building features**; PRs that don't fit the project's direction may be closed.

---

## 11. 待决问题与待批动作 / Open questions & pending actions

**中文**

### 待决问题

1. **是否为该产品支付 Apple Developer 账号（$99/年）？** 这个答案决定 P2/P3 的优先级顺序。不付，则右栏 UI 做得再好也只有开发者会用，策略上应先把力气放在上游 PR 与社区共识上。
2. **是否购买 Windows 代码签名证书？** 前提"上游未签名"**尚未核实**——判据是 `Get-AuthenticodeSignature <发布物>.exe` 返回 `Valid`（Tauri updater 的 `.sig` 不算）。核实后才知道这是不是差异点，见 DEV-PLAN §11 D-2。
3. **新产品名。** 需同时满足：不含 `CC Switch` 字样、可注册域名、不与上游官网/Logo 相似。
4. 导出 / 同步 / 备份路径当前是否脱敏 API Key —— **已核实**：四条路径全部携带明文 key，导出是唯一可合理脱敏处，同步/备份必须保真。见 DEV-PLAN §4.7 与 D-4。

### 待批动作（本文件写下时**均未执行**）

| # | 动作 | 说明 |
| --- | --- | --- |
| 1 | 基线 tag + 切 `downstream` 分支 + 开 rerere | 见 [§4](#4-分支策略与同步流程--branching--sync) 一次性准备；不依赖 fork，可本地先做 |
| 2 | `git config --global http.https://github.com.proxy ""` | 把 git 从 flaky 本地代理摘出来（附录 B）；改的是全局配置 |
| 3 | `git config --global user.email "<ID>+<USER>@users.noreply.github.com"` | 见下条；**趁 `downstream` 还是 0 提交时做，零成本** |
| 4 | 在 GitHub 创建仓库（公开） | 本次采用 GitHub Fork：保留 lineage 与 Compare/PR 按钮，且公开 fork 出现在上游 forks 列表 = 免费被发现 |

### 账号与元数据层（重要，趁 0 提交）

本仓库的 git 身份当前为全局与本地一致的 `sunjohn2002-ai` / **真实 Gmail**。该邮箱会被写进我们创建的每个 commit 对象并永久留在历史里；仓库公开则可被任意人抓取（GitHub commits API 直接返回），且会关联到账号（verified 标记、计入贡献图）。

修法：用 GitHub noreply 地址，并在 GitHub Settings → Emails 勾选 "Keep my email addresses private"。数字 ID 取自 `https://api.github.com/user` 的 `id` 字段。

**时机**：`downstream` 分支目前 0 提交，现在改零成本；有提交后需重写历史。

其余：保留 [LICENSE](../LICENSE) 与 `Copyright (c) 2025 Jason Young`；[.gitignore](../.gitignore) 已挡 `/.cc-switch`、`.env`、`/.claude` 等，真实 API Key 与内网地址存于 `~/.cc-switch/cc-switch.db`（仓库外），**不会被提交**；真正的泄露风险是手搓测试 fixture 时粘贴自己的真实配置——加 fixture 请手写假 Key。

**English**

### Open questions

1. **Will the product pay for an Apple Developer account ($99/yr)?** This answer reorders P2/P3. Without it the right rail is only usable by developers regardless of quality, and effort should go to upstream PRs and community consensus first.
2. **Buy a Windows code-signing certificate?** The premise — "upstream is unsigned" — is **unverified**: the test is `Get-AuthenticodeSignature <release>.exe` returning `Valid` (a Tauri updater `.sig` does not count). Verify before treating it as a differentiator; see DEV-PLAN §11 D-2.
3. **New product name.** Must avoid "CC Switch", be registrable as a domain, and not resemble upstream's site or logo.
4. Do the export / sync / backup paths redact API keys today — **verified**: all four carry plaintext keys; export is the one place redaction is safe, while sync/backup must stay faithful. See DEV-PLAN §4.7 and D-4.

### Pending actions (**not executed** when this file was written)

| # | Action | Notes |
| --- | --- | --- |
| 1 | Baseline tag + create `downstream` + enable rerere | See [§4](#4-分支策略与同步流程--branching--sync); does not depend on the remote repo, can be done locally now |
| 2 | `git config --global http.https://github.com.proxy ""` | Removes git from the flaky local proxy (附录 B / Appendix B); touches global config |
| 3 | `git config --global user.email "<ID>+<USER>@users.noreply.github.com"` | See below; **do it while `downstream` has 0 commits — free** |
| 4 | Create the repository (public) | Use GitHub Fork this time: keeps lineage and Compare/PR buttons, and a public fork appears in upstream's forks list = free discovery |

### Account and metadata layer (important, while at 0 commits)

Git identity here is `sunjohn2002-ai` plus a **real Gmail address**, identical globally and locally. That address is baked into every commit object we create and stays in history permanently; on a public repo it is scrapeable (GitHub's commits API returns it) and links to the account (verified badge, contribution graph).

Fix: use GitHub's noreply address and enable "Keep my email addresses private" in GitHub Settings → Emails. The numeric ID comes from `https://api.github.com/user` → `id`.

**Timing**: `downstream` has 0 commits, so this is free now; later it requires rewriting history.

Also: keep [LICENSE](../LICENSE) and `Copyright (c) 2025 Jason Young`. [.gitignore](../.gitignore) already covers `/.cc-switch`, `.env`, `/.claude` etc.; real API keys and internal addresses live in `~/.cc-switch/cc-switch.db`, outside the repo, and **will not be committed**. The actual leak vector is pasting your own live config into hand-written test fixtures — write fake keys in fixtures.

---

## 附录 A · 测量方法 / Measurement method

```bash
# 改动最频繁文件（全历史，排除 merge）
git log --format= --name-only --no-merges main | grep -v '^$' | sort | uniq -c | sort -rn

# 近 800 提交窗口的热区命中率（按提交去重，非行数）
git log --no-merges -n 800 --format="COMMIT:%h" --name-only main | awk '
  /^COMMIT:/ { flush(); seen=1; any=0; next }
  NF==0 { next }
  { if ($0 ~ /^src\/i18n\/locales\//) any=1 ; … }
  END { flush(); printf "%d / %d\n", hits, tot }'

# 发布节奏
git for-each-ref --format='%(refname:short)%09%(creatordate:short)' refs/tags | sort -k2
```

> 注意：用 `grep -c` 统计 `--name-only` 的输出会数成**行数**而非提交数——i18n 会得到 1154 这种虚高值（9 个文件 × 提交数）。必须按 `COMMIT:` 标记分桶去重。

## 附录 B · 环境事实 / Environment facts

开发机上已查明、会影响后续操作的三件事：

1. **git 走了一个 flaky 的本地代理。** `HTTP_PROXY` / `HTTPS_PROXY` / `ALL_PROXY` 指向**本机的一个环回端口**（端口值随机器与代理客户端而变，本文件刻意不复述），且是**持久化的用户级环境变量**（`HKCU\Environment`），而 Windows 系统代理是关的（`ProxyEnable = 0`）。所以浏览器走直连一切正常，只有认环境变量的工具（git / curl / npm / pip）被塞进该代理，而它对较大流量的 TLS 传输会**间歇**截断（`schannel: unexpected eof`、`expected 'acknowledgments'`、`failed to receive handshake`）。小请求通常侥幸、大请求易断——不是确定性故障，2026-12-14 复测小请求可正常通过，所以先看日志再下结论。
   **解法**：`git config --global http.https://github.com.proxy ""`（仅作用于 github.com）。实测绕开环境变量后渐进加深 10 轮全部成功。
2. **克隆原本是 depth=1 浅克隆**，只抓了 `main` 与 1 个 tag，没有共同祖先可寻，`merge` 会退化成无关历史合并。**已修复**：渐进加深至完整历史（4348 提交 / 110 tag）。一次性 `--unshallow` 在该代理下会中断，`--deepen=400` 分轮可行。
3. **`init.defaultbranch master`** 是全局设置，与本仓库的 `main` 不一致；不影响本仓库，但新建仓库时会别扭。

---

*本文档位于 `downstream/`，上游永不创建该路径 → 零合并冲突。修改本目录不需要考虑上游同步。*

</parameter>
<parameter=files>
[]