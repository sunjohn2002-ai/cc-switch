import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parse } from "yaml";

/**
 * 守卫自己的测试（T-02 的验收口径：**故意改一个 locale 文件 → 红**）。
 *
 * 这里不复制判断逻辑，直接 import CI 跑的那一份（`scripts/downstream-guards.mjs`），
 * 喂合成输入。写法照上游 `tests/config/ciWorkflow.test.ts`——它也是解析 ci.yml 后
 * 执行 workflow 里的脚本，而不是另写一份平行实现。
 *
 * 为什么用 `await import()` 加一份本地 interface，而不是顶部 `import`：脚本要保持
 * "CI 里 `node` 直接能跑"，所以是纯 JS；仓库的 `tsconfig.json` 没开 `allowJs`，
 * 而调 `tsconfig.json` 或 `knip.json` 都是动上游文件——为一个守卫脚本花掉一个受控
 * 触点不值（NFR-1 的触点预算很紧（今天 ≤6，DEV-PLAN §4.1 第 7 条））。签名漂移不会悄悄溜过去：函数改名或参数错位，
 * 下面这些断言会以"不是函数 / 结果不对"的形式直接红。
 * 那行 `@ts-expect-error` 会自己失效：等仓库哪天开了 `allowJs`，
 * TS 会报 "unused '@ts-expect-error' directive"，提醒我们把它删掉、改用真类型。
 */
interface DownstreamGuards {
  CONTROLLED_TOUCHES: readonly string[];
  OWN_LOC_BAR: number;
  TOUCH_BUDGET: number;
  BASE_CANDIDATES: readonly string[];
  isOwnPath(file: string): boolean;
  classify(files: readonly string[]): {
    own: string[];
    touched: string[];
    unregistered: string[];
  };
  checkTouchBudget(files: readonly string[]): string[];
  checkLocales(files: readonly string[]): string[];
  checkSchemaHomeUntouched(files: readonly string[]): string[];
  checkSchemaLadder(diffText: string): string[];
  checkBanner(readmeText: string): string[];
  checkRegistry(): string[];
  runChecks(input: {
    files: readonly string[];
    diffText: string;
    numstat: string;
    readmeText: string;
  }): string[];
  summarizeDelta(numstat: string): {
    ownAdded: number;
    upstreamAdded: number;
    ownFiles: string[];
    upstreamFiles: string[];
    ownShare: number;
  };
}

// 抑制必须紧贴**说明符那一行**：TS7016 报在字符串字面量的位置上，不是 `import(` 那一行。
const guards = (await import(
  // @ts-expect-error TS7016：脚本本体是纯 JS（CI 里 node 直接跑），仓库 tsconfig 未开 allowJs。
  "../../scripts/downstream-guards.mjs"
)) as unknown as DownstreamGuards;

const {
  BASE_CANDIDATES,
  CONTROLLED_TOUCHES,
  OWN_LOC_BAR,
  TOUCH_BUDGET,
  checkBanner,
  checkLocales,
  checkRegistry,
  checkSchemaHomeUntouched,
  checkSchemaLadder,
  checkTouchBudget,
  classify,
  isOwnPath,
  runChecks,
  summarizeDelta,
} = guards;

const root = path.resolve(__dirname, "../..");
const read = (rel: string) => readFileSync(path.join(root, rel), "utf8");

/** 我们自己那份 schema.rs 的改动长什么样（I-4 不能因为它误报）。 */
const OUR_OWN_SCHEMA_DIFF = `diff --git a/src-tauri/src/downstream/schema.rs b/src-tauri/src/downstream/schema.rs
--- a/src-tauri/src/downstream/schema.rs
+++ b/src-tauri/src/downstream/schema.rs
@@ -18,0 +19,3 @@
+pub const DOWNSTREAM_SCHEMA_VERSION: i32 = 1;
+pub const VERSION_KEY: &str = "downstream_schema_version";
`;

/** 有人把上游版本梯动了 —— 这才是 I-4 要抓的东西。 */
const UPSTREAM_LADDER_DIFF = `diff --git a/src-tauri/src/database/mod.rs b/src-tauri/src/database/mod.rs
--- a/src-tauri/src/database/mod.rs
+++ b/src-tauri/src/database/mod.rs
@@ -58,7 +58,7 @@
-pub(crate) const SCHEMA_VERSION: i32 = 31;
+pub(crate) const SCHEMA_VERSION: i32 = 32;
`;

const CLEAN_README = `<!-- ${"downstream:fork-banner:start"} · x -->
> ### This is a downstream fork
> [PLAN](downstream/PLAN.md)

![mockup](downstream/mockups/frame-A-main.png)
<!-- ${"downstream:fork-banner:end"} -->

<div align="center">
`;

describe("NFR-1 受控触点预算", () => {
  it("自己的目录与自有 pool 文件都不算触点", () => {
    const files = [
      "downstream/DEV-PLAN.md",
      "src-tauri/src/downstream/service.rs",
      "src/types/pool.ts",
      "src/lib/query/pool.ts",
      "src/components/pool/PoolRail.tsx",
      "scripts/downstream-guards.mjs",
    ];
    for (const file of files) expect(isOwnPath(file), file).toBe(true);
    expect(checkTouchBudget(files)).toEqual([]);
  });

  it("上游同名的 pool 文件不会被误认成我们的", () => {
    // src-tauri/src/proxy/upstream_pool.rs 是上游的文件
    expect(isOwnPath("src-tauri/src/proxy/upstream_pool.rs")).toBe(false);
    expect(
      checkTouchBudget(["src-tauri/src/proxy/upstream_pool.rs"]),
    ).toHaveLength(1);
  });

  it("没登记的上游文件立刻红，并点名它", () => {
    const violations = checkTouchBudget(["src/components/ProviderList.tsx"]);
    expect(violations).toHaveLength(1);
    expect(violations[0]).toContain("src/components/ProviderList.tsx");
    expect(violations[0]).toContain("DEV-PLAN");
  });

  it("登记过的触点算进预算，第 6 个红", () => {
    const six = [
      ...CONTROLLED_TOUCHES,
      "src/config/appSpecs.ts", // 第 6 个：没登记，也超预算
    ];
    const violations = checkTouchBudget(six);
    expect(violations.length).toBeGreaterThan(0);
    expect(violations.join("\n")).toContain("src/config/appSpecs.ts");
  });

  it("登记的触点数不超过预算本身", () => {
    expect(CONTROLLED_TOUCHES.length).toBeLessThanOrEqual(TOUCH_BUDGET);
  });
});

describe("I-5 locale 零 diff", () => {
  it("改一份 locale 就红（T-02 验收）", () => {
    const violations = checkLocales(["src/i18n/locales/zh.json"]);
    expect(violations).toHaveLength(1);
    expect(violations[0]).toContain("src/i18n/locales/zh.json");
  });

  it("我们自己的文档与后端不触发", () => {
    expect(
      checkLocales(["downstream/PLAN.md", "src-tauri/src/downstream/dao.rs"]),
    ).toEqual([]);
  });

  it("八份 locale 现在确实都在，守卫才有对象", () => {
    for (const lang of ["en", "zh", "zh-TW", "ja", "ko", "ru", "tr", "de"]) {
      expect(() => read(`src/i18n/locales/${lang}.json`)).not.toThrow();
    }
  });
});

describe("I-4 自有表不进上游版本梯", () => {
  it("动 SCHEMA_VERSION 就红，并指出是哪个文件", () => {
    const violations = checkSchemaLadder(UPSTREAM_LADDER_DIFF);
    expect(violations.length).toBeGreaterThan(0);
    expect(violations[0]).toContain("src-tauri/src/database/mod.rs");
  });

  it("我们自己那份 DOWNSTREAM_SCHEMA_VERSION 不误报", () => {
    expect(checkSchemaLadder(OUR_OWN_SCHEMA_DIFF)).toEqual([]);
  });

  it("我们目录里提到版本梯的注释与断言测试不算违规", () => {
    // 第一版在这里误报过 7 条：schema.rs 的 //! 注释、还有"证明上游没被动过"的测试
    const ourCommentsAndTests = `+++ b/src-tauri/src/downstream/schema.rs
+//! **不占上游的 \`SCHEMA_VERSION\` 梯子**
+conn.pragma_update(None, "user_version", 31).unwrap();
+"downstream schema must not move SCHEMA_VERSION bookkeeping"
`;
    expect(checkSchemaLadder(ourCommentsAndTests)).toEqual([]);
  });

  it("上游那把梯的家整个不许碰（硬形式）", () => {
    expect(
      checkSchemaHomeUntouched(["src-tauri/src/database/mod.rs"]),
    ).toHaveLength(1);
    expect(
      checkSchemaHomeUntouched(["src-tauri/src/downstream/schema.rs"]),
    ).toEqual([]);
  });

  it("上下文行（未改动的那行提到版本梯）不算违规", () => {
    const contextOnly = OUR_OWN_SCHEMA_DIFF.replace(
      "+pub const DOWNSTREAM_SCHEMA_VERSION: i32 = 1;",
      " pub const SCHEMA_VERSION: i32 = 31; // 只是上下文",
    );
    expect(checkSchemaLadder(contextOnly)).toEqual([]);
  });
});

describe("横幅规则（§13.8 学到的）", () => {
  it("Markdown 图片的横幅是干净的", () => {
    expect(checkBanner(CLEAN_README)).toEqual([]);
  });

  it("横幅里出现 src= 就红——readmeParity 会连带红七份", () => {
    const violations = checkBanner(
      CLEAN_README.replace(
        "![mockup](downstream/mockups/frame-A-main.png)",
        '<img src="downstream/mockups/frame-A-main.png" width="100%">',
      ),
    );
    expect(violations.length).toBeGreaterThan(0);
    expect(violations.join("\n")).toContain("readmeParity");
  });

  it("哨兵丢了也红（横幅不能悄悄消失）", () => {
    expect(checkBanner("# README only")).toHaveLength(1);
  });

  it("本仓库当前的 README 过这条", () => {
    expect(checkBanner(read("README.md"))).toEqual([]);
  });
});

describe("登记表与文档、与仓库对齐", () => {
  it("登记的上游文件都真实存在，且 DEV-PLAN §4.1 里有名字", () => {
    expect(checkRegistry()).toEqual([]);
  });

  it("全量跑一遍当前分支：今天没有违规", () => {
    // 只跑纯检查里与文档相关的那几项；改动清单来自 git，见 workflow。
    const violations = [
      ...checkTouchBudget(CONTROLLED_TOUCHES),
      ...checkBanner(read("README.md")),
      ...checkRegistry(),
    ];
    expect(violations).toEqual([]);
  });

  it("runChecks 把所有守卫串起来，violation 一路透传", () => {
    const violations = runChecks({
      files: ["src/i18n/locales/en.json", "src/App.tsx"],
      diffText: UPSTREAM_LADDER_DIFF,
      numstat: "1\t0\tsrc/i18n/locales/en.json\n",
      readmeText: CLEAN_README,
    });
    expect(violations.join("\n")).toContain("I-5");
    expect(violations.join("\n")).toContain("I-4");
  });

  it("classify 把一份混合清单分成三份账", () => {
    const result = classify([
      "downstream/PLAN.md",
      "src/lib/query/pool.ts",
      "README.md",
      "src/services/whatever.ts",
    ]);
    expect(result.own).toEqual(["downstream/PLAN.md", "src/lib/query/pool.ts"]);
    expect(result.touched).toEqual(["README.md"]);
    expect(result.unregistered).toEqual(["src/services/whatever.ts"]);
  });

  it("基线只认能代表分叉点的分支，不认我们自己的 downstream", () => {
    expect(BASE_CANDIDATES[0]).toBe("upstream/main");
    expect(BASE_CANDIDATES).toContain("main");
    // origin/downstream 的 merge-base 就是它自己，只能看到最近几个提交，会把预算算少
    expect(BASE_CANDIDATES).not.toContain("origin/downstream");
    expect(BASE_CANDIDATES).not.toContain("downstream");
  });
});

describe("I-6 自有占比（NFR-1 的另一半）", () => {
  const numstat = [
    "800\t0\tsrc-tauri/src/downstream/service.rs",
    "17\t0\ttests/hooks/poolQueries.test.tsx",
    "16\t0\tsrc-tauri/src/lib.rs",
    "9\t1\tREADME.md",
  ].join("\n");

  it("按新增行把改动分成自有与上游", () => {
    const delta = summarizeDelta(numstat);
    expect(delta.ownAdded).toBe(817);
    expect(delta.upstreamAdded).toBe(25);
    expect(delta.upstreamFiles.sort()).toEqual([
      "README.md",
      "src-tauri/src/lib.rs",
    ]);
    expect(delta.ownShare).toBeGreaterThan(OWN_LOC_BAR);
  });

  it("二进制文件（numstat 里是 -）与空输入都不炸", () => {
    expect(
      summarizeDelta("-\t-\tdownstream/mockups/frame-A-main.png\n\n").ownAdded,
    ).toBe(0);
    expect(summarizeDelta("").ownShare).toBe(1);
  });
});

describe("workflow 接线", () => {
  const workflow = parse(
    read(".github/workflows/downstream-guards.yml"),
  ) as WorkflowShape;

  interface Step {
    name?: string;
    run?: string;
    uses?: string;
  }
  interface WorkflowShape {
    name: string;
    jobs: Record<string, { steps: Step[] }>;
  }

  const allRuns = Object.values(workflow.jobs)
    .flatMap((job) => job.steps)
    .flatMap((step) => (step.run ? [step.run] : []))
    .join("\n");

  it("存在且真的调用那份脚本（脚本不会被悄悄摘掉）", () => {
    expect(allRuns).toContain("node scripts/downstream-guards.mjs");
  });

  it("前端 job 跑的是全量 test:unit，不是只跑我们的文件", () => {
    // §13.8：两次红都只有全量才看得见
    expect(allRuns).toMatch(/pnpm test:unit(?!\s+tests\/)/);
    expect(allRuns).toContain("pnpm typecheck");
    expect(allRuns).toContain("pnpm knip");
  });

  it("全量那一跑压了工人数，也不靠重试洗绿", () => {
    // 抖动的原因与实测见 DEV-PLAN §13.11：默认 15 个 fork 会把同一批文件挤红。
    // 两个 flag 必须成对出现——只给 --maxWorkers 会让 vitest 2.1 一个测试都不跑。
    expect(allRuns).toMatch(
      /pnpm test:unit --minWorkers=\d+ --maxWorkers=\d+%?/,
    );
    expect(allRuns).not.toMatch(/--retry/);
    // 也不许留 `if: failure()` 的续命步骤：红就是红
    expect(read(".github/workflows/downstream-guards.yml")).not.toContain(
      "if: failure()",
    );
  });

  it("后端 job 用 nextest 跑测试，并先单跑我们自己的模块", () => {
    // 与上游 ci.yml 一致：nextest --profile ci（超时与逐测试进程都在 src-tauri/.config/nextest.toml）
    expect(allRuns).toContain("cargo nextest run");
    expect(allRuns).toContain("test(downstream::)");
    expect(allRuns).toContain("cargo clippy");
    expect(allRuns).toContain("cargo fmt");
  });

  it("工作流只有只读权限，不写任何远端", () => {
    const yamlText = read(".github/workflows/downstream-guards.yml");
    expect(yamlText).toContain("contents: read");
    // 守卫只读代码，不建 issue、不发评论、不推分支
    expect(yamlText).not.toMatch(/(pull-requests|issues|deployments):\s*write/);
    expect(yamlText).not.toMatch(/git push/);
  });
});
