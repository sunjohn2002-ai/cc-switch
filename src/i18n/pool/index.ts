/**
 * 我们自有的 i18n bundle（T-34）。
 *
 * 为什么单独一份、又为什么用 `addResourceBundle`：I-5 规定上游那八份
 * `src/i18n/locales/*.json` **零 diff**（守卫脚本与 `checkLocales` 盯着），
 * 而右栏需要几十个文案键。把键塞进上游文件会同时花掉八份文件的 diff 与合并冲突面；
 * 挂在自己的 bundle 上则一条 diff 都不产生，缺语言时 i18next 按 `fallbackLng`
 * 落到英文。今天只有 `en` 与 `zh` 两份，其余六语走回退——**这是一次明确的取舍**：
 * 与其交八份机器味译文，不如先让两种语言的文案定型。
 *
 * `deep = true`、`replaceExisting = false`：只增不改，绝不覆盖上游已有的键。
 */

// **取裸单例，不要 `@/i18n`**——这一条是被 `tests/integration/App.test.tsx` 逼出来的，
// 见下方 `registerPoolBundle` 的注释：上游的 `App.tsx` 里没有任何一条静态 import 指向
// `src/i18n/index.ts`（语言包的加载由别处发起）。我们的组件是挂在 `App.tsx` 上的，
// 一旦这里写成 `@/i18n`，就把"应用自己的 i18n 启动 + 拉语言包"整条链拉进了 App 的静态
// import 图——那条链在测试里原本还没跑完，测试因此看到的是键名；被我们提前之后它跑完了，
// 13 条断言就从"画出 nav.usage"变成"画出 Usage"。同一个 i18next 单例，两种接法，
// 差别是**我们的模块顺带改了应用的启动图**。
import i18n from "i18next";
import en from "./en.json";
import zh from "./zh.json";

const BUNDLES: Record<string, unknown> = { en, zh };

let registered = false;
let queued = false;

/**
 * 注册自有 bundle。幂等：重复调用（热更新、测试里反复 import）不会重复合并。
 * 由组件在自己的模块顶部调用，因此不需要动上游的 `src/i18n/index.ts`。
 *
 * **等 i18next 初始化完再并进去**。在 `init()` 之前 `addResourceBundle` 会让
 * `hasLoadedNamespace("translation")` 提前为真，react-i18next 于是把"语言包其实还没
 * 拉完"当成已就绪直接渲染——应用的加载语义不该由一个外挂 bundle 来改，所以这里挂到
 * `initialized` 上等一次。应用真实启动时我们多半排在前面（`main.tsx` 先 import 组件树），
 * 这一等是必须的，不是保险。
 */
export function registerPoolBundle(): void {
  if (registered) return;
  if (!i18n.isInitialized) {
    if (queued) return;
    queued = true;
    i18n.on("initialized", () => registerPoolBundle());
    return;
  }
  registered = true;
  for (const [language, resource] of Object.entries(BUNDLES)) {
    i18n.addResourceBundle(language, "translation", resource, true, false);
  }
}

/** 给测试用：不注册也能拿到键表，用来断言"组件问的键我们都有"。 */
export const poolResources = { en, zh } as const;
