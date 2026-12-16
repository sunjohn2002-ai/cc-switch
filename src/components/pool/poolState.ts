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
