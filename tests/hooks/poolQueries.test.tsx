import type { ReactNode } from "react";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

const apiMocks = vi.hoisted(() => ({
  status: vi.fn(),
  setEnabled: vi.fn(),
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
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

import {
  poolKeys,
  useAssignPoolEntry,
  useCreatePoolEntry,
  useDeletePoolEntry,
  usePoolDecide,
  useAdoptPoolProviders,
  usePoolEntries,
  usePoolHolders,
  usePoolInventory,
  usePoolProvidersForApp,
  usePoolScan,
  usePoolStatus,
  useSetPoolEnabled,
  useUnassignPoolEntry,
  useUpdatePoolEntry,
} from "@/lib/query/pool";
import type { PoolStatus } from "@/types/pool";

/**
 * 池数据层的三条规矩（DEV-PLAN §4.6 / §13.1）：
 * **关闭时不查**、**开关联动缓存**、**写完要失效**。
 * 六态报告怎么渲染是组件的事，这里只保证报告原样送到组件手上。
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

const OFF_STATUS: PoolStatus = {
  enabled: false,
  schemaInstalled: null,
  upstreamSchemaVersion: 31,
};

describe("池查询的开关闸门", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("kill switch 关闭时一个池查询都不发", async () => {
    const { wrapper } = setup();
    renderHook(() => usePoolEntries(false), { wrapper });
    renderHook(() => usePoolProvidersForApp("claude", false), { wrapper });
    renderHook(() => usePoolDecide("claude", "anthropic", false), { wrapper });

    // 给 React 一帧时间；若闸门漏了，这里就会看见调用
    await Promise.resolve();
    expect(apiMocks.listEntries).not.toHaveBeenCalled();
    expect(apiMocks.providersForApp).not.toHaveBeenCalled();
    expect(apiMocks.decide).not.toHaveBeenCalled();
  });

  it("打开后才查，参数就是 appType / (appType, wire)", async () => {
    const { wrapper } = setup();
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.decide.mockResolvedValue({ outcome: "direct", canAssign: true });

    renderHook(() => usePoolEntries(true), { wrapper });
    renderHook(() => usePoolProvidersForApp("claude", true), { wrapper });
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

describe("池写命令的缓存联动", () => {
  beforeEach(() => {
    Object.values(apiMocks).forEach((fn) => fn.mockReset());
  });

  it("开关的返回值直接写回 status 缓存，不再多跑一次读", async () => {
    const { queryClient, wrapper } = setup();
    apiMocks.setEnabled.mockResolvedValue({
      ...OFF_STATUS,
      enabled: true,
      schemaInstalled: 1,
    });

    const hook = renderHook(() => useSetPoolEnabled(), { wrapper });
    await hook.result.current.mutateAsync(true);

    expect(queryClient.getQueryData(poolKeys.status())).toMatchObject({
      enabled: true,
      schemaInstalled: 1,
    });
    expect(apiMocks.status).not.toHaveBeenCalled();
  });

  it("编辑条目后，条目列表与各 agent 的投影状态一起被刷", async () => {
    const { wrapper } = setup();
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.listEntries.mockResolvedValue([]);

    const list = renderHook(() => usePoolProvidersForApp("claude", true), {
      wrapper,
    });
    const entries = renderHook(() => usePoolEntries(true), { wrapper });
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

    const list = renderHook(() => usePoolProvidersForApp("claude", true), {
      wrapper,
    });
    const holders = renderHook(() => usePoolHolders("pool-demo", true), {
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

  it("status 读一次就够，不轮询", async () => {
    const { wrapper } = setup();
    apiMocks.status.mockResolvedValue(OFF_STATUS);

    const hook = renderHook(() => usePoolStatus(), { wrapper });
    await waitFor(() => expect(hook.result.current.isSuccess).toBe(true));

    expect(apiMocks.status).toHaveBeenCalledTimes(1);
    expect(hook.result.current.data?.enabled).toBe(false);
  });

  it("新建条目只入池，并刷条目列表", async () => {
    const { wrapper } = setup();
    apiMocks.listEntries.mockResolvedValue([]);

    const entries = renderHook(() => usePoolEntries(true), { wrapper });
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

    const list = renderHook(() => usePoolProvidersForApp("claude", true), {
      wrapper,
    });
    const holders = renderHook(() => usePoolHolders("pool-demo", true), {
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
   * 首次运行那张卡的数据来源（AC-18.1）。它**故意不跟 kill switch 联动**：
   * 池还关着的时候就要能问"这台机器上有几家原版填过的供应商"，否则那个
   * "启用并收拢"的按钮没有话可说。这条测试钉的就是别哪天顺手把它改成 `enabled` 挡掉。
   */
  it("池关着也能读到存量计数，而候选清单要等池打开", async () => {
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

    const off = renderHook(() => usePoolInventory(), { wrapper: setup().wrapper });
    await waitFor(() => expect(off.result.current.isSuccess).toBe(true));
    expect(off.result.current.data?.readableRows).toBe(4);
    expect(apiMocks.inventory).toHaveBeenCalledTimes(1);

    // 候选清单受写闸门挡：没启用之前组件压根不会调它（enabled=false）
    const scan = renderHook(() => usePoolScan(false), { wrapper: setup().wrapper });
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
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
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
});
