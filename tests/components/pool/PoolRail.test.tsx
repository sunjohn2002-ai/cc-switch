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
  inventory: vi.fn(),
  scanProviders: vi.fn(),
  adoptProviders: vi.fn(),
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

import { PoolAssignedView } from "@/components/pool/PoolAssignedView";
import { PoolRail } from "@/components/pool/PoolRail";
import { poolResources } from "@/i18n/pool";
// 池头那颗「添加供应商」用的是**上游**的文案键（不另造一句），所以测试得把上游那份
// 真的 en 读进来——断言里也因此写的是上游自己的字符串，上游改了测试跟着动。
import upstreamEn from "@/i18n/locales/en.json";
import type {
  ApplyOutcome,
  DecisionView,
  PoolAssignment,
  PoolEntry,
  PoolInventory,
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

const ADD_PROVIDER_LABEL = (
  upstreamEn.provider as unknown as Record<string, string>
).addProvider;

const i18n = createInstance();
beforeAll(async () => {
  await i18n.use(initReactI18next).init({
    lng: "en",
    resources: {
      en: {
        translation: { ...poolResources.en, provider: upstreamEn.provider },
      },
    },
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

const INVENTORY_NONE: PoolInventory = {
  onboardedAt: null,
  totalRows: 0,
  projectedRows: 0,
  officialRows: 0,
  readableRows: 0,
  unreadableRows: 0,
  sameAddressGroups: 0,
  perApp: [],
};

const INVENTORY_WITH_ROWS: PoolInventory = {
  ...INVENTORY_NONE,
  totalRows: 9,
  officialRows: 3,
  readableRows: 4,
  unreadableRows: 2,
  sameAddressGroups: 1,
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
  // 右栏现在也读一个上游键（`provider.addProvider`），所以两种前缀都得盯着
  const raw = [...container.querySelectorAll("*")].filter(
    (node) =>
      node.children.length === 0 &&
      /^(pool|provider)\.[a-zA-Z.]+$/.test(node.textContent ?? ""),
  );
  expect(raw.map((node) => node.textContent)).toEqual([]);
}

beforeEach(() => {
  vi.clearAllMocks();
  apiMocks.status.mockResolvedValue(STATUS_ON);
  apiMocks.decide.mockResolvedValue(DIRECT);
  apiMocks.assign.mockResolvedValue(outcome("waitsUntilSwitch"));
  apiMocks.unassign.mockResolvedValue(outcome("waitsUntilSwitch"));
  // 默认"这台机器没有存量可收拢"：首次运行那张卡因此不出现，五态的既有断言不受影响
  apiMocks.inventory.mockResolvedValue(INVENTORY_NONE);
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

  /**
   * 首次运行的那张卡（AC-18.1）。这块单独值得一条测试：它是**唯一一处**在池关闭时
   * 还要去读后端的地方，而且那次读不许写任何字节——所以它骑在一条不受开关挡的
   * 只读命令上。开关一按下去就该直接进预览，不该再让用户找第二下。
   */
  it("关闭态也能报出「检测到家数」，一键启用并进预览", async () => {
    apiMocks.status.mockResolvedValue(STATUS_OFF);
    apiMocks.inventory.mockResolvedValue(INVENTORY_WITH_ROWS);
    apiMocks.setEnabled.mockResolvedValue(STATUS_ON);
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.scanProviders.mockResolvedValue({ groups: [], skipped: [] });

    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      { wrapper: setup().wrapper },
    );

    expect(await screen.findByText(/Found 4 providers/)).toBeInTheDocument();
    expect(screen.getByText(/1 group shares an address/)).toBeInTheDocument();
    expect(screen.getByText(/3 official subscription cards excluded/)).toBeInTheDocument();
    expect(screen.getByText(/cannot read yet/)).toBeInTheDocument();
    // 计数这一次读不许惊动任何写侧或池内读路径
    expect(apiMocks.listEntries).not.toHaveBeenCalled();
    expect(apiMocks.scanProviders).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: /Enable and consolidate/ }));
    await waitFor(() => expect(apiMocks.setEnabled).toHaveBeenCalledWith(true));
    await waitFor(() => expect(apiMocks.scanProviders).toHaveBeenCalled());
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

/**
 * 「添加」只在池头（FR-7 / §4.6），而且**用的是上游那颗**。
 *
 * 这条存在理由是用户看着真窗口说的：右栏不该自造一颗"看起来像但功能小一号"的按钮。
 * 于是池头那颗与页头那颗是同一个 `variant="solid"`、同一个文案键
 * （`provider.addProvider`，上游的键，不另造一句）、点开同一个 `AddProviderDialog`；
 * 页头那颗在池开着时让位（`App.tsx`）。真正写 `pool_create_entry` 的那条降级成池头
 * 下面的一句次级链接——它必须留在界面上，上游守卫
 * `tests/lib/registeredCommands.test.ts` 把"注册了却没人调的命令"当缺陷（§5.4）。
 */
describe("「添加」只在池头", () => {
  const rail = (onAddProvider = vi.fn()) =>
    render(
      <PoolRail
        appType="claude"
        appName="Claude Code"
        onAddProvider={onAddProvider}
      />,
      { wrapper: setup().wrapper },
    );

  it("池头那颗读的是上游的文案键，点了把上游的对话框叫回来", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    const onAddProvider = vi.fn();
    const { container } = rail(onAddProvider);

    const buttons = await screen.findAllByRole("button", {
      name: ADD_PROVIDER_LABEL,
    });
    expect(buttons).toHaveLength(1);
    fireEvent.click(buttons[0]);
    expect(onAddProvider).toHaveBeenCalledTimes(1);
    expectNoRawKeys(container);
  });

  it("那颗排在条目行之前——池底不留第二颗", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    const { container } = rail();
    const firstRow = await waitFor(() => {
      const node = container.querySelector("[data-pool-entry-id]");
      if (!node) throw new Error("条目行没出来");
      return node;
    });

    const button = screen.getByRole("button", { name: ADD_PROVIDER_LABEL });
    // DOM 顺序就是视觉顺序：池头在上面，所以它必须排在第一条条目之前
    expect(
      button.compareDocumentPosition(firstRow) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("次级那条才写 pool_create_entry：点开才出表单，Key 是密码框", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([]);
    const { container } = rail();

    fireEvent.click(await screen.findByRole("button", { name: "Add to pool" }));
    expect(screen.getByLabelText("Base URL")).toBeInTheDocument();
    // Key 那一栏在真窗口里是看得见旁人肩膀的
    expect((screen.getByLabelText("API key") as HTMLInputElement).type).toBe(
      "password",
    );
    expectNoRawKeys(container);
  });

  it("没把上游那颗接过来时（右栏被单独挂载）不画一颗点了没反应的按钮", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([]);
    render(<PoolRail appType="claude" appName="Claude Code" />, {
      wrapper: setup().wrapper,
    });

    await screen.findByText("Relay");
    expect(
      screen.queryByRole("button", { name: ADD_PROVIDER_LABEL }),
    ).toBeNull();
  });
});
