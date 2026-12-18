/**
 * 右栏的派生状态（DEV-PLAN §4.6 的"五态"与计数条）。
 *
 * 单独一个纯函数文件，是因为五态这件事**必须由同一份数据算出来**：§4.6 要求
 * "任何计数（分母/分子）必须来自同一次查询"，如果每个组件各自 `filter` 一遍，
 * `N of M` 与 `Show not assigned (M-N)` 就有打架的空间。组件只渲染这里算好的结果。
 *
 * 这里不知道任何协议规则：能不能指派由后端的 `pool_decide` 说（I-8 判定表只有一份）。
 */

import type { ApplyOutcome, PoolAssignment, PoolEntry } from "@/types/pool";

/**
 * 右栏的四态（DEV-PLAN §4.6）。原先还有第五态 `off`，它随那个总开关一起删了
 * （DEV-PLAN §11 D-9）：池没有"关着"的样子可画。`drift` 只能由一次写侧的返回知道，见下。
 */
export type RailState = "empty" | "allAssigned" | "partial" | "drift";

export interface RailCounts {
  /** 池里一共多少条（分母 M） */
  pooled: number;
  /** 当前 agent 挂了几条（分子 N） */
  assigned: number;
  /** 补集大小 = M - N */
  notAssigned: number;
}

export interface RailView {
  state: RailState;
  counts: RailCounts;
  /** 当前 agent 挂着的池条目 id */
  assignedIds: Set<string>;
  /** 补集（还没分派给当前 agent 的那些），按池里的顺序 */
  complement: PoolEntry[];
  /** 被判定为漂移的池条目 id（来自最近一次写侧报告，见 `driftIdsFromOutcomes`） */
  driftedIds: Set<string>;
  /**
   * 接线在、投影行已经没了的条目 id（T-70）。**刻意不是第五态**：四态说的是
   * "这个 agent 与池的关系"，而这是"某一行的数据不一致"——它只影响那一行的说法，
   * 不该把整栏的状态名换掉（四态另有截图与测试钉着，见 §13.14 / §4.6）。
   */
  missingIds: Set<string>;
}

/**
 * 算出右栏要看的东西。
 *
 * 状态优先级是刻意的：`drift` 压过 `allAssigned` / `partial`，因为漂移是需要用户
 * 处理的事，不能被"全部已分派 ✓"这种好消息盖住。
 */
export function deriveRailView(input: {
  entries: PoolEntry[];
  assignments: PoolAssignment[];
  driftedIds?: Iterable<string>;
}): RailView {
  const { entries, assignments } = input;
  const assignedIds = new Set(
    assignments.filter((a) => a.enabled).map((a) => a.poolId),
  );
  // 池里没有的 id（比如刚被删掉的条目残留的指派）不进分子，否则 N 会比 M 大
  const known = new Set(entries.map((e) => e.id));
  const assigned = entries.filter((entry) => assignedIds.has(entry.id)).length;
  const driftedIds = new Set(
    [...(input.driftedIds ?? [])].filter((id) => known.has(id)),
  );
  // 投影行没了但接线还在的那些（后端在 `pool_providers_for_app` 里逐条报）
  const missingIds = new Set(
    assignments
      .filter((a) => a.projected === false && known.has(a.poolId))
      .map((a) => a.poolId),
  );
  const counts: RailCounts = {
    pooled: entries.length,
    assigned,
    notAssigned: entries.length - assigned,
  };

  let state: RailState;
  if (entries.length === 0) state = "empty";
  else if (driftedIds.size > 0) state = "drift";
  else if (assigned === entries.length) state = "allAssigned";
  else state = "partial";

  return {
    state,
    counts,
    assignedIds,
    complement: entries.filter((entry) => !assignedIds.has(entry.id)),
    driftedIds,
    missingIds,
  };
}

/**
 * 最近一次写侧留下的东西：哪个条目、逐 agent 结局。`pool_assign` 只回一个 agent 的
 * 结局，`pool_update_entry` 回整份扇出报告，两者都能折成这个形状。
 */
export interface RecentOutcome {
  poolId: string;
  outcomes: ApplyOutcome[];
}

/**
 * 从最近的几次写侧结果里挑出"这次有 agent 被跳过（漂移）"的池条目。
 *
 * 读路径今天不返回"漂没漂移"（那要拿生效文件重算指纹），所以漂移只能来自
 * 刚刚发生的那次写——这也正好是界面该说的话："你刚保存的这次，有 N 家没覆盖"，
 * 而不是凭空造一个读不出来的状态。
 */
export function driftedPoolIds(reports: RecentOutcome[]): Set<string> {
  const ids = new Set<string>();
  for (const report of reports) {
    if (report.outcomes.some((outcome) => outcome.state === "skippedDrift")) {
      ids.add(report.poolId);
    }
  }
  return ids;
}

// ─── 与 agent 无关的那一份（D-14）───────────────────────────────────────
//
// 上面那套 `deriveRailView` 说的是"**这个 agent** 与池的关系"，它今天仍然归中栏那条
// 计数条（`PoolAssignedView`）用。右栏从 D-14 起是**池自己的视图**：切 agent 时一个像素
// 都不许变，所以它另算一份——分子分母都是"条目 × 所有 agent"，不再有"当前 agent"这回事。

/**
 * 池自己的四态。与 `RailState` 是两回事，别混用：
 * - `empty` 池里一条都没有；
 * - `idle` 有条目，但还没有任何 agent 持有；
 * - `held` 至少有一条被持有；
 * - `attention` 有条目需要人看一眼（某个持有者的副本被上游删了 / 刚发生的写跳过了某家）。
 */
export type PoolState = "empty" | "idle" | "held" | "attention";

export interface HolderRef {
  appId: string;
  enabled: boolean;
  /** 这一份副本此刻还在不在（`undefined` = 后端没报，不当成缺失） */
  projected: boolean;
  /** 这一份**曾经**投影出来过吗（后端看的是接线行上的指纹） */
  everProjected: boolean;
}

export interface PoolCounts {
  pooled: number;
  /** 至少被一个 agent 持有的条目数 */
  held: number;
  unheld: number;
}

export interface PoolView {
  state: PoolState;
  counts: PoolCounts;
  /** poolId → 持有者（含 `enabled = false` 的，界面自己灰掉） */
  holders: Map<string, HolderRef[]>;
  /** poolId → 副本已被上游删掉的那些 agent（T-70；这是逐 agent 的事实） */
  missing: Map<string, string[]>;
  /**
   * poolId → **从来没投影出来过**的那些 agent。
   *
   * 与 `missing` 是两件事：`missing` 是"投影出来过、后来那一行没了"（说"被删掉了"），
   * 这里的是"一次都没投影出来"（被判定拒了、或者投影失败了）——这里说"被删掉了"是
   * 撒谎，没有东西被删过。
   */
  notProjected: Map<string, string[]>;
  driftedIds: Set<string>;
}

/**
 * 算出右栏（池自己的视图）要看的东西。
 *
 * 两条纪律与 `deriveRailView` 一样：一切计数出自同一份数据；协议能不能说由后端判定表
 * 说了算（这里不知道任何协议规则）。多一条：**池里已经没有的条目，其接线不进任何计数**，
 * 否则"持有者"会点到一条已经不存在的条目上。
 */
export function derivePoolView(input: {
  entries: PoolEntry[];
  assignments: PoolAssignment[];
  driftedIds?: Iterable<string>;
}): PoolView {
  const known = new Set(input.entries.map((entry) => entry.id));
  const holders = new Map<string, HolderRef[]>();
  const missing = new Map<string, string[]>();
  const notProjected = new Map<string, string[]>();
  for (const assignment of input.assignments) {
    if (!known.has(assignment.poolId)) continue;
    const list = holders.get(assignment.poolId) ?? [];
    list.push({
      appId: assignment.appId,
      enabled: assignment.enabled,
      projected: assignment.projected !== false,
      everProjected: assignment.everProjected !== false,
    });
    holders.set(assignment.poolId, list);
    if (assignment.projected === false) {
      // 「行不在」分两种，说的话不一样：投影过又没了 = 被删了（T-70）；
      // 从来没投影过 = 一次都没成功过，不能说"被删了"。
      const bucket =
        assignment.everProjected === false ? notProjected : missing;
      const gone = bucket.get(assignment.poolId) ?? [];
      gone.push(assignment.appId);
      bucket.set(assignment.poolId, gone);
    }
  }

  let held = 0;
  for (const list of holders.values()) {
    if (list.some((holder) => holder.enabled)) held += 1;
  }
  const driftedIds = new Set(
    [...(input.driftedIds ?? [])].filter((id) => known.has(id)),
  );

  let state: PoolState;
  if (input.entries.length === 0) state = "empty";
  else if (missing.size > 0 || notProjected.size > 0 || driftedIds.size > 0)
    state = "attention";
  else if (held > 0) state = "held";
  else state = "idle";

  return {
    state,
    counts: {
      pooled: input.entries.length,
      held,
      unheld: input.entries.length - held,
    },
    holders,
    missing,
    notProjected,
    driftedIds,
  };
}
