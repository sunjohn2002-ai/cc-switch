import { readFileSync } from "node:fs";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { beforeAll, describe, expect, it } from "vitest";

import { poolResources, registerPoolBundle } from "@/i18n/pool";

/**
 * 自有 i18n bundle（T-34）的两条底线。
 *
 * 1. **不碰上游那八份文件**（I-5）：所有右栏文案都活在这个 bundle 里，
 *    挂载方式是 `addResourceBundle`，不是改 `src/i18n/locales/*.json`。
 * 2. **两种语言的键要对齐**。中文今天故意只交一份（其余六语走 `fallbackLng`），
 *    但同一棵键树不能悄悄少一个分支——那正是"切到中文出现裸键"的来源。
 */

/** 摊平成 `a.b.c` 形式的叶子路径集合；复数后缀折回主干。 */
function leafKeys(value: unknown, prefix = ""): Set<string> {
  const out = new Set<string>();
  if (value === null || typeof value !== "object") {
    out.add(prefix);
    return out;
  }
  for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
    const path = prefix ? `${prefix}.${key}` : key;
    // i18next v23+ 用 `_one` / `_other`（以及少数语言的 `_few` 等）做复数变形
    const base = path.replace(/_(one|two|few|many|other|zero)$/, "");
    for (const leaf of leafKeys(child, base)) out.add(leaf);
  }
  return out;
}

const enKeys = leafKeys(poolResources.en);
const zhKeys = leafKeys(poolResources.zh);

it("bundle 挂在 pool.* 下面，不越界写别的命名空间", () => {
  for (const key of enKeys) {
    expect(key.startsWith("pool.")).toBe(true);
  }
});

it("英文有的键，中文都有（复数变形折回主干后比）", () => {
  const missing = [...enKeys].filter((key) => !zhKeys.has(key));
  expect(missing).toEqual([]);
});

it("中文没有只属于自己的键（那种键在英文界面上会露出裸键）", () => {
  const extra = [...zhKeys].filter((key) => !enKeys.has(key));
  expect(extra).toEqual([]);
});

// jsdom 那批用例由 tests/setupTests.ts 统一 init 过（空资源，好让断言看得见键名）；
// 这里不假设它跑过，所以缺什么补什么——测的是"我们的 bundle 会不会并进去"，
// 不是"上游的初始化长什么样"。
beforeAll(async () => {
  if (i18n.isInitialized) return;
  await i18n.use(initReactI18next).init({
    lng: "en",
    resources: { en: { translation: {} }, zh: { translation: {} } },
    interpolation: { escapeValue: false },
  });
});

it("bundle 不许把应用的 i18n 启动图拽进组件树", () => {
  // 上游 `src/i18n/index.ts` 在 `App.tsx` 的静态 import 图**之外**（语言包由别处发起）。
  // 我们的组件挂在 App 上，这个文件一旦 `import ... from "@/i18n"`，就等于替应用提前
  // 发起语言包加载：`tests/integration/App.test.tsx` 里 13 条断言依赖"那时还没加载完"。
  // 取裸单例（`i18next`）是同一个对象，却不动那张图。
  const source = readFileSync("src/i18n/pool/index.ts", "utf8");
  expect(source).not.toMatch(/from\s+"@\/i18n"/);
});

it("注册是幂等的，而且真的并进全局实例", () => {
  registerPoolBundle();
  registerPoolBundle();
  expect(i18n.getResource("en", "translation", "pool.title")).toBeTruthy();
  expect(i18n.getResource("zh", "translation", "pool.title")).toBeTruthy();
  // 五个理由码必须有文案：判定表新增一个码而界面没词，右栏就会画裸码
  for (const code of [
    "OFFICIAL_NOT_POOLABLE",
    "PROTOCOL_UNSUPPORTED_NO_ROUTER",
    "PROTOCOL_VIA_ROUTER",
    "ROUTER_CANNOT_CONVERT",
    "CAPABILITY_UNKNOWN",
  ]) {
    expect(
      i18n.getResource("en", "translation", `pool.reason.${code}`),
      code,
    ).toBeTruthy();
  }
});

describe("理由码与六个结局都有词", () => {
  it("六个 ApplyState 各有文案", () => {
    for (const state of [
      "appliedLive",
      "waitsUntilSwitch",
      "skippedDrift",
      "needsRouter",
      "blocked",
      "failed",
    ]) {
      expect(
        i18n.getResource("en", "translation", `pool.outcome.${state}`),
        state,
      ).toBeTruthy();
    }
  });
});

/**
 * 右栏每个状态的句子必须**每种语言里都互相不一样**。
 *
 * 遍历的是 `pool.state.*` 的键干，所以状态加减它都跟着，不用改这里——要改的是文案。
 * 今天三个有句子的状态（`allAssigned` / `partial` / `drift`）：第四个 `empty` 说的是
 * 那张卡（`pool.empty.*`），第五个 `off` 已经在 D-9 里随开关删了。
 *
 * 这条是被真应用逼出来的：中文那版 `allAssigned` 与 `partial` 曾写成同一句话，
 * 于是"全部已分派"和"分派了一半"在界面上长得一模一样——五态塌成三态，而且塌得
 * 很安静，因为组件测试渲染的是英文，`allAssigned` 与 `partial` 在英文里本来就不同。
 * 换句话说：**只测一种语言的文案，测不出"状态在另一种语言里消失了"。**
 */
describe("每个状态的句子在每种语言里互不相同", () => {
  // `poolResources` 的字面量类型没有字符串索引签名，按语言遍历要先给一个视图
  const perLanguage = poolResources as Record<
    string,
    { pool: { state: Record<string, string> } }
  >;
  for (const language of Object.keys(perLanguage)) {
    it(language, () => {
      const state = perLanguage[language].pool.state;
      // 复数变形折回主干：一个状态 = 一个键干
      const byStem = new Map<string, Set<string>>();
      for (const [key, value] of Object.entries(state)) {
        const stem = key.replace(/_(one|two|few|many|other|zero)$/, "");
        if (!byStem.has(stem)) byStem.set(stem, new Set());
        byStem.get(stem)!.add(value);
      }
      // 每个状态都得有词
      expect([...byStem.keys()].sort()).toEqual(
        expect.arrayContaining(["allAssigned", "drift", "partial"]),
      );
      // 同一句话不能同时属于两个状态
      const collisions: string[] = [];
      for (const a of byStem) {
        for (const b of byStem) {
          if (a[0] >= b[0]) continue;
          for (const text of a[1]) {
            if (b[1].has(text)) collisions.push(`${a[0]} == ${b[0]}: ${text}`);
          }
        }
      }
      expect(collisions).toEqual([]);
    });
  }
});

/**
 * 同一屏上并排的按钮，在**每种语言里**都得叫不同名字。
 *
 * 这是上一条（五态塌态）的同类问题，只是换了个位置：把右栏那颗「添加」改成
 * 「添加到池」之后，英文里它和表单提交键（当时也叫 `Add to pool`）撞成同一个
 * accessible name；中文那版叫「加入池」，不撞，所以中文界面上看不出问题，
 * 而 `queryAllByRole` 只能撞出一个"两颗按钮"的失败——两条都红才说明是真问题。
 */
describe("同屏按钮的标签在每种语言里互不相同", () => {
  // 同屏 = 会一起出现在右栏那一片区域里的标签（池头那颗「添加供应商」来自上游
  // locale，不在这一份 bundle 里，所以它撞不撞由 `PoolRail.test.tsx` 盯着）
  // 原来盯的是 `pool.add` / `pool.form.submit` / `pool.form.cancel`：那条次级链接和
  // 我们自造的小表单。D-14 撤了链接、D-15 把表单换成了原版整页（它的按钮文案来自
  // 上游 locale），那三把键都不存在了。今天同一行上并排的是这三颗。
  const SIDE_BY_SIDE = [
    "pool.row.assign",
    "pool.row.unassign",
    "pool.row.edit",
  ];

  function label(bundle: unknown, path: string): string {
    const value = path
      .split(".")
      .reduce<unknown>(
        (acc, part) =>
          acc && typeof acc === "object"
            ? (acc as Record<string, unknown>)[part]
            : undefined,
        bundle,
      );
    expect(typeof value === "string" && value.length > 0, path).toBe(true);
    return value as string;
  }

  const perLanguage = poolResources as Record<string, unknown>;
  for (const language of Object.keys(perLanguage)) {
    it(language, () => {
      const labels = SIDE_BY_SIDE.map((key) =>
        label(perLanguage[language], key),
      );
      expect(labels.filter((l, i) => labels.indexOf(l) !== i)).toEqual([]);
    });
  }
});
