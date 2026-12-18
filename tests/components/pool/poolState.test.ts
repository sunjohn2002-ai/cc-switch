import { expect, it } from "vitest";
import type { PoolAssignment, PoolEntry } from "@/types/pool";

import {
  derivePoolView,
  deriveRailView,
  driftedPoolIds,
} from "@/components/pool/poolState";

/**
 * 四态与计数条的算法本身（DEV-PLAN §4.6）。纯函数，所以这里不用渲染。
 *
 * 用例的理由是两个具体的错法：分子数到了池里已经不存在的条目（N 比 M 大，计数条
 * 立刻自相矛盾），以及漂移被"全部已分派 ✓"这种好消息盖住。
 *
 * 以前这里还有一条"关闭压过一切，不能显示成空池"——`off` 那一态连着总开关一起在
 * DEV-PLAN §11 D-9 里删了（池没有关着的样子），所以那条用例也没有了对象。
 */

const entry = (id: string): PoolEntry => ({
  id,
  name: id,
  baseUrl: "https://192.0.2.10",
  apiKey: "sk-****fake",
  wire: "anthropic",
});
const assign = (
  poolId: string,
  enabled = true,
  appId = "claude",
): PoolAssignment => ({
  poolId,
  appId,
  enabled,
  isCurrent: false,
  inFailoverQueue: false,
  projectedHash: null,
});

it("没条目 → empty", () => {
  expect(deriveRailView({ entries: [], assignments: [] }).state).toBe("empty");
});

it("分派一半 → partial，补集是没被分派的那些（同一份数据）", () => {
  const view = deriveRailView({
    entries: [entry("a"), entry("b"), entry("c")],
    assignments: [assign("a")],
  });
  expect(view.state).toBe("partial");
  expect(view.counts).toEqual({ pooled: 3, assigned: 1, notAssigned: 2 });
  expect(view.complement.map((e) => e.id)).toEqual(["b", "c"]);
});

it("全部署名 → allAssigned；enabled=false 的指派不算数", () => {
  const full = deriveRailView({
    entries: [entry("a"), entry("b")],
    assignments: [assign("a"), assign("b")],
  });
  expect(full.state).toBe("allAssigned");

  const disabled = deriveRailView({
    entries: [entry("a"), entry("b")],
    assignments: [assign("a"), assign("b", false)],
  });
  expect(disabled.counts.assigned).toBe(1);
  expect(disabled.state).toBe("partial");
});

it("漂移压过好消息：刚被跳过的那条不能被「全部已分派」盖住", () => {
  const view = deriveRailView({
    entries: [entry("a")],
    assignments: [assign("a")],
    driftedIds: ["a"],
  });
  expect(view.state).toBe("drift");
});

it("分子不数池里已经没有的条目（N 不能大于 M）", () => {
  const view = deriveRailView({
    entries: [entry("a")],
    assignments: [assign("a"), assign("gone")],
  });
  expect(view.counts).toEqual({ pooled: 1, assigned: 1, notAssigned: 0 });
});

it("漂移只认还留在池里的那些条目", () => {
  const ids = driftedPoolIds([
    { poolId: "a", outcomes: [{ appId: "claude", state: "skippedDrift" }] },
    { poolId: "b", outcomes: [{ appId: "claude", state: "appliedLive" }] },
    { poolId: "c", outcomes: [] },
  ]);
  expect([...ids].sort()).toEqual(["a"]);

  const view = deriveRailView({
    entries: [entry("a")],
    assignments: [],
    driftedIds: ids,
  });
  // "c" 不在池里，不能把状态拖成 drift
  expect(view.driftedIds.has("c")).toBe(false);
});

/**
 * T-70 的那一行：接线在、投影行没了。
 *
 * 真机跑出来的——上游的删除只删它自己那张卡，我们的接线毫发无损地留在原地，
 * 于是右栏一直画着"已指派"，中栏却什么也没有。这里要钉住两件事：
 * ①那一行要单独说得出（`missingIds`）；②整栏状态**不许**因此换成第五态——
 * 四态说的是"这个 agent 与池的关系"，某一行数据不一致不该把整栏改名。
 */
it("接线在、投影行没了 → 那一行进 missingIds，整栏状态不变", () => {
  const view = deriveRailView({
    entries: [entry("a"), entry("b")],
    assignments: [
      { ...assign("a"), projected: false },
      { ...assign("b"), projected: false },
    ],
  });
  expect([...view.missingIds].sort()).toEqual(["a", "b"]);
  // 计数与状态按原样算：两行都没了仍然是"全部已分派"（那一行自己会道歉）
  expect(view.state).toBe("allAssigned");
  expect(view.counts).toEqual({ pooled: 2, assigned: 2, notAssigned: 0 });
});

it("后端没报 projected（老数据 / 老命令面）不当成缺失", () => {
  const view = deriveRailView({
    entries: [entry("a")],
    assignments: [assign("a")],
  });
  // 只有明确 projected === false 才算缺，`undefined` 是"不知道"，不是"没有"
  expect(view.missingIds.size).toBe(0);
});

it("池里已经没有的条目不进 missingIds（它也不进分子）", () => {
  const view = deriveRailView({
    entries: [entry("a")],
    assignments: [{ ...assign("gone"), projected: false }],
  });
  expect(view.missingIds.size).toBe(0);
  // 池里没有的那条不进分子（既有纪律，见上面"分子不数池里已经没有的条目"）
  expect(view.counts).toEqual({ pooled: 1, assigned: 0, notAssigned: 1 });
});

/**
 * 池自己的那一份（D-14）。与上面那组的关键差别：这里**没有"当前 agent"**——
 * 分子分母都是"条目 × 所有 agent"，所以切 agent 时它一个字节都不变。
 */
describe("derivePoolView（池自己的视图）", () => {
  it("空池 → empty", () => {
    expect(derivePoolView({ entries: [], assignments: [] }).state).toBe(
      "empty",
    );
  });

  it("有条目、没有任何 agent 持有 → idle，补集就是全部", () => {
    const view = derivePoolView({
      entries: [entry("a"), entry("b")],
      assignments: [],
    });
    expect(view.state).toBe("idle");
    expect(view.counts).toEqual({ pooled: 2, held: 0, unheld: 2 });
    expect(view.holders.size).toBe(0);
  });

  it("一条被两家持有、另一条没人拿 → held，持有者逐条给", () => {
    const view = derivePoolView({
      entries: [entry("a"), entry("b")],
      assignments: [assign("a", true, "claude"), assign("a", true, "codex")],
    });
    expect(view.state).toBe("held");
    expect(view.counts).toEqual({ pooled: 2, held: 1, unheld: 1 });
    expect(view.holders.get("a")?.map((holder) => holder.appId)).toEqual([
      "claude",
      "codex",
    ]);
    expect(view.holders.has("b")).toBe(false);
  });

  it("停用的持有者仍在名单里（界面划掉），但不算「被持有」", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [assign("a", false, "claude")],
    });
    expect(view.counts.held).toBe(0);
    expect(view.state).toBe("idle");
    expect(view.holders.get("a")?.[0]).toMatchObject({
      appId: "claude",
      enabled: false,
    });
  });

  it("某家的副本被上游删了 → attention，且只点名那一家", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [
        { ...assign("a", true, "claude"), projected: false },
        { ...assign("a", true, "codex"), projected: true },
      ],
    });
    expect(view.state).toBe("attention");
    expect(view.missing.get("a")).toEqual(["claude"]);
    expect(view.holders.get("a")?.map((holder) => holder.projected)).toEqual([
      false,
      true,
    ]);
  });

  it("后端没报 projected（undefined）不当成缺失", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [assign("a")],
    });
    expect(view.state).toBe("held");
    expect(view.missing.size).toBe(0);
  });

  it("池里已经没有的条目，它的接线不进任何计数", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [assign("gone"), { ...assign("gone"), projected: false }],
    });
    expect(view.counts).toEqual({ pooled: 1, held: 0, unheld: 1 });
    expect(view.holders.size).toBe(0);
    expect(view.missing.size).toBe(0);
  });

  it("从来没投影过的那一份不算「被删掉了」（T-70 的另一半）", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [
        {
          ...assign("a", true, "claude"),
          projected: false,
          everProjected: false,
        },
      ],
    });
    expect(view.missing.size).toBe(0);
    expect(view.notProjected.get("a")).toEqual(["claude"]);
    // 「行不在」就是一件要人看一眼的事，整栏仍然是 attention
    expect(view.state).toBe("attention");
  });

  it("投影过又没了 → 那才是「被删掉了」（T-70）", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [
        {
          ...assign("a", true, "claude"),
          projected: false,
          everProjected: true,
        },
      ],
    });
    expect(view.missing.get("a")).toEqual(["claude"]);
    expect(view.notProjected.size).toBe(0);
  });

  it("漂移压过好消息：刚被跳过的那条不能被「有持有者」盖住", () => {
    const view = derivePoolView({
      entries: [entry("a")],
      assignments: [assign("a")],
      driftedIds: ["a"],
    });
    expect(view.state).toBe("attention");
    expect([...view.driftedIds]).toEqual(["a"]);
  });
});
