import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { I18nextProvider, initReactI18next } from "react-i18next";
import { createInstance } from "i18next";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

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
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

import { PoolAssignedView } from "@/components/pool/PoolAssignedView";
import { PoolRail } from "@/components/pool/PoolRail";
import { poolResources } from "@/i18n/pool";
import type {
  ApplyOutcome,
  DecisionView,
  PoolAssignment,
  PoolEntry,
  PoolStatus,
} from "@/types/pool";

/**
 * 右栏组件（T-30..T-35 的可见那一半）。
 *
 * 两件事是这些测试的存在理由：
 *
 * 1. **五态各画各的**（DEV-PLAN §4.6）。状态算错最直接的症状是把"池关闭"画成
 *    "池是空的"——用户会以为自己删了东西。
 * 2. **界面问的每个文案键都必须在我们自己的 bundle 里**（I-5：上游八份 locale
 *    零 diff）。i18next 找不到键时把键本身画出来，所以每条断言都顺手检查
 *    "画面上没有 `pool.` 开头的裸键"——这一条比断言具体句子更耐改文案。
 *
 * 用的是**我们自己的 bundle**（`poolResources.en`），不是上游那份：真挂载路径是
 * `registerPoolBundle()` 把它 `addResourceBundle` 进全局实例，那条在
 * `poolBundle.test.ts` 里单独证。
 */

const i18n = createInstance();
beforeAll(async () => {
  await i18n.use(initReactI18next).init({
    lng: "en",
    resources: { en: { translation: poolResources.en } },
    interpolation: { escapeValue: false },
  });
});

const STATUS_ON: PoolStatus = {
  enabled: true,
  schemaInstalled: 1,
  upstreamSchemaVersion: 31,
};
const STATUS_OFF: PoolStatus = {
  enabled: false,
  schemaInstalled: null,
  upstreamSchemaVersion: 31,
};

const relay: PoolEntry = {
  id: "pool-relay",
  name: "Relay",
  baseUrl: "https://192.0.2.10",
  apiKey: "sk-****fake-not-a-real-key",
  wire: "anthropic",
};
const corner: PoolEntry = {
  id: "pool-corner",
  name: "Corner",
  baseUrl: "https://198.51.100.7",
  apiKey: "sk-****another-fake",
  wire: "openai_chat",
};

const assignment = (poolId: string, appId = "claude"): PoolAssignment => ({
  poolId,
  appId,
  enabled: true,
  isCurrent: false,
  inFailoverQueue: false,
  projectedHash: null,
});

const DIRECT: DecisionView = { outcome: "direct", canAssign: true };
const NO_CONVERT: DecisionView = {
  outcome: "blocked",
  canAssign: false,
  reasonCode: "ROUTER_CANNOT_CONVERT",
};

const outcome = (state: ApplyOutcome["state"]): ApplyOutcome => ({
  appId: "claude",
  state,
});

function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <I18nextProvider i18n={i18n}>{children}</I18nextProvider>
    </QueryClientProvider>
  );
  return { wrapper };
}

/** 界面不许把裸文案键画在屏幕上（i18next 找不到键时的默认行为）。 */
function expectNoRawKeys(container: HTMLElement) {
  const raw = [...container.querySelectorAll("*")].filter(
    (node) =>
      node.children.length === 0 &&
      /^pool\.[a-zA-Z.]+$/.test(node.textContent ?? ""),
  );
  expect(raw.map((node) => node.textContent)).toEqual([]);
}

beforeEach(() => {
  vi.clearAllMocks();
  apiMocks.status.mockResolvedValue(STATUS_ON);
  apiMocks.decide.mockResolvedValue(DIRECT);
  apiMocks.assign.mockResolvedValue(outcome("waitsUntilSwitch"));
  apiMocks.unassign.mockResolvedValue(outcome("waitsUntilSwitch"));
});

describe("PoolRail 的五态", () => {
  it("关闭时只画一块说明板，并且把开启的开关交出去", async () => {
    apiMocks.status.mockResolvedValue(STATUS_OFF);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(await screen.findByText("Provider Pool is off")).toBeInTheDocument();
    // 关闭时读路径不该被查询（后端也会挡，但别去问）
    expect(apiMocks.listEntries).not.toHaveBeenCalled();
    // 开关本身必须够得着——这是唯一的启用入口
    fireEvent.click(screen.getByRole("switch"));
    await waitFor(() => expect(apiMocks.setEnabled).toHaveBeenCalledWith(true));
    expectNoRawKeys(container);
  });

  it("空态说清还没有条目，并且不假装归并已经可用", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(
      await screen.findByText("No pooled entries yet"),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Duplicate detection and the consolidation wizard/),
    ).toBeInTheDocument();
    // 归并向导是 M4：不给一个点了没反应的按钮
    expect(screen.queryByRole("button", { name: /Consolidate/ })).toBeNull();
    expectNoRawKeys(container);
  });

  it("部分分派：计数条说的是同一份数据，行上的 ⊖/⊕ 各就各位", async () => {
    apiMocks.listEntries.mockResolvedValue([relay, corner]);
    apiMocks.providersForApp.mockResolvedValue([assignment(relay.id)]);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(
      await screen.findByText(
        "1 of 2 pooled entries are assigned to Claude Code.",
      ),
    ).toBeInTheDocument();
    const rows = container.querySelectorAll("[data-pool-entry-id]");
    expect(rows).toHaveLength(2);
    expect(rows[0].getAttribute("data-assigned")).toBe("true");
    expect(rows[1].getAttribute("data-assigned")).toBe("false");
    expectNoRawKeys(container);
  });

  it("全部已分派时换成另一句话，而不是继续显示 N of M", async () => {
    apiMocks.listEntries.mockResolvedValue([relay, corner]);
    apiMocks.providersForApp.mockResolvedValue([
      assignment(relay.id),
      assignment(corner.id),
    ]);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(
      await screen.findByText(
        "All 2 pooled entries are assigned to Claude Code.",
      ),
    ).toBeInTheDocument();
    expectNoRawKeys(container);
  });

  it("点动作槽就是指派 / 收回，用的就是当前 agent", async () => {
    apiMocks.listEntries.mockResolvedValue([relay, corner]);
    apiMocks.providersForApp.mockResolvedValue([assignment(relay.id)]);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    await screen.findByText("Relay");
    // 动作槽在判定回来之前是禁用的：不许"多半能用，先点了再说"。
    // 断言打在 `poolApi` 的**位置参数**上：数据层是 `poolApi.assign(poolId, appType)。
    const assignSlot = screen.getByRole("button", {
      name: "Assign to Claude Code",
    });
    await waitFor(() => expect(assignSlot).toBeEnabled());
    fireEvent.click(assignSlot);
    await waitFor(() =>
      expect(apiMocks.assign).toHaveBeenCalledWith(corner.id, "claude"),
    );

    const unassignSlot = screen.getByRole("button", {
      name: "Unassign from Claude Code — credential kept in pool",
    });
    await waitFor(() => expect(unassignSlot).toBeEnabled());
    fireEvent.click(unassignSlot);
    await waitFor(() =>
      expect(apiMocks.unassign).toHaveBeenCalledWith(relay.id, "claude"),
    );
    expectNoRawKeys(container);
  });

  it("不可指派的那一对把理由说出来，而不是把按钮藏掉", async () => {
    apiMocks.listEntries.mockResolvedValue([corner]);
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.decide.mockResolvedValue(NO_CONVERT);
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(
      await screen.findByText(
        "The local router cannot convert this protocol pair — turning routing on will not help.",
      ),
    ).toBeInTheDocument();
    const slot = screen.getByRole("button", { name: "Assign to Claude Code" });
    expect(slot).toBeDisabled();
    expectNoRawKeys(container);
  });

  it("读失败时给一句人话和一次重试", async () => {
    apiMocks.listEntries.mockRejectedValue(new Error("boom"));
    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      {
        wrapper: setup().wrapper,
      },
    );

    expect(
      await screen.findByText("Provider Pool could not be read."),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() =>
      expect(apiMocks.listEntries.mock.calls.length).toBeGreaterThan(1),
    );
    expectNoRawKeys(container);
  });
});

describe("PoolAssignedView 的中栏包层", () => {
  it("池关闭时不插入任何 DOM，一个子节点都不包", async () => {
    apiMocks.status.mockResolvedValue(STATUS_OFF);
    const { container } = render(
      <PoolAssignedView appType="claude" appName="Claude Code">
        <div data-testid="upstream-list">cards</div>
      </PoolAssignedView>,
      { wrapper: setup().wrapper },
    );

    expect(await screen.findByTestId("upstream-list")).toBeInTheDocument();
    // 包层若插了 div，容器里就会多一个元素
    expect(container.children).toHaveLength(1);
    expect(container.querySelector("[data-pool-count-strip]")).toBeNull();
  });

  it("计数条给分子与分母，补集默认不画，展开后只承载「指派」这一个动作", async () => {
    apiMocks.listEntries.mockResolvedValue([relay, corner]);
    apiMocks.providersForApp.mockResolvedValue([assignment(relay.id)]);
    const { container } = render(
      <PoolAssignedView appType="claude" appName="Claude Code">
        <div data-testid="upstream-list">cards</div>
      </PoolAssignedView>,
      { wrapper: setup().wrapper },
    );

    expect(
      await screen.findByText(
        "Assigned to Claude Code — 1 of 2 pooled entries",
      ),
    ).toBeInTheDocument();
    expect(container.querySelector("[data-pool-complement]")).toBeNull();

    fireEvent.click(
      screen.getByRole("button", { name: "Show not assigned (1)" }),
    );
    const list = await waitFor(() => {
      const node = container.querySelector("[data-pool-complement]");
      if (!node) throw new Error("补集没出来");
      return node;
    });
    expect(list.querySelectorAll("[data-pool-entry-id]")).toHaveLength(1);
    // 补集行只有"指派给这个 agent"这一个动作，没有收回、没有删除
    expect(
      screen.getByRole("button", { name: "Assign to Claude Code" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /delete/i })).toBeNull();
    expectNoRawKeys(container);
  });
});
