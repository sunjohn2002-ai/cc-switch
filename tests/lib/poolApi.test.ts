import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import { poolApi } from "@/lib/api/pool";
import {
  selectedSourceKeys,
  stillAssignedTo,
  summarizeOutcomes,
  unresolvedConflicts,
  type ApplyOutcome,
  type ApplyState,
  type PoolCandidate,
  type PoolCandidateGroup,
  type PoolEntryInput,
  type PoolWire,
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

describe("存量收拢的命令契约（§4.11 / §4.13）", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it("三条新命令的名字与参数形状对得上 Rust 侧", async () => {
    await poolApi.inventory();
    expect(lastCall()).toEqual(["pool_inventory", undefined]);

    await poolApi.scanProviders();
    expect(lastCall()).toEqual(["pool_scan_providers", undefined]);

    await poolApi.adoptProviders(["claude:one", "codex:two"]);
    expect(lastCall()).toEqual([
      "pool_adopt_providers",
      { sourceKeys: ["claude:one", "codex:two"] },
    ]);
  });

  /**
   * A-5 的前端这一半：收拢**只回传来源键**。
   *
   * 候选清单里本来就没有明文凭据（`keyMask` / `keyHash` 而已），提交时也只带
   * `"{app}:{id}"`，凭据由后端回库里再读一次。这条测试钉的是"以后也别顺手把
   * 表单里的 Key 塞进这个调用"——那样做类型上完全合法，只有测试拦得住。
   */
  it("收拢请求里只有一个来源键数组，没有任何凭据形状的东西", async () => {
    await poolApi.adoptProviders(["claude:one"]);
    const [, args] = lastCall();
    expect(Object.keys(args ?? {})).toEqual(["sourceKeys"]);
    // 载荷里除了来源键不许出现任何凭据形状的字段（"sourceKeys" 这个名字本身不算）
    const payload = JSON.stringify(args ?? {});
    // 载荷里除了来源键不许出现任何凭据形状的字段（"sourceKeys" 这个名字本身不算）
    expect(payload.replace("sourceKeys", "")).not.toMatch(/token|sk-|apiKey|baseUrl/i);
    expect(Object.values(args ?? {})[0]).toEqual(["claude:one"]);
  });

  it("selectedSourceKeys 排序返回勾中的来源键，未勾的一条都不带", () => {
    const groups = [
      scanGroup("https://192.0.2.10/v1", "anthropic", [
        candidate("claude:a", "****1111"),
        candidate("codex:b", "****2222"),
      ]),
    ];
    expect(selectedSourceKeys(groups, new Set(["codex:b", "claude:a"]))).toEqual([
      "claude:a",
      "codex:b",
    ]);
    expect(selectedSourceKeys(groups, new Set())).toEqual([]);
  });

  /**
   * AC-18.2：同地址不同 Key 的组，没勾出**恰好一条**就是未决冲突。
   * 一条都没勾也算未决——"整组不勾"是一种选择，但"勾了两条"不是（那等于让我们挑）。
   */
  it("同地址不同 Key：零条或两条都算未决冲突，恰好一条才算解决", () => {
    const conflicting = scanGroup("https://192.0.2.10/v1", "anthropic", [
      candidate("claude:a", "****1111"),
      candidate("codex:b", "****2222"),
    ]);
    expect(unresolvedConflicts([conflicting], new Set())).toHaveLength(1);
    expect(
      unresolvedConflicts([conflicting], new Set(["claude:a", "codex:b"])),
    ).toHaveLength(1);
    expect(unresolvedConflicts([conflicting], new Set(["claude:a"]))).toHaveLength(0);
  });

  /// 同地址但 Key 一致（`keyHash` 相同）不构成冲突：那是同一家被填了两遍。
  it("Key 一致的重复行不算冲突", () => {
    const same = scanGroup("https://192.0.2.10/v1", "anthropic", [
      candidate("claude:a", "****1111"),
      candidate("codex:b", "****1111"),
    ]);
    expect(unresolvedConflicts([same], new Set())).toHaveLength(0);
  });
});

function candidate(sourceKey: string, keyHashTail: string): PoolCandidate {
  const [appId, sourceId] = sourceKey.split(":");
  return {
    appId,
    sourceId,
    sourceKey,
    name: `行 ${sourceId}`,
    baseUrl: "https://192.0.2.10/v1",
    wire: "anthropic",
    keyMask: keyHashTail,
    keyHash: keyHashTail.repeat(4),
    lost: [],
    alreadyAdopted: false,
  };
}

function scanGroup(
  address: string,
  wire: PoolWire,
  candidates: PoolCandidate[],
): PoolCandidateGroup {
  // keyConflict 由后端算（比较 keyHash），这里按同样的规矩算一遍，保持与线上一致
  const distinct = new Set(candidates.map((item) => item.keyHash));
  return { address, wire, candidates, keyConflict: distinct.size > 1 };
}
