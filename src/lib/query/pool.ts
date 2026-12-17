/**
 * Provider Pool 的 TanStack Query 层（下游分支自有；DEV-PLAN §4.1 / §4.6）。
 *
 * 三条规矩：
 *
 * 1. **写命令的返回原样交给组件**。`updateEntry` 返回逐 agent 的六态报告
 *    （DEV-PLAN §13.1），界面要把它逐条画出来；这里不折叠成"已保存"，也不弹
 *    toast——文案要进我们自己的 i18n bundle（T-34），不在数据层写死文案。
 * 2. **计数只出自一份数据**。扇出条的 `⌁2 ◌1 ⚠1` 用 `summarizeOutcomes()` 从同一份
 *    `outcomes` 数出来，不会出现"3 of 12"和"9 not assigned"互相打脸。
 * 3. **没有"池关着"这个状态**。曾经有一整套 kill switch（`usePoolStatus` /
 *    `useSetPoolEnabled` / 每条查询头上一个 `enabled` 参数），在人的一句话之后整块删了
 *    （DEV-PLAN §11 D-9）：池就是这款产品本身，右栏一挂载就查。今天还留着 `enabled`
 *    参数的三处（decide / scan / inventory）意思是"这个界面还活着吗"，不是"功能开着吗"。
 */

import {
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { poolApi } from "@/lib/api/pool";
import type {
  PoolDraft,
  PoolDraftRead,
  PoolEntryInput,
  PoolWire,
} from "@/types/pool";

/** query key 集中一处，失效时好对齐（照 `lib/query/proxy.ts` 的 `proxyKeys` 写法）。 */
export const poolKeys = {
  all: ["pool"] as const,
  entries: () => [...poolKeys.all, "entries"] as const,
  holders: (poolId: string) => [...poolKeys.all, "holders", poolId] as const,
  forApp: (appType: string) => [...poolKeys.all, "forApp", appType] as const,
  allAssignments: () => [...poolKeys.all, "allAssignments"] as const,
  decide: (appType: string, wire: string) =>
    [...poolKeys.all, "decide", appType, wire] as const,
  inventory: () => [...poolKeys.all, "inventory"] as const,
  scan: () => [...poolKeys.all, "scan"] as const,
  draft: (appType: string, poolId: string) =>
    [...poolKeys.all, "draft", appType, poolId] as const,
};

/** 上游那条 provider 列表查询的家（`["providers", appType]`，见 `lib/query/mutations.ts`）。 */
const PROVIDERS_KEY = ["providers"];

/**
 * 投影行**就是** `providers` 表里的一行，所以凡是会动到那一行的写，都必须顺手
 * 让上游那份列表查询过期（T-71）。
 *
 * 这条是**真机跑出来的**：指派之后右栏立刻变了、中栏那张卡却怎么都不出现，
 * 切一次页才冒出来；收回更糟——卡还留在原地，看着像那个 agent 还在用它。
 * 我们的 `["pool", ...]` 失效得很勤，漏的是别人家那一把 key。
 *
 * `appType` 省略 = 这次写扇出了多个 agent（编辑条目 / 删除条目），只能按前缀全覆盖。
 */
function invalidateAgentProviders(
  queryClient: ReturnType<typeof useQueryClient>,
  appType?: string,
) {
  queryClient.invalidateQueries({
    queryKey: appType ? [...PROVIDERS_KEY, appType] : PROVIDERS_KEY,
  });
}

/** 池的全部条目（右栏那一列）。 */
export function usePoolEntries() {
  return useQuery({
    queryKey: poolKeys.entries(),
    queryFn: () => poolApi.listEntries(),
  });
}

/** 点名效应（FR-7）：这个条目被哪些 agent 持有。删除确认框用。 */
export function usePoolHolders(poolId: string) {
  return useQuery({
    queryKey: poolKeys.holders(poolId),
    queryFn: () => poolApi.entryHolders(poolId),
    enabled: !!poolId,
  });
}

/** 中间那一列：某个 agent 现在挂着哪些池条目。 */
export function usePoolProvidersForApp(appType: string) {
  return useQuery({
    queryKey: poolKeys.forApp(appType),
    queryFn: () => poolApi.providersForApp(appType),
    enabled: !!appType,
  });
}

/** **全部**接线（D-14）：右栏与 agent 解耦之后读的是这一份，而不是"当前 agent 那一份"。 */
export function usePoolAllAssignments() {
  return useQuery({
    queryKey: poolKeys.allAssignments(),
    queryFn: () => poolApi.allAssignments(),
  });
}

/**
 * 一次问好几家的判定（"指派给 ▾" 那张菜单用）。
 *
 * 判定是确定性的纯函数，缓存到永远（`staleTime: Infinity`）：菜单第一次打开时发 N 条
 * `pool_decide`（N = 候选 agent 数，本机 IPC），之后同一条协议再打开都是零往返。
 * 菜单关着时 `enabled = false`，一条都不发。
 */
export function usePoolDecisions(
  appIds: string[],
  wire: PoolWire,
  enabled = true,
) {
  return useQueries({
    queries: appIds.map((appId) => ({
      queryKey: poolKeys.decide(appId, wire),
      queryFn: () => poolApi.decide(appId, wire),
      enabled: enabled && !!appId && !!wire,
      staleTime: Infinity,
    })),
  });
}

/**
 * 判定（`＋` 点不点得动 + 理由码）。纯函数、不碰库，所以新条目还没入库也能问。
 * 结果是确定性的，缓存到永远：变了只可能是因为我们改了登记表（那必然是一次发版）。
 */
export function usePoolDecide(appType: string, wire: PoolWire, enabled = true) {
  return useQuery({
    queryKey: poolKeys.decide(appType, wire),
    queryFn: () => poolApi.decide(appType, wire),
    enabled: enabled && !!appType && !!wire,
    staleTime: Infinity,
  });
}

/** 新建条目：只入池，不指派（FR-1）。 */
export function useCreatePoolEntry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: PoolEntryInput) => poolApi.createEntry(input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: poolKeys.entries() });
    },
  });
}

/**
 * 编辑条目 → 一次扇出（FR-11）。`onSuccess` 里刷新受影响的两处读数：
 * 条目本身（新值）与每个 agent 的投影行状态。报告本身交给组件渲染六态。
 */
export function useUpdatePoolEntry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: PoolEntryInput) => poolApi.updateEntry(input),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: poolKeys.entries() });
      // forApp 的 key 带 appType 后缀，用前缀失效才能一次覆盖所有 agent
      queryClient.invalidateQueries({ queryKey: [...poolKeys.all, "forApp"] });
      // 右栏读的是全部接线（D-14），编辑会改持有者那一格
      queryClient.invalidateQueries({ queryKey: poolKeys.allAssignments() });
      // 一次编辑 = 一次扇出：哪些 agent 的行被改了由后端决定，按前缀全覆盖
      invalidateAgentProviders(queryClient);
    },
  });
}

/** 删除条目（FR-13）。被拒时的名单解析见 `stillAssignedTo()`。 */
export function useDeletePoolEntry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      poolId,
      unassignAll,
    }: {
      poolId: string;
      unassignAll: boolean;
    }) => poolApi.deleteEntry(poolId, unassignAll),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: poolKeys.all });
      // 删除条目会先解除所有接线 = 每个持有者的投影行都要消失
      invalidateAgentProviders(queryClient);
    },
  });
}

/**
 * 把某个池条目翻译成 `appType` 的方言，好回填上游那张表单（D-11 / T-69）。
 * 只在对话框开着时问，且**每次打开都重新问**（`staleTime: 0`）：条目可能刚被别的
 * 窗口改过，拿旧值填进编辑框就是拿过期数据盖用户的东西。
 */
export function usePoolDraft(
  appType: string,
  poolId: string | null,
  enabled = true,
) {
  return useQuery({
    queryKey: poolKeys.draft(appType, poolId ?? ""),
    queryFn: () => poolApi.translate(appType, poolId) as Promise<PoolDraft>,
    enabled: enabled && !!appType && !!poolId,
    staleTime: 0,
  });
}

/**
 * 提交前把表单写出的方言解回池字段。**是一次 mutation 而不是 query**：
 * 它代表"用户按了保存"，失败要留在原地给用户看，不该被缓存成一份可复用结果。
 */
export function useDecodePoolDraft() {
  return useMutation({
    mutationFn: ({
      appType,
      settingsConfig,
    }: {
      appType: string;
      settingsConfig: Record<string, unknown>;
    }) =>
      poolApi.translate(
        appType,
        null,
        settingsConfig,
      ) as Promise<PoolDraftRead>,
  });
}

/** 指派（FR-3）与收回（FR-6）：两个都要刷新"这个 agent 挂了什么"和"这条被谁拿着"。 */
export function useAssignPoolEntry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ poolId, appType }: { poolId: string; appType: string }) =>
      poolApi.assign(poolId, appType),
    onSuccess: (_outcome, { poolId, appType }) => {
      queryClient.invalidateQueries({ queryKey: ["pool", "forApp"] });
      queryClient.invalidateQueries({ queryKey: poolKeys.holders(poolId) });
      // 右栏的持有者名单来自全部接线（D-14）
      queryClient.invalidateQueries({ queryKey: poolKeys.allAssignments() });
      // 指派会造出一张新卡片（T-71：不刷这条，中栏要切一次页才看得见）
      invalidateAgentProviders(queryClient, appType);
    },
  });
}

export function useUnassignPoolEntry() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ poolId, appType }: { poolId: string; appType: string }) =>
      poolApi.unassign(poolId, appType),
    onSuccess: (_outcome, { poolId, appType }) => {
      queryClient.invalidateQueries({ queryKey: ["pool", "forApp"] });
      queryClient.invalidateQueries({ queryKey: poolKeys.holders(poolId) });
      // 右栏的持有者名单来自全部接线（D-14）
      queryClient.invalidateQueries({ queryKey: poolKeys.allAssignments() });
      // 收回会让那张卡消失（或被手改过而降成本地供应商）——两种都得立刻看见
      invalidateAgentProviders(queryClient, appType);
    },
  });
}

// ─── 存量收拢（DEV-PLAN §4.11 / §4.13）─────────────────────────────────────

/**
 * 存量供应商计数。**一次写入都没有**（AC-18.1），也是唯一"我们自己的表还不存在时
 * 也成立"的读命令，所以右栏一挂载就发它，不用等任何东西。
 *
 * 参数 `active` 是"这个界面还活着"的意思（测试里可关）。曾经有一种误用是把池的
 * `enabled` 传进来——那会把首次运行入口自己关掉；池现在也没有开关可传了。
 */
export function usePoolInventory(active = true) {
  return useQuery({
    queryKey: poolKeys.inventory(),
    queryFn: () => poolApi.inventory(),
    enabled: active,
  });
}

/** 收拢候选。只在用户点开那张卡之后查（`enabled` 由组件控制）。 */
export function usePoolScan(enabled: boolean) {
  return useQuery({
    queryKey: poolKeys.scan(),
    queryFn: () => poolApi.scanProviders(),
    enabled,
    // 候选是一次一次的快照：每次打开对话框都要重新问一遍（源行可能已被原版改动）
    staleTime: 0,
  });
}

/** 收拢：只建池条目，所以刷"条目列表 + 计数"两处就够，不碰 forApp（没指派）。 */
export function useAdoptPoolProviders() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (sourceKeys: string[]) => poolApi.adoptProviders(sourceKeys),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: poolKeys.entries() });
      queryClient.invalidateQueries({ queryKey: poolKeys.inventory() });
      queryClient.invalidateQueries({ queryKey: poolKeys.scan() });
    },
  });
}
