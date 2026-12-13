# 公开文案 / Public copy

**用途**：本文件是 fork 公开位（仓库 Description 与 pinned issue）文案的**唯一事实源**。
GitHub 上的 About 与 issue 正文不会自动跟随本文件——**改了这里就必须重新粘贴一次**，
反向（在 GitHub 上顺手改了网页）则视为漂移，须回填本文件。

**为什么文案一律英文**：与 DEV-PLAN 的界面语言决定一致（UI 文案全英文）。公开位是给
路过的人看的，不是给维护者看的备忘；中文说明只留在本文件的斜体注记里。

**核实状态**：下文出现的每个事实都已在仓库里核实——19 个 agent
（[app_config.rs:324-344](../src-tauri/src/app_config.rs#L324-L344) 的 `AppType` 变体数）、
Universal Provider 覆盖 3 个 agent
（[provider.rs:838-845](../src-tauri/src/provider.rs#L838-L845) 只有 `claude` / `codex` / `gemini`）、
MIT 许可证（LICENSE，署名 Jason Young）、四条导出/同步/备份路径均明文携带 key（DEV-PLAN §4.7）。

---

## 1. Repository Description（About 栏）

*位置：仓库首页右侧 About → 齿轮 → Description。GitHub 上限 350 字符。*

**主用（实测 230 字符，上限 350）**

```
Downstream fork of cc-switch exploring a Provider Pool: define each LLM provider once, assign it to any of the 19 supported agents, and let one edit fan out to every holder. Design docs and UI mockups so far — no feature code yet.
```

**备短版（实测 137 字符）** — 若嫌长或在别的场合（如 GitHub Pages 元描述）复用

```
Provider Pool for cc-switch: one LLM provider entry, assigned to any of 19 agents. Design docs and UI mockups only — no feature code yet.
```

*两版都刻意写着 "no feature code yet"：现在 fork 上只有文档，公开位不能读起来像已发布的功能。*

---

## 2. Pinned issue

**Title**

```
Provider Pool: one provider entry, assigned to any of 19 agents — design docs open for comment
```

**Body（整段粘贴）**

````markdown
## Status

**Design stage only.** This branch holds strategy docs, an engineering plan and UI mockups — **no feature code yet**. The plan is public so the design can be argued with before anything is built.

Upstream `main` gets merged in on a weekly rhythm (upstream ships roughly every 1.5 days, so per-release syncing would mean merging daily). `main` in this fork always equals upstream latest, and the baseline is tagged `downstream-base-v4.0.53` — which means the diff between them is exactly this project's own work, nothing else.

## The problem

Each of the 19 supported agents keeps its own copy of a provider's base URL and API key. Using one vendor across a few agents means maintaining one credential in N places: rotating a key is N edits, and each copy is another plaintext leak. (Verified in this codebase: export, WebDAV sync, S3 sync and the DB backup path all carry keys in plaintext today.)

Upstream's Universal Provider shares a configuration across 3 agents — Claude, Codex, Gemini. This fork asks what the same idea looks like across all 19.

## The proposal

A **Provider Pool** in the right rail: a provider is defined once as a pool entry and *assigned* to agents. Assignment writes a per-agent projection; the pool entry stays the single editable source. Editing the entry fans the change out to every assigned agent in one save, and each agent gets its own outcome telling you which layer it reached — the app's database, that agent's local config file, or "your running editor hasn't reloaded it".

Three properties constrain every design choice here:

- **Additive only** — a pool entry never overwrites a config file it did not write. Drift is detected and shown, never silently repaired.
- **One write path** — every write to a live config file goes through the app's existing sanctioned writer, never a direct file write.
- **Kill switch** — one setting disables the whole feature and leaves every file exactly as it was found.

## Where to read

| Document | Contents |
| --- | --- |
| [PLAN.md](https://github.com/sunjohn2002-ai/cc-switch/blob/downstream/downstream/PLAN.md) | strategy, what this fork deliberately does *not* do, how it relates to upstream |
| [DEV-PLAN.md](https://github.com/sunjohn2002-ai/cc-switch/blob/downstream/downstream/DEV-PLAN.md) | requirements with acceptance criteria, capability model, command surface, milestones, risks |
| [provider-pool-rail.html](https://github.com/sunjohn2002-ai/cc-switch/blob/downstream/downstream/mockups/provider-pool-rail.html) | UI mockup v0.3 — open it in a browser: subset view, assign slot, edit fan-out, state coverage |

## Where your input would change the plan

Three open gates, each of which blocks a milestone:

1. **Would you want a signed, notarized macOS build?** Apple Developer costs $99/yr. Without it, macOS users clear Gatekeeper by hand on every install — tolerable for developers, not for everyone. This is the single biggest fork in the roadmap.
2. **Is a Windows build without a code-signing certificate still useful to you?** Expect a SmartScreen warning and no enterprise rollout.
3. **The name.** It has to avoid "CC Switch" and not resemble upstream's site or logo, and it fixes the app identifier and deep-link scheme, so it must be settled before anything is packaged. Suggestions welcome.

The most useful thing you can post, though: **which of these agents you actually run side by side, with the same vendor behind them.** That ordering decides what the pool UI has to handle first, and right now it is a guess.

## Ground rules

- Bugs in cc-switch itself belong upstream at [farion1231/cc-switch](https://github.com/farion1231/cc-switch). Issues here are about the Provider Pool design.
- Never paste a real API key or an internal URL into an issue — use `sk-****` and RFC 5737 documentation addresses (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`). Same rule for any fixture or screenshot attached here.
- UI copy is English-only.
- Pull requests are welcome; read DEV-PLAN §8 first. This fork keeps a hard limit on how many upstream files it modifies, and the UI's symbol set is under change control — both are what make weekly upstream merges survivable.

MIT, as upstream is. Credit for cc-switch belongs upstream; this is a downstream branch built on it, not a competing re-release.
````

---

## 3. 粘贴步骤

1. **先开 Issues**：Settings → General → Features → 勾 **Issues**（实测当前
   `has_issues = false`，fork 默认关）。Discussions 同一页可一并开，但它需要一个
   分类设置，且开了之后 issue 与 discussion 的分工要先想清楚。
2. **Description**：仓库首页右侧 About → ⚙ → 粘第 1 节主用版 → Save。
3. **Issue**：Issues → New issue → 粘 Title 与 Body → **Create**。
   此时它不会自动出现在醒目位置。
4. **Pin**：Issues 页右上 ⋯ → **Pin issue** → 选这条（默认最多 pin 3 条）。
5. 回本文件把第 1 节的字符数与 issue 编号补上，保持事实源与实际一致。

*没装 `gh`，GitHub 也没给本地凭据做 API 写用的口子，所以第 2–4 步只能你在浏览器点。
Description 与 issue 一旦公开即被索引；文案里所有可核实的事实我都核过，
但**措辞是否要更保守（尤其 gate 1/2 那两个像在做用户调研的问句）由你定**。*
