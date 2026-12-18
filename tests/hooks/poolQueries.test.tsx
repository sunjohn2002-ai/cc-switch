import type { ReactNode } from "react";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMocks = vi.hoisted(() => ({
  listEntries: vi.fn(),
  entryHolders: vi.fn(),
  providersForApp: vi.fn(),
  createEntry: vi.fn(),
  updateEntry: vi.fn(),
  deleteEntry: vi.fn(),
  assign: vi.fn(),
  unassign: vi.fn(),
  decide: vi.fn(),
  inventory: vi.fn(),
  scanProviders: vi.fn(),
  adoptProviders: vi.fn(),
  autoCollect: vi.fn(),
  allAssignments: vi.fn(),
  translate: vi.fn(),
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

import { usePoolOrderedProviders } from "@/components/pool/usePoolOrderedProviders";
import {
  useAssignPoolEntry,
  useCreatePoolEntry,
  useDeletePoolEntry,
  usePoolAutoCollect,
  usePoolDecide,
  useAdoptPoolProviders,
  usePoolEntries,
  usePoolHolders,
  usePoolInventory,
  usePoolProvidersForApp,
  usePoolScan,
  useUnassignPoolEntry,
  useUpdatePoolEntry,
} from "@/lib/query/pool";

/**
 * 池数据层要守的三件事（DEV-PLAN §4.6 / §13.1）：**一挂载就查且参数对上**、
 * **带 `active` 参数的那几条在界面没活着时不发**、**写完要失效**。
 * 六态报告怎么渲染是组件的事，这里只保证报告原样送到组件手上。
 *
 * 第一条以前叫"关闭时不查"：那一整套 kill switch（`usePoolStatus` /
 * `useSetPoolEnabled` / `poolKeys.status`）随 DEV-PLAN §11 D-9 整块删了，
 * 池没有"关着"这个状态，也就没有"关了不该发"的用例。
 */
function setup() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { queryClient, wrapper };
}

describe("池查询怎么发出去", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("还挂着但 active=false 的判定查询不会偷跑", async () => {
    const { wrapper } = setup();
    renderHook(() => usePoolDecide("claude", "anthropic", false), { wrapper });

    // 给 React 一帧时间；若 active 那道闸漏了，这里就会看见调用
    await Promise.resolve();
    expect(apiMocks.decide).not.toHaveBeenCalled();
  });

  it("一挂载就查，参数就是 appType / (appType, wire)", async () => {
    const { wrapper } = setup();
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.decide.mockResolvedValue({ outcome: "direct", canAssign: true });

    renderHook(() => usePoolEntries(), { wrapper });
    renderHook(() => usePoolProvidersForApp("claude"), { wrapper });
    const decide = renderHook(() => usePoolDecide("codex", "anthropic"), {
      wrapper,
    });

    await waitFor(() => expect(apiMocks.listEntries).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(apiMocks.providersForApp).toHaveBeenCalledWith("claude"),
    );
    await waitFor(() =>
      expect(apiMocks.decide).toHaveBeenCalledWith("codex", "anthropic"),
    );
    await waitFor(() =>
      expect(decide.result.current.data?.canAssign).toBe(true),
    );
  });

  it("判定查询不会因为 agent 不同而共用缓存", async () => {
    const { wrapper } = setup();
    apiMocks.decide.mockResolvedValue({ outcome: "routed", canAssign: true });
    const claude = renderHook(() => usePoolDecide("claude", "anthropic"), {
      wrapper,
    });
    const codex = renderHook(() => usePoolDecide("codex", "anthropic"), {
      wrapper,
    });
    await waitFor(() => expect(apiMocks.decide).toHaveBeenCalledTimes(2));
    expect(claude.result.current.isError).toBe(false);
    expect(codex.result.current.isError).toBe(false);
    expect(apiMocks.decide.mock.calls.map((c) => c[0])).toEqual([
      "claude",
      "codex",
    ]);
  });
});

describe("usePoolOrderedProviders（D-27）", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("池投影行按池条目的顺序排在最前，本地行保持相对顺序跟在后面", async () => {
    apiMocks.listEntries.mockResolvedValue([
      { id: "pool-deepseek", name: "DeepSeek" },
      { id: "pool-demo", name: "Demo Vendor" },
    ]);
    const input = {
      "pool-demo": { id: "pool-demo", name: "Demo Vendor" },
      local: { id: "local", name: "Local" },
      "pool-deepseek": { id: "pool-deepseek", name: "DeepSeek" },
    };
    const { wrapper } = setup();
    const { result } = renderHook(() => usePoolOrderedProviders(input), {
      wrapper,
    });
    await waitFor(() =>
      expect(Object.keys(result.current)).toEqual([
        "pool-deepseek",
        "pool-demo",
        "local",
      ]),
    );
    // ProviderList 还会按 sortIndex 再排一遍，所以临时索引必须按同一个顺序给
    const sorted = result.current as Record<string, { sortIndex?: number }>;
    expect(sorted["pool-deepseek"].sortIndex).toBe(0);
    expect(sorted["pool-demo"].sortIndex).toBe(1);
    expect(sorted.local.sortIndex).toBe(2);
  });
});

describe("池写命令的缓存联动", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("编辑条目后，条目列表与各 agent 的投影状态一起被刷", async () => {
    const { wrapper } = setup();
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.listEntries.mockResolvedValue([]);

    const list = renderHook(() => usePoolProvidersForApp("claude"), {
      wrapper,
    });
    const entries = renderHook(() => usePoolEntries(), { wrapper });
    await waitFor(() => expect(list.result.current.isSuccess).toBe(true));
    await waitFor(() => expect(entries.result.current.isSuccess).toBe(true));

    apiMocks.updateEntry.mockResolvedValue({ entry: {}, outcomes: [] });
    const edit = renderHook(() => useUpdatePoolEntry(), { wrapper });
    await edit.result.current.mutateAsync({
      id: "pool-demo",
      name: "Demo",
      baseUrl: "https://192.0.2.10",
      wire: "anthropic",
    });

    // 挂着的查询会立刻重取：用户看得见的是"这两处的数字变了"，不是一个失效标记
    await waitFor(() =>
      expect(apiMocks.providersForApp).toHaveBeenCalledTimes(2),
    );
    await waitFor(() => expect(apiMocks.listEntries).toHaveBeenCalledTimes(2));
  });

  it("指派之后既刷这个 agent 的列表，也刷这条的持有者名单", async () => {
    const { wrapper } = setup();
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.entryHolders.mockResolvedValue(["claude"]);

    const list = renderHook(() => usePoolProvidersForApp("claude"), {
      wrapper,
    });
    const holders = renderHook(() => usePoolHolders("pool-demo"), {
      wrapper,
    });
    await waitFor(() => expect(list.result.current.isSuccess).toBe(true));
    await waitFor(() => expect(holders.result.current.isSuccess).toBe(true));

    const assign = renderHook(() => useAssignPoolEntry(), { wrapper });
    apiMocks.assign.mockResolvedValue({
      appId: "claude",
      state: "waitsUntilSwitch",
    });
    await assign.result.current.mutateAsync({
      poolId: "pool-demo",
      appType: "claude",
    });

    await waitFor(() =>
      expect(apiMocks.providersForApp).toHaveBeenCalledTimes(2),
    );
    await waitFor(() => expect(apiMocks.entryHolders).toHaveBeenCalledTimes(2));
  });
});

describe("其余四个 hook", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("新建条目只入池，并刷条目列表", async () => {
    const { wrapper } = setup();
    apiMocks.listEntries.mockResolvedValue([]);

    const entries = renderHook(() => usePoolEntries(), { wrapper });
    await waitFor(() => expect(entries.result.current.isSuccess).toBe(true));

    apiMocks.createEntry.mockResolvedValue({ id: "pool-new", name: "Demo" });
    const create = renderHook(() => useCreatePoolEntry(), { wrapper });
    await create.result.current.mutateAsync({
      name: "Demo",
      baseUrl: "https://192.0.2.10",
      wire: "anthropic",
    });

    expect(apiMocks.createEntry).toHaveBeenCalledWith(
      expect.objectContaining({ name: "Demo" }),
    );
    await waitFor(() => expect(apiMocks.listEntries).toHaveBeenCalledTimes(2));
  });

  it("指派 / 收回也刷累加式应用的 live id 缓存（OpenCode 等靠它分「已添加」）", async () => {
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    const spy = vi.spyOn(client, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    apiMocks.assign.mockResolvedValue({
      appId: "opencode",
      state: "appliedLive",
    });
    const assign = renderHook(() => useAssignPoolEntry(), { wrapper });
    await assign.result.current.mutateAsync({
      poolId: "pool-demo",
      appType: "opencode",
    });
    const keys = spy.mock.calls.map((call) => call[0]?.queryKey?.join("/"));
    for (const expected of [
      "opencodeLiveProviderIds",
      "openclaw/liveProviderIds",
      "hermes/liveProviderIds",
      "zcode/liveProviderIds",
      "pi/currentState",
    ]) {
      expect(keys).toContain(expected);
    }

    spy.mockClear();
    apiMocks.unassign.mockResolvedValue({
      appId: "opencode",
      state: "appliedLive",
    });
    const unassign = renderHook(() => useUnassignPoolEntry(), { wrapper });
    await unassign.result.current.mutateAsync({
      poolId: "pool-demo",
      appType: "opencode",
    });
    const unKeys = spy.mock.calls.map((call) => call[0]?.queryKey?.join("/"));
    expect(unKeys).toContain("opencodeLiveProviderIds");
  });

  it("删除把 unassignAll 原样传下去（默认不连带收回）", async () => {
    const { wrapper } = setup();
    apiMocks.deleteEntry.mockResolvedValue({
      removed: "pool-demo",
      unassignedFrom: [],
    });

    const del = renderHook(() => useDeletePoolEntry(), { wrapper });
    await del.result.current.mutateAsync({
      poolId: "pool-demo",
      unassignAll: false,
    });
    expect(apiMocks.deleteEntry).toHaveBeenCalledWith("pool-demo", false);

    await del.result.current.mutateAsync({
      poolId: "pool-demo",
      unassignAll: true,
    });
    expect(apiMocks.deleteEntry).toHaveBeenCalledWith("pool-demo", true);
  });

  it("收回与指派刷同样两处读数", async () => {
    const { wrapper } = setup();
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.entryHolders.mockResolvedValue(["claude"]);

    const list = renderHook(() => usePoolProvidersForApp("claude"), {
      wrapper,
    });
    const holders = renderHook(() => usePoolHolders("pool-demo"), {
      wrapper,
    });
    await waitFor(() => expect(list.result.current.isSuccess).toBe(true));
    await waitFor(() => expect(holders.result.current.isSuccess).toBe(true));

    apiMocks.unassign.mockResolvedValue({
      appId: "claude",
      state: "waitsUntilSwitch",
    });
    const unassign = renderHook(() => useUnassignPoolEntry(), { wrapper });
    await unassign.result.current.mutateAsync({
      poolId: "pool-demo",
      appType: "claude",
    });

    expect(apiMocks.unassign).toHaveBeenCalledWith("pool-demo", "claude");
    await waitFor(() =>
      expect(apiMocks.providersForApp).toHaveBeenCalledTimes(2),
    );
    await waitFor(() => expect(apiMocks.entryHolders).toHaveBeenCalledTimes(2));
  });

  /**
   * 空态那句"检测到 N 家"的数据来源（AC-18.1）。这条读命令**一个字节都不写**，
   * 所以我们自己的表还没立起来时它也已经能说话；候选清单不一样——它要读
   * `provider_pool.source_key`，也正因为这样它只在对话框真的打开时才发。
   */
  it("计数一挂载就能读到，候选清单要等对话框打开", async () => {
    apiMocks.inventory.mockResolvedValue({
      onboardedAt: null,
      totalRows: 9,
      projectedRows: 0,
      officialRows: 3,
      readableRows: 4,
      unreadableRows: 2,
      sameAddressGroups: 1,
      perApp: [],
    });

    const count = renderHook(() => usePoolInventory(), {
      wrapper: setup().wrapper,
    });
    await waitFor(() => expect(count.result.current.isSuccess).toBe(true));
    expect(count.result.current.data?.readableRows).toBe(4);
    expect(apiMocks.inventory).toHaveBeenCalledTimes(1);

    // 对话框没打开（active=false）时候选清单一次都不发：它会写那把 Key 指纹的盐
    const scan = renderHook(() => usePoolScan(false), {
      wrapper: setup().wrapper,
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(apiMocks.scanProviders).not.toHaveBeenCalled();
    expect(scan.result.current.fetchStatus).toBe("idle");
  });

  it("收拢写完刷条目与计数，不去刷 forApp（那一步没指派任何东西）", async () => {
    apiMocks.adoptProviders.mockResolvedValue({
      created: [{ poolId: "pool-new", sourceKey: "claude:a", name: "A" }],
      already: [],
      failed: [],
    });
    // 自己搭 client：这条测试断言的正是"失效了哪些 key"，必须盯着同一个 client
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    const spy = vi.spyOn(client, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const adopted = renderHook(() => useAdoptPoolProviders(), { wrapper });
    adopted.result.current.mutate(["claude:a"]);
    await waitFor(() => expect(adopted.result.current.isSuccess).toBe(true));
    const keys = spy.mock.calls.map((call) => call[0]?.queryKey?.join("/"));
    expect(keys).toContain("pool/entries");
    expect(keys).toContain("pool/inventory");
    expect(keys.some((key) => key?.startsWith("pool/forApp"))).toBe(false);
  });

  it("自动收拢真补了条目才刷读数；没事可做时不发任何失效（D-23）", async () => {
    apiMocks.autoCollect.mockResolvedValueOnce({
      created: [{ poolId: "pool-new", sourceKey: "claude:a", name: "A" }],
      merged: [],
      already: [],
      failed: [],
    });
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
        mutations: { retry: false },
      },
    });
    const spy = vi.spyOn(client, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    const collected = renderHook(() => usePoolAutoCollect(), { wrapper });
    await collected.result.current.mutateAsync();
    const keys = spy.mock.calls.map((call) => call[0]?.queryKey?.join("/"));
    expect(keys).toContain("pool/entries");
    expect(keys).toContain("pool/inventory");

    spy.mockClear();
    apiMocks.autoCollect.mockResolvedValueOnce({
      created: [],
      merged: [],
      already: [],
      failed: [],
    });
    await collected.result.current.mutateAsync();
    expect(spy).not.toHaveBeenCalled();
  });
});
