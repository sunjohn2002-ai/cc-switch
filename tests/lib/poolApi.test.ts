import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import { poolApi } from "@/lib/api/pool";
import {
  stillAssignedTo,
  summarizeOutcomes,
  type ApplyOutcome,
  type ApplyState,
  type PoolEntryInput,
} from "@/types/pool";

/**
 * 命令名与参数形状的契约测试。
 *
 * `tests/lib/registeredCommands.test.ts` 只管"注册了的命令有没有人调"；这里管另一半：
 * **前端调的名字与参数形状对不对**。两边合起来才挡住"改了 Rust 参数名、TS 还在传旧的"
 * 这类静默失败——它不会让任何一边的类型检查报错，只会在运行时以 `invalid args` 出现。
 */
function lastCall(): [string, Record<string, unknown> | undefined] {
  const call = invokeMock.mock.calls.at(-1);
  if (!call) throw new Error("invoke 没被调用");
  return [call[0] as string, call[1] as Record<string, unknown> | undefined];
}

describe("poolApi 的命令契约", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("读命令一对一映射到 pool_*，参数用 camelCase", async () => {
    await poolApi.status();
    expect(lastCall()).toEqual(["pool_status", undefined]);

    await poolApi.listEntries();
    expect(lastCall()).toEqual(["pool_list_entries", undefined]);

    await poolApi.entryHolders("pool-demo");
    expect(lastCall()).toEqual(["pool_entry_holders", { poolId: "pool-demo" }]);

    await poolApi.providersForApp("claude");
    expect(lastCall()).toEqual([
      "pool_providers_for_app",
      { appType: "claude" },
    ]);

    await poolApi.decide("codex", "anthropic");
    expect(lastCall()).toEqual([
      "pool_decide",
      { appType: "codex", wire: "anthropic" },
    ]);
  });

  it("写命令把整个入参包在 input 里（Rust 侧收 PoolEntryInput）", async () => {
    const input: PoolEntryInput = {
      name: "Demo Vendor",
      baseUrl: "https://192.0.2.10",
      apiKey: "sk-****fake-not-a-real-key",
      wire: "anthropic",
    };

    await poolApi.createEntry(input);
    expect(lastCall()).toEqual(["pool_create_entry", { input }]);

    await poolApi.updateEntry({ ...input, id: "pool-demo" });
    const [name, args] = lastCall();
    expect(name).toBe("pool_update_entry");
    expect(args?.input).toMatchObject({ id: "pool-demo", wire: "anthropic" });
  });

  it("删除默认不连带收回，unassignAll 要显式给", async () => {
    await poolApi.deleteEntry("pool-demo");
    expect(lastCall()).toEqual([
      "pool_delete_entry",
      { poolId: "pool-demo", unassignAll: false },
    ]);

    await poolApi.deleteEntry("pool-demo", true);
    expect(lastCall()).toEqual([
      "pool_delete_entry",
      { poolId: "pool-demo", unassignAll: true },
    ]);
  });

  it("指派与收回都带 appType；开关带 enabled", async () => {
    await poolApi.assign("pool-demo", "claude");
    expect(lastCall()).toEqual([
      "pool_assign",
      { poolId: "pool-demo", appType: "claude" },
    ]);

    await poolApi.unassign("pool-demo", "claude");
    expect(lastCall()).toEqual([
      "pool_unassign",
      { poolId: "pool-demo", appType: "claude" },
    ]);

    await poolApi.setEnabled(true);
    expect(lastCall()).toEqual(["pool_set_enabled", { enabled: true }]);
  });
});

describe("删除被拒与扇出计数的纯函数", () => {
  it("按前缀解析仍持有该条目的 agent 名单，不自己数名字", () => {
    expect(stillAssignedTo("POOL_STILL_ASSIGNED: claude, codex")).toEqual([
      "claude",
      "codex",
    ]);
    expect(stillAssignedTo("POOL_STILL_ASSIGNED:")).toEqual([]);
    // 别的错误一律返回 null，让调用方原样显示服务端文本
    expect(stillAssignedTo("Provider Pool 未启用")).toBeNull();
  });

  it("六个状态都能数出来，且各段之和等于 outcomes 条数", () => {
    const states: ApplyState[] = [
      "appliedLive",
      "waitsUntilSwitch",
      "skippedDrift",
      "needsRouter",
      "blocked",
      "failed",
    ];
    const outcomes: ApplyOutcome[] = states.map((state, index) => ({
      appId: `agent-${index}`,
      state,
    }));
    const totals = summarizeOutcomes(outcomes);
    expect(totals).toEqual({
      appliedLive: 1,
      waitsUntilSwitch: 1,
      skippedDrift: 1,
      needsRouter: 1,
      blocked: 1,
      failed: 1,
    });
    expect(Object.values(totals).reduce((a, b) => a + b, 0)).toBe(
      outcomes.length,
    );
  });

  it("空报告数出六个 0，不是 undefined", () => {
    expect(summarizeOutcomes([]).needsRouter).toBe(0);
  });
});
