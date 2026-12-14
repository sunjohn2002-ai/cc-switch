import { expect, it } from "vitest";
import type { PoolAssignment, PoolEntry } from "@/types/pool";

import { deriveRailView, driftedPoolIds } from "@/components/pool/poolState";

/**
 * 五态与计数条的算法本身（DEV-PLAN §4.6）。纯函数，所以这里不用渲染。
 *
 * 这些用例的存在理由是两个具体的错法：把"池关闭"显示成"池是空的"，
 * 以及分子数到了池里已经不存在的条目（N 比 M 大，计数条立刻自相矛盾）。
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

it("关闭压过一切：不显示成空池", () => {
  const view = deriveRailView({ enabled: false, entries: [], assignments: [] });
  expect(view.state).toBe("off");
  expect(view.counts).toEqual({ pooled: 0, assigned: 0, notAssigned: 0 });
});

it("开着、没条目 → empty", () => {
  expect(
    deriveRailView({ enabled: true, entries: [], assignments: [] }).state,
  ).toBe("empty");
});

it("分派一半 → partial，补集是没被分派的那些（同一份数据）", () => {
  const view = deriveRailView({
    enabled: true,
    entries: [entry("a"), entry("b"), entry("c")],
    assignments: [assign("a")],
  });
  expect(view.state).toBe("partial");
  expect(view.counts).toEqual({ pooled: 3, assigned: 1, notAssigned: 2 });
  expect(view.complement.map((e) => e.id)).toEqual(["b", "c"]);
});

it("全部署名 → allAssigned；enabled=false 的指派不算数", () => {
  const full = deriveRailView({
    enabled: true,
    entries: [entry("a"), entry("b")],
    assignments: [assign("a"), assign("b")],
  });
  expect(full.state).toBe("allAssigned");

  const disabled = deriveRailView({
    enabled: true,
    entries: [entry("a"), entry("b")],
    assignments: [assign("a"), assign("b", false)],
  });
  expect(disabled.counts.assigned).toBe(1);
  expect(disabled.state).toBe("partial");
});

it("漂移压过好消息：刚被跳过的那条不能被「全部已分派」盖住", () => {
  const view = deriveRailView({
    enabled: true,
    entries: [entry("a")],
    assignments: [assign("a")],
    driftedIds: ["a"],
  });
  expect(view.state).toBe("drift");
});

it("分子不数池里已经没有的条目（N 不能大于 M）", () => {
  const view = deriveRailView({
    enabled: true,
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
    enabled: true,
    entries: [entry("a")],
    assignments: [],
    driftedIds: ids,
  });
  // "c" 不在池里，不能把状态拖成 drift
  expect(view.driftedIds.has("c")).toBe(false);
});
