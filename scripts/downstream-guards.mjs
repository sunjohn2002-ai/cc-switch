#!/usr/bin/env node
/**
 * 下游分支自有的不变量守卫（DEV-PLAN §7 I-4 / I-5、§4.1 NFR-1 触点预算、§13.8 横幅规则）。
 *
 * 两种用法：
 *   1. CI 里直接跑：`node scripts/downstream-guards.mjs`（见 `.github/workflows/downstream-guards.yml`）；
 *   2. 被 `tests/config/downstreamGuards.test.ts` import，用合成输入证明"该红的会红"。
 *      —— 抄的是上游 `tests/config/ciWorkflow.test.ts` 的做法：**判断逻辑只有一份**，
 *         测试与 CI 跑的是同一份代码，不是两处各写一遍的平行实现。
 *
 * 这里刻意把"判断"与"取 git 数据"分开：前者是纯函数，能在任何机器上测；后者只在 CI 里跑。
 * 拿不到基线时**必须非零退出**——一条静默跳过的守卫比没有守卫更糟（DEV-PLAN §12 里那条
 * 指向不存在路径的 `git diff --quiet -- src-tauri/src/database/schema.rs` 就是教训：
 * 它永远通过，于是没人怀疑过它在不在工作）。
 */

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** DEV-PLAN §4.1 登记的受控触点；再加一个之前必须先改文档与 NFR-1（预算已满）。 */
export const CONTROLLED_TOUCHES = Object.freeze([
  "src-tauri/src/lib.rs", // 1 · mod + generate_handler（已用）
  "src/App.tsx", // 2 · 挂载右栏 + 中栏包层 + 收回分流（T-31 / D-10，已用）
  "README.md", // 4 · fork 横幅（已用）
  "src/components/providers/ProviderCardActions.tsx", // 5 · 投影行的 Delete 换成「收回」（T-37b / D-10，已用）
  "src/components/providers/ProviderCard.tsx", // 9 · 多传一行 providerId（T-37b / D-10，已用）
  "tests/config/localeParity.test.ts", // 6 · 让上游的"键都用得着"检查认我们的自有 bundle（已用）
  "tests/msw/handlers.ts", // 7 · 11 条 pool_* 的惰性默认答案（已用）
  "tests/integration/App.test.tsx", // 8 · 页头那颗「添加供应商」搬进池头后，去池头点它
  // 8/8 满（2026-12-16）：NFR-1 依次 ≤5 → ≤6 → ≤7 → ≤8，三条理由分别写在 §4.1 第 6/7、8、9 条。
  // 第 9 格买的是**一个字符串**——投影行菜单底部那条从「删除」变成「收回」。
  // 值不值这一格可以争论，争论的落点是：把 TOUCH_BUDGET 改回 7，守卫立刻把那一行报成违规，
  // 那时该改的是实现（回到"只分流、不改标签"），不是这条注释。
  // 再要第 9 格（比如 AppSpec 加位：前端 src/config/appSpecs.ts + 后端 app_config.rs）
  // 仍然先在 §4.1 写理由再把数字改大，不要在这里偷偷加行。
]);

/**
 * 我们自己的路径：这些随便改，不算触点。
 * 写成一条条明确的形状，不用"文件名含 pool 就算我们的"这种宽口径——
 * 上游真有一个 `src-tauri/src/proxy/upstream_pool.rs`，宽口径会把上游对它的改动放过。
 * 新增自有目录时在这里加一行，是有意的摩擦：让"这是谁的文件"这个决定留痕。
 */
export const OWN_PATH_PATTERNS = Object.freeze([
  /^downstream\//, // 设计与进度文档
  /^src-tauri\/src\/downstream\//, // 后端整个目录
  /^src\/types\/pool\.ts$/,
  /^src\/lib\/api\/pool\.ts$/,
  /^src\/lib\/query\/pool\.ts$/,
  /^src\/components\/pool\//, // 右栏组件（T-30 起）
  /^src\/i18n\/pool\//, // 自有 i18n bundle（T-34）：上游八份 locale 零 diff，I-5
  /^tests\/lib\/poolApi\.test\.ts$/,
  /^tests\/hooks\/poolQueries\.test\.tsx$/,
  /^tests\/components\/pool\//, // 右栏组件测试
  /^tests\/config\/downstreamGuards\.test\.ts$/,
  /^\.github\/workflows\/downstream-guards\.yml$/,
  /^scripts\/downstream-guards\.mjs$/,
]);

/**
 * NFR-1：最多几个上游文件被改。原本 ≤5；挂右栏那天被两个**测试替身/上游测试**
 * 文件顶到 6（`tests/msw/handlers.ts`、`tests/config/localeParity.test.ts`），
 * 中栏收回分流 + 中栏计数条再到 7，投影行菜单改标签再到 8。每一次都是按 §4.1 的
 * 书面流程先写理由再把数字改大——不是"超了就当成没超"：数字仍在这里算给你看，
 * 逐格账与三条理由见 DEV-PLAN §4.1 第 6/7、8、9 条。
 */
export const TOUCH_BUDGET = 8;

/** I-5：这八份文件由上游所有，我们一个字都不改（文案走我们自己的 bundle，T-34）。 */
export const LOCALE_DIR = "src/i18n/locales/";

/** I-4：`SCHEMA_VERSION` 与 `PRAGMA user_version` 的老家。 */
export const SCHEMA_HOME = "src-tauri/src/database/mod.rs";

const DOWNSTREAM_BANNER_START = "downstream:fork-banner:start";
const DOWNSTREAM_BANNER_END = "downstream:fork-banner:end";

export function isOwnPath(file) {
  return OWN_PATH_PATTERNS.some((re) => re.test(file));
}

/**
 * 把一份改动清单分成"我们自己的 / 登记过的触点 / 没登记的"。
 * 返回的 `unregistered` 就是要红的东西。
 */
export function classify(files) {
  const own = [];
  const touches = new Set();
  const unregistered = [];
  for (const file of files) {
    if (isOwnPath(file)) own.push(file);
    else if (CONTROLLED_TOUCHES.includes(file)) touches.add(file);
    else unregistered.push(file);
  }
  return { own, touched: [...touches], unregistered };
}

/** NFR-1：既不能碰没登记的上游文件，也不能超过 5 个。 */
export function checkTouchBudget(files) {
  const { touched, unregistered } = classify(files);
  const violations = unregistered.map(
    (file) =>
      `NFR-1：改到了没登记的上游文件 ${file}（要动它，先在 DEV-PLAN §4.1 登记）`,
  );
  if (touched.length > TOUCH_BUDGET) {
    violations.push(
      `NFR-1：受控触点用了 ${touched.length} 个，预算 ${TOUCH_BUDGET}：\n  ${touched.join("\n  ")}`,
    );
  }
  return violations;
}

/** I-5：locale 文件 diff 恒为空。 */
export function checkLocales(files) {
  return files
    .filter((file) => file.startsWith(LOCALE_DIR))
    .map(
      (file) =>
        `I-5：${file} 被改了。八份 locale 由上游所有，我们的文案走自己的 bundle（DEV-PLAN §4.7 / T-34）`,
    );
}

/**
 * I-4 的硬形式：上游那把版本梯的家（`database/mod.rs`）我们整份都不碰。
 * 我们没有任何理由改它——需要它的值时读就行（`pool_status` 就是这么报 upstream_schema_version 的）。
 */
export function checkSchemaHomeUntouched(files) {
  return files
    .filter((file) => file === SCHEMA_HOME)
    .map(
      () =>
        `I-4：${SCHEMA_HOME} 被改了。上游的 SCHEMA_VERSION 梯由上游分配，我们的版本写进 settings.downstream_schema_version（DEV-PLAN §13.5）`,
    );
}

/**
 * I-4：自有表不进 `SCHEMA_VERSION` 梯。
 * 只看 diff 正文里**真正被增删的那几行**：碰到 `SCHEMA_VERSION` 或 `user_version` 就红。
 * 我们自己的目录跳过——那里的 `//! 不占上游梯子` 这类注释、以及"证明上游没被动过"的
 * 断言测试，本来就得写下这两个词，逐行匹配会把它们当成违规（第一版就是这么误报了 7 条）。
 * 上游侧则一律算数：真去改版本梯、或在别处加迁移，都会命中。
 */
export function checkSchemaLadder(diffText) {
  const violations = [];
  let currentFile = null;
  for (const line of diffText.split(/\r?\n/)) {
    const hit = /^\+\+\+ b\/(.+)$/.exec(line);
    if (hit) {
      currentFile = hit[1];
      continue;
    }
    if (currentFile && isOwnPath(currentFile)) continue;
    if (!/^[+-]/.test(line) || /^(\+\+\+|---)/.test(line)) continue;
    const body = line.slice(1);
    if (/\bSCHEMA_VERSION\b|\buser_version\b/.test(body)) {
      violations.push(
        `I-4：${currentFile ?? "（未知文件）"} 的改动碰到版本梯：${body.trim()}。` +
          `我们的版本写进 settings.downstream_schema_version，不动上游那把梯（DEV-PLAN §13.5）`,
      );
    }
  }
  return violations;
}

/**
 * 横幅规则（§13.8 学到的）：哨兵块必须存在且各一次、必须在上游内容之上，
 * 而且块内**不能出现 `src=` / `href=`**——上游 `tests/config/readmeParity.test.ts`
 * 会按出现顺序逐个比对八份 README 的 `href=`/`src=`，只给英文版加一条就会让其余七份各红一条。
 */
export function checkBanner(readmeText) {
  const violations = [];
  const start = readmeText.indexOf(DOWNSTREAM_BANNER_START);
  const end = readmeText.indexOf(DOWNSTREAM_BANNER_END);
  if (start === -1 || end === -1 || end < start) {
    return ["fork 横幅哨兵缺失或顺序颠倒（DEV-PLAN §4.1 第 4 条）"];
  }
  const block = readmeText.slice(start, end);
  const offenders = [...block.matchAll(/(?:href|src)="[^"]*"/g)].map(
    (m) => m[0],
  );
  if (offenders.length > 0) {
    violations.push(
      `I-5-adjacent：横幅里出现了 ${offenders.join("、")}。` +
        `改成 Markdown 链接/图片语法，否则 readmeParity 会让其余七份 README 各红一条（§13.8）`,
    );
  }
  if (/<img\s/i.test(block)) {
    violations.push("横幅里出现了 <img>：请用 ![alt](path) 形式（同上）");
  }
  return violations;
}

/** 登记过的触点必须真的是仓库里的文件——防止文档指向一个不存在的路径。 */
export function checkRegistry({
  root = ROOT,
  docPath = "downstream/DEV-PLAN.md",
} = {}) {
  const violations = [];
  for (const file of CONTROLLED_TOUCHES) {
    if (!existsSync(path.join(root, file))) {
      violations.push(`受控触点登记了一个不存在的文件：${file}`);
    }
  }
  if (CONTROLLED_TOUCHES.length > TOUCH_BUDGET) {
    violations.push(
      `受控触点登记了 ${CONTROLLED_TOUCHES.length} 个，超过预算 ${TOUCH_BUDGET}`,
    );
  }
  const doc = existsSync(path.join(root, docPath))
    ? readFileSync(path.join(root, docPath), "utf8")
    : "";
  if (doc) {
    for (const file of CONTROLLED_TOUCHES) {
      if (!doc.includes(file)) {
        violations.push(`${file} 在脚本里登记了，但 ${docPath} §4.1 里没有它`);
      }
    }
  }
  return violations;
}

/**
 * NFR-1 / I-6 的第二半：**多少代码住在自有文件里**。
 * M1 出口要求 ≥90%（按新增行算），所以这里把它算出来报出去，而不是等 M1 那天临时想办法量。
 * 只统计新增行——删除上游的行同样危险，但那不是"占比"这个指标要回答的问题。
 */
export const OWN_LOC_BAR = 0.9;

export function summarizeDelta(numstatText) {
  let ownAdded = 0;
  let upstreamAdded = 0;
  const ownFiles = new Set();
  const upstreamFiles = new Set();
  for (const line of numstatText.split(/\r?\n/)) {
    const parts = line.split("\t");
    if (parts.length < 3) continue;
    const [addedRaw, , file] = parts;
    const addedLines = addedRaw === "-" ? 0 : Number(addedRaw);
    if (!Number.isFinite(addedLines) || addedLines <= 0) continue;
    if (isOwnPath(file)) {
      ownFiles.add(file);
      ownAdded += addedLines;
    } else {
      upstreamFiles.add(file);
      upstreamAdded += addedLines;
    }
  }
  const total = ownAdded + upstreamAdded;
  return {
    ownAdded,
    upstreamAdded,
    ownFiles: [...ownFiles],
    upstreamFiles: [...upstreamFiles],
    ownShare: total === 0 ? 1 : ownAdded / total,
  };
}

/** 全部纯检查打包一次跑完，供 CLI 与测试共用。 */
export function runChecks({ files, diffText, readmeText }) {
  return [
    ...checkTouchBudget(files),
    ...checkLocales(files),
    ...checkSchemaHomeUntouched(files),
    ...checkSchemaLadder(diffText),
    ...checkBanner(readmeText),
    ...checkRegistry(),
  ];
}

/** 取 git 数据。基线拿不到就抛错——静默跳过等于没有守卫。 */
export function readGit(base, { cwd = ROOT } = {}) {
  const git = (args) =>
    execFileSync("git", args, {
      cwd,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    });
  let resolvedBase = null;
  for (const candidate of base ? [base] : []) {
    try {
      git(["rev-parse", "--verify", "--quiet", `${candidate}^{commit}`]);
      resolvedBase = candidate;
      break;
    } catch {
      /* 换下一个候选 */
    }
  }
  if (!resolvedBase) {
    throw new Error(
      `拿不到基线提交（试过：${base || "（未指定）"}）。` +
        `CI 里要先 fetch 基线分支；本地则设 DOWNSTREAM_BASE=main。守卫不静默跳过。`,
    );
  }
  const mergeBase = git([
    "merge-base",
    `${resolvedBase}^{commit}`,
    "HEAD",
  ]).trim();
  const nameOnly = git(["diff", "--name-only", `${mergeBase}..HEAD`]);
  const diffText = git([
    "diff",
    `${mergeBase}..HEAD`,
    "--",
    "src-tauri/src",
    "src",
  ]);
  return {
    base: resolvedBase,
    mergeBase,
    files: nameOnly.split(/\r?\n/).filter(Boolean),
    diffText,
    numstat: git(["diff", "--numstat", `${mergeBase}..HEAD`]),
    readmeText: existsSync(path.join(cwd, "README.md"))
      ? readFileSync(path.join(cwd, "README.md"), "utf8")
      : "",
  };
}

/**
 * 基线候选，按"能不能代表分叉点"排：
 *   · `upstream/main` 的 merge-base 就是 fork 的分叉点，触点预算必须以它为准；
 *   · `origin/main` / `main` 是本地镜像，同一处分叉；
 *   · **不放 `origin/downstream`**：它是我们自己推出去的分支，merge-base 就是它自己，
 *     只能看到"今晚这几个提交"，会把预算算少——这类"看起来在工作、其实在少算"的口径
 *     比没有守卫更坏（DEV-PLAN §12 那条指向不存在路径的 diff 就是同类）。
 */
export const BASE_CANDIDATES = ["upstream/main", "origin/main", "main"];

function main() {
  const base = process.env.DOWNSTREAM_BASE || BASE_CANDIDATES.join(",");
  const candidates = base
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  let data;
  try {
    data = readGitFirstAvailable(candidates);
  } catch (error) {
    console.error(`✗ ${error.message}`);
    process.exit(2);
  }
  const violations = runChecks(data);
  const delta = summarizeDelta(data.numstat ?? "");
  const share = Math.round(delta.ownShare * 1000) / 10;
  if (delta.ownShare < OWN_LOC_BAR) {
    violations.push(
      `I-6：自有占比 ${share}% 低于 ${OWN_LOC_BAR * 100}%（新增行：自有 ${delta.ownAdded} · 上游 ${delta.upstreamAdded}）。把逻辑挪回自有文件，或按 §4.1 走书面流程`,
    );
  }
  console.log(
    `基线 ${data.base}（merge-base ${data.mergeBase.slice(0, 9)}）· 改动 ${data.files.length} 个文件`,
  );
  const { touched, own } = classify(data.files);
  console.log(
    `  自己的文件 ${own.length} 个 · 受控触点 ${touched.length}/${TOUCH_BUDGET}`,
  );
  if (touched.length > 0) console.log(`  触点：${touched.join(" · ")}`);
  console.log(
    `  新增行：自有 ${delta.ownAdded} · 上游 ${delta.upstreamAdded} → 自有占比 ${share}%（I-6 要求 ≥${OWN_LOC_BAR * 100}%）`,
  );
  if (violations.length === 0) {
    console.log("✓ 守卫全过（I-4 / I-5 / NFR-1 / 横幅）");
    return;
  }
  console.error(`✗ ${violations.length} 条违规：`);
  for (const v of violations) console.error(`  · ${v}`);
  process.exit(1);
}

function readGitFirstAvailable(candidates) {
  let lastError;
  for (const candidate of candidates) {
    try {
      return readGit(candidate);
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError ?? new Error("没有可用的基线候选");
}

if (
  process.argv[1] &&
  fileURLToPath(import.meta.url) === path.resolve(process.argv[1])
) {
  main();
}
