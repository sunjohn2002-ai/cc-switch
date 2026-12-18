import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { I18nextProvider, initReactI18next } from "react-i18next";
import { createInstance } from "i18next";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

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
  translate: vi.fn(),
  allAssignments: vi.fn(),
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

/**
 * 上游那张表单在本文件里是一枚桩（跟上游自己的 `AddProviderDialog.test.tsx` 同一
 * 做法）：它有几千行、要读配置文件、要发十几条命令，把它整个拖进右栏的每条用例里
 * 只会让这堆测试变慢而不变更可信。**桩证明的是接线**——我们传给了它哪个 agent、
 * 回填了什么、有没有把 live 读取关掉；表单自己长什么样由上游的测试管。
 */
/**
 * 原版的添加页与编辑页在本文件里是两枚桩（D-15）：池用的是**原版整页**，只把提交换成
 * 我们的。桩证明的是接线——我们把哪门方言交给了它、提交之后写的是不是池、编辑时有没有
 * 把 live 读取关掉；页面自己长什么样由上游的测试管。
 */
vi.mock("@/components/providers/AddProviderDialog", () => ({
  AddProviderDialog: ({
    open,
    appId,
    onSubmit,
  }: {
    open: boolean;
    appId: string;
    onSubmit: (provider: Record<string, unknown>) => Promise<void> | void;
  }) =>
    open ? (
      <div data-testid="stub-add" data-app={appId}>
        <button
          type="button"
          onClick={() => {
            // 原版页面是"提交成功才关"，所以失败要抛；桩这里吞掉拒绝，免得测试里出现
            // unhandled rejection（真实页面里那声抛出会让门留在原地）。
            void Promise.resolve(
              onSubmit({
                name: "Picked Vendor",
                settingsConfig: {
                  env: { ANTHROPIC_BASE_URL: "https://192.0.2.99" },
                },
                icon: "deepseek",
                iconColor: "#4d6bfe",
                category: "third_party",
                websiteUrl: "https://192.0.2.99",
              }),
            ).catch(() => {});
          }}
        >
          stub add submit
        </button>
      </div>
    ) : null,
}));

vi.mock("@/components/providers/EditProviderDialog", () => ({
  EditProviderDialog: ({
    open,
    appId,
    provider,
    isProxyTakeover,
    onSubmit,
  }: {
    open: boolean;
    appId: string;
    provider: { name?: string; settingsConfig?: Record<string, unknown> };
    isProxyTakeover?: boolean;
    onSubmit: (payload: {
      provider: Record<string, unknown>;
    }) => Promise<void> | void;
  }) =>
    open ? (
      <div
        data-testid="stub-edit"
        data-app={appId}
        data-proxy={String(isProxyTakeover)}
        data-name={provider?.name ?? ""}
        data-has-config={provider?.settingsConfig ? "yes" : "no"}
      >
        <button
          type="button"
          onClick={() => {
            void Promise.resolve(
              onSubmit({ provider: { ...provider, name: "Renamed Relay" } }),
            ).catch(() => {});
          }}
        >
          stub edit submit
        </button>
      </div>
    ) : null,
}));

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
} from "@/types/pool";

/**
 * 右栏组件与中栏包层的可见那一半。
 *
 * 三件事是这些测试的存在理由：
 *
 * 1. **右栏是池自己的视图**（D-14）：它不收 `appType`、不读 `pool_providers_for_app`，
 *    读的是**全部**接线——切 agent 时一个字节都不变。动作（指派与收回）的对象是左栏
 *    当前 agent（D-16 / D-17），一键，不弹列表。
 * 2. **四态各画各的**。状态算错最直接的症状是把"还没读出来"画成"池是空的"——
 *    用户会以为自己删了东西。中栏那条计数条仍是 per-agent 的（`PoolAssignedView` 那组）。
 * 3. **界面问的每个文案键都必须在我们自己的 bundle 里**（I-5：上游八份 locale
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
  apiMocks.decide.mockResolvedValue(DIRECT);
  // 右栏读的是**全部**接线（D-14），默认"一条接线都没有"
  apiMocks.allAssignments.mockResolvedValue([]);
  apiMocks.assign.mockResolvedValue(outcome("waitsUntilSwitch"));
  apiMocks.unassign.mockResolvedValue(outcome("waitsUntilSwitch"));
  // 默认"这台机器没有存量可收拢"：空态卡片里那段"检测到 N 家"因此不出现，
  // 四态的既有断言不受它干扰
  apiMocks.inventory.mockResolvedValue(INVENTORY_NONE);
  // D-23：默认"这次运行没有新 provider 要补进池"（右栏挂载时会问一次）
  apiMocks.autoCollect.mockResolvedValue({
    created: [],
    merged: [],
    already: [],
    failed: [],
  });
});

const rail = () =>
  render(<PoolRail currentApp="claude" />, { wrapper: setup().wrapper });

describe("PoolRail：池自己的视图（D-14）", () => {
  /**
   * 第一次打开就说得出口的一句人话（AC-18.1）：池里还空着，但原版那边已经填过 N 家。
   * 那次读**一个字节都不写**，所以我们自己的表还没立起来时它也已经能说话。
   */
  it("空池也报得出「检测到家数」，点一下直接进预览", async () => {
    apiMocks.inventory.mockResolvedValue(INVENTORY_WITH_ROWS);
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.scanProviders.mockResolvedValue({ groups: [], skipped: [] });

    const { container } = rail();

    expect(await screen.findByText(/Found 4 providers/)).toBeInTheDocument();
    expect(screen.getByText(/1 group shares an address/)).toBeInTheDocument();
    expect(
      screen.getByText(/3 official subscription cards excluded/),
    ).toBeInTheDocument();
    expect(screen.getByText(/cannot read yet/)).toBeInTheDocument();
    // 界面上没有第二颗入口按钮：预览的候选清单要点一下才发
    expect(apiMocks.scanProviders).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Import…" }));
    await waitFor(() => expect(apiMocks.scanProviders).toHaveBeenCalled());
    expectNoRawKeys(container);
  });

  it("一挂载就自动收拢一次：别的 agent 已有的 provider 补进池（D-23）", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    rail();
    await waitFor(() => expect(apiMocks.autoCollect).toHaveBeenCalledTimes(1));
  });

  it("空态说清还没有条目，并且不假装归并已经可用", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    const { container } = rail();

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

  it("右栏不读「当前 agent 那一份」：它只问全部接线（D-14 的地基）", async () => {
    // 这条是"切 agent 时右栏一个字节都不变"的地基：它连 `pool_providers_for_app`
    // 都不发，所以它没有"当前 agent"这个输入。
    apiMocks.listEntries.mockResolvedValue([relay]);
    rail();

    await screen.findByText("Relay");
    expect(apiMocks.allAssignments).toHaveBeenCalled();
    expect(apiMocks.providersForApp).not.toHaveBeenCalled();
  });

  it("行上不列持有者；计数仍出自同一份接线（D-21）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay, corner]);
    apiMocks.allAssignments.mockResolvedValue([
      assignment(relay.id, "claude"),
      assignment(relay.id, "codex"),
    ]);
    const { container } = rail();

    expect(
      await screen.findByText(
        "1 of 2 pooled entries are held by at least one agent.",
      ),
    ).toBeInTheDocument();
    const rows = container.querySelectorAll("[data-pool-entry-id]");
    expect(rows).toHaveLength(2);
    expect(container.querySelectorAll("[data-holder]")).toHaveLength(0);
    expect(rows[0].getAttribute("data-holders")).toBe("2");
    expect(rows[1].getAttribute("data-holders")).toBe("0");
    expectNoRawKeys(container);
  });

  it("当前 agent 的指派状态用颜色标出：切换 agent 时它跟着变（D-21）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id, "claude")]);

    const first = rail();
    await screen.findByText("Relay");
    const assignedRow = first.container.querySelector(
      `[data-pool-entry-id="${relay.id}"]`,
    );
    expect(assignedRow?.getAttribute("data-assigned-to-current")).toBe("true");
    expect(
      assignedRow?.querySelector("[data-assigned-dot]")?.className,
    ).toMatch(/bg-success/);
    expect(
      assignedRow?.querySelector("[data-assigned-status]")?.textContent,
    ).toBe("Assigned to Claude Code");
    first.unmount();

    const second = render(<PoolRail currentApp="codex" />, {
      wrapper: setup().wrapper,
    });
    await screen.findByText("Relay");
    const unassignedRow = second.container.querySelector(
      `[data-pool-entry-id="${relay.id}"]`,
    );
    expect(unassignedRow?.getAttribute("data-assigned-to-current")).toBe(
      "false",
    );
    expect(
      unassignedRow?.querySelector("[data-assigned-dot]")?.className,
    ).not.toMatch(/bg-success/);
    expect(
      unassignedRow?.querySelector("[data-assigned-status]")?.textContent,
    ).toBe("Not assigned to Codex");
  });

  it("指派一键给左栏当前选中的 agent，不弹选择列表（D-16）", async () => {
    apiMocks.listEntries.mockResolvedValue([corner]);
    rail();

    await screen.findByText("Corner");
    // 判定回来之前不许点（不做"多半能用"的假设）
    const button = screen.getByRole("button", {
      name: "Assign to Claude Code",
    });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    await waitFor(() =>
      expect(apiMocks.assign).toHaveBeenCalledWith(corner.id, "claude"),
    );
    // 没有"指派给…"那种列表：对象就是左栏那一家
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("当前 agent 接不了这条时，按钮点不动并把理由说出来", async () => {
    apiMocks.listEntries.mockResolvedValue([corner]);
    apiMocks.decide.mockResolvedValue(NO_CONVERT);
    rail();

    await screen.findByText("Corner");
    const button = await screen.findByRole("button", {
      name: /Assign to Claude Code/,
    });
    await waitFor(() => expect(button).toBeDisabled());
    expect(button.getAttribute("aria-label")).toMatch(
      /local router cannot convert/i,
    );
  });

  it("当前 agent 已经持有时，指派按钮是禁用的并说明", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id, "claude")]);
    rail();

    await screen.findByText("Relay");
    const button = screen.getByRole("button", {
      name: /Assign to Claude Code/,
    });
    expect(button).toBeDisabled();
    expect(button.getAttribute("aria-label")).toMatch(
      /already holds this entry/i,
    );
  });

  it("收回一键对左栏当前选中的 agent，不弹选择列表（D-17）", async () => {
    const user = userEvent.setup();
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      assignment(relay.id, "claude"),
      assignment(relay.id, "codex"),
    ]);
    rail();

    await screen.findByText("Relay");
    // claude 与 codex 都持有，但「收回」的对象就是左栏那一家
    await user.click(
      screen.getByRole("button", { name: "Unassign from Claude Code" }),
    );
    await waitFor(() =>
      expect(apiMocks.unassign).toHaveBeenCalledWith(relay.id, "claude"),
    );
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("收回失败时把理由放进弹窗，不再画在 provider 行下面（D-24）", async () => {
    const user = userEvent.setup();
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id, "claude")]);
    apiMocks.unassign.mockResolvedValue({
      appId: "claude",
      state: "failed",
      reason: "KIMI_DEFAULT_IN_USE",
      detail: "Kimi Code is using this entry's model",
    });
    const { container } = rail();

    await screen.findByText("Relay");
    await user.click(
      screen.getByRole("button", { name: "Unassign from Claude Code" }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toMatch(/Kimi Code is using this entry's model/);
    // 旧实现在行里画一个 `[data-outcome]` 的红色 <p>：现在行里一个字节都没有
    expect(container.querySelector("[data-outcome]")).toBeNull();
    expect(
      container.querySelector(`[data-pool-entry-id="${relay.id}"]`)?.textContent,
    ).not.toMatch(/Kimi Code is using/);
  });

  it("当前 agent 没有持有时，收回按钮禁用并说明（别的 agent 拿着也一样）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id, "codex")]);
    rail();

    await screen.findByText("Relay");
    const button = screen.getByRole("button", {
      name: /Unassign from Claude Code/,
    });
    expect(button).toBeDisabled();
    expect(button.getAttribute("aria-label")).toMatch(
      /Claude Code does not hold this entry/i,
    );
  });

  it("停用的接线不算持有：行色是未指派，收回也禁用", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      { ...assignment(relay.id, "claude"), enabled: false },
    ]);
    const { container } = rail();

    await screen.findByText("Relay");
    const row = container.querySelector(
      `[data-pool-entry-id="${relay.id}"]`,
    );
    expect(row?.getAttribute("data-assigned-to-current")).toBe("false");
    expect(
      row?.querySelector("[data-assigned-dot]")?.className,
    ).not.toMatch(/bg-success/);
    const button = screen.getByRole("button", {
      name: /Unassign from Claude Code/,
    });
    expect(button).toBeDisabled();
    expect(button.getAttribute("aria-label")).toMatch(
      /Claude Code does not hold this entry/i,
    );
  });

  it("某家的副本被上游删掉了：那一行说出口，重新投影走的是对那一家的一次 assign（T-70）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      { ...assignment(relay.id, "claude"), projected: false },
    ]);
    rail();

    expect(
      await screen.findByText("Claude Code's copy was deleted"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Re-project" }));
    await waitFor(() =>
      expect(apiMocks.assign).toHaveBeenCalledWith(relay.id, "claude"),
    );
  });

  it("从来没投影过的那一份不说「被删掉了」——那是在撒谎（T-70 的另一半）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      {
        ...assignment(relay.id, "claude"),
        projected: false,
        everProjected: false,
      },
    ]);
    rail();

    expect(
      await screen.findByText("Claude Code's copy was never projected"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("Claude Code's copy was deleted"),
    ).not.toBeInTheDocument();
  });

  it("「没投影出来过」也数进「需要看一眼」——否则会出现「有 0 条需要看一眼」", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      {
        ...assignment(relay.id, "claude"),
        projected: false,
        everProjected: false,
      },
    ]);
    rail();

    expect(
      await screen.findByText("1 entries need a look."),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("0 entries need a look."),
    ).not.toBeInTheDocument();
  });

  it("行下不再画文字提示：持有者和经本地路由都只留状态色/提示（D-19 / D-21）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([
      { ...assignment(relay.id, "codex"), routed: true },
    ]);
    const { container } = rail();

    await screen.findByText("Relay");
    expect(container.querySelectorAll("[data-holder]")).toHaveLength(0);
    expect(
      screen.queryByText("Codex's copy is served through the local router"),
    ).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Attach to the local router" }),
    ).toBeNull();
    expect(screen.queryByText("no agent holds this yet")).toBeNull();
    expect(
      screen.queryByText(/Neither exit is offered yet/),
    ).toBeNull();
  });

  it("读失败时给一句人话和一次重试", async () => {
    apiMocks.listEntries.mockRejectedValue(new Error("boom"));
    const { container } = rail();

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

describe("「添加」开的是原版整页（D-15）", () => {
  it("池头那颗读的是上游的文案键，点开的是原版添加页，方言是我们选的那门", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    const { container } = rail();

    const buttons = await screen.findAllByRole("button", {
      name: ADD_PROVIDER_LABEL,
    });
    expect(buttons).toHaveLength(1);
    fireEvent.click(buttons[0]);
    // 开的**不是**我们自造的弹窗（它已经删了），也不是"写当前 agent 私有行"的那条路：
    // 是原版整页，提交换成我们的
    expect(await screen.findByTestId("stub-add")).toHaveAttribute(
      "data-app",
      "claude",
    );
    // 池头先把话说清楚：这一页填完落池、不落 agent
    expect(screen.getByText(/lands in the pool/i)).toBeInTheDocument();
    expectNoRawKeys(container);
  });

  it("换一门方言，页面跟着换（池与 agent 无关，所以这是池自己的选择）", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    rail();

    fireEvent.change(screen.getByLabelText("Add with"), {
      target: { value: "codex" },
    });
    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    expect(await screen.findByTestId("stub-add")).toHaveAttribute(
      "data-app",
      "codex",
    );
  });

  it("提交走的是池：先解成统一语言，再 pool_create_entry", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.createEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    apiMocks.translate.mockResolvedValue({
      baseUrl: "https://192.0.2.99",
      apiKey: "sk-****decoded-fake",
      wire: "anthropic",
      readVia: "template",
      lost: [],
    });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "stub add submit" }),
    );

    await waitFor(() => expect(apiMocks.createEntry).toHaveBeenCalled());
    expect(apiMocks.translate).toHaveBeenCalledWith("claude", null, {
      env: { ANTHROPIC_BASE_URL: "https://192.0.2.99" },
    });
    expect(apiMocks.createEntry.mock.calls[0][0]).toMatchObject({
      name: "Picked Vendor",
      baseUrl: "https://192.0.2.99",
      apiKey: "sk-****decoded-fake",
      wire: "anthropic",
      icon: "deepseek",
      category: "third_party",
    });
  });

  it("A 版的洞 #2 钉在用例里：原版页面交出来的提交里没有 presetId，模板身份记不下", async () => {
    // 这不是"忘了传"，是上游那个 `onSubmit` 的 payload 里压根没有这一格（它只把
    // `presetCategory` 变成 `category`）。要记下模板身份得给 `AddProviderDialog` 加一个
    // 默认关闭的 prop——那是 B 版（+1 格）的事，见 DEV-PLAN §11 D-15。
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.createEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    apiMocks.translate.mockResolvedValue({
      baseUrl: "https://192.0.2.99",
      apiKey: "sk-****decoded-fake",
      wire: "anthropic",
      readVia: "template",
      lost: [],
    });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "stub add submit" }),
    );

    await waitFor(() => expect(apiMocks.createEntry).toHaveBeenCalled());
    expect(apiMocks.createEntry.mock.calls[0][0].presetId).toBeUndefined();
  });

  it("解码被拒就不写池（页面留在原地由原版自己负责）", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.translate.mockRejectedValue(
      new Error("NO_STATIC_KEY: this credential is an OAuth login"),
    );
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "stub add submit" }),
    );

    await waitFor(() => expect(apiMocks.translate).toHaveBeenCalled());
    expect(apiMocks.createEntry).not.toHaveBeenCalled();
  });

  it("这颗按钮每一段都在：池的入口与当前看哪一段、与选中哪个 agent 都无关（D-14）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    rail();

    await screen.findByText("Relay");
    expect(
      screen.getByRole("button", { name: ADD_PROVIDER_LABEL }),
    ).toBeInTheDocument();
  });
});

describe("「编辑」开的也是原版整页（D-15）", () => {
  const draftOf = (poolId: string | null | undefined) =>
    poolId
      ? {
          settingsConfig: { env: { ANTHROPIC_BASE_URL: relay.baseUrl } },
          name: "Relay",
          wire: "anthropic",
        }
      : {
          baseUrl: "https://192.0.2.99",
          apiKey: "sk-****decoded-fake",
          wire: "anthropic",
          readVia: "template",
          lost: [],
        };

  it("行上的笔打开原版编辑页：预填是后端那次翻译，live 读取关掉", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id)]);
    apiMocks.translate.mockImplementation(
      (_appType: string, poolId: string | null | undefined) =>
        Promise.resolve(draftOf(poolId)),
    );
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    const form = await screen.findByTestId("stub-edit");
    expect(form).toHaveAttribute("data-app", "claude");
    expect(form).toHaveAttribute("data-name", "Relay");
    expect(form).toHaveAttribute("data-has-config", "yes");
    // 池条目不直接写生效文件（I-3）→ 关掉上游那套"改动会写进配置文件"的 live 读取
    expect(form).toHaveAttribute("data-proxy", "true");
    // 回填走的是后端那次翻译，不是我们自己拼 settingsConfig（I-8：方言知识只有一份）
    expect(apiMocks.translate).toHaveBeenCalledWith("claude", "pool-relay");
  });

  it("方言由这条的协议决定，不由选中哪个 agent 决定（D-14）", async () => {
    apiMocks.listEntries.mockResolvedValue([corner]);
    apiMocks.allAssignments.mockResolvedValue([]);
    apiMocks.translate.mockResolvedValue({
      settingsConfig: { auth: { OPENAI_API_KEY: corner.apiKey } },
      name: "Corner",
      wire: "openai_chat",
    });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    expect(await screen.findByTestId("stub-edit")).toHaveAttribute(
      "data-app",
      "codex",
    );
  });

  it("保存走的是池：解码后 pool_update_entry，且不传模板身份", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id)]);
    apiMocks.translate.mockImplementation(
      (_appType: string, poolId: string | null | undefined) =>
        Promise.resolve(draftOf(poolId)),
    );
    apiMocks.updateEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "stub edit submit" }),
    );

    await waitFor(() => expect(apiMocks.updateEntry).toHaveBeenCalled());
    // 交回去的是**预填的那份**配置（地址是条目自己的），不是别的什么
    expect(apiMocks.translate).toHaveBeenCalledWith("claude", null, {
      env: { ANTHROPIC_BASE_URL: relay.baseUrl },
    });
    const input = apiMocks.updateEntry.mock.calls[0][0];
    expect(input).toMatchObject({
      id: "pool-relay",
      name: "Renamed Relay",
      baseUrl: "https://192.0.2.99",
      apiKey: "sk-****decoded-fake",
    });
    expect(
      input.presetId,
      "编辑不许传模板身份：写了就是给换模板留了后门",
    ).toBeUndefined();
  });

  it("回填失败时说实话，不开一扇空的门", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.allAssignments.mockResolvedValue([assignment(relay.id)]);
    apiMocks.translate.mockRejectedValue(
      new Error("CAPABILITY_UNKNOWN: this agent has no dialect registered"),
    );
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    expect(await screen.findByTestId("pool-draft-failed")).toBeInTheDocument();
    expect(screen.queryByTestId("stub-edit")).toBeNull();
  });
});
describe("PoolAssignedView 的中栏包层", () => {
  it("总是包这一层：计数条在那里，上游那列原样在里面", async () => {
    // 以前这条断言的反面（池关着时零插入 DOM，一个元素都不许多）。那一态没了以后，
    // 值得钉住的是另一半：包层不许把上游那列包住、替换掉或改成只读。
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    const { container } = render(
      <PoolAssignedView appType="claude" appName="Claude Code">
        <div data-testid="upstream-list">cards</div>
      </PoolAssignedView>,
      { wrapper: setup().wrapper },
    );

    expect(await screen.findByTestId("upstream-list")).toBeInTheDocument();
    expect(container.querySelector("[data-pool-count-strip]")).not.toBeNull();
  });

  it("累加式应用的分组标题被藏掉（已添加 / 可添加），切换式应用不动（D-25）", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    const additive = render(
      <PoolAssignedView appType="mcode" appName="MiniMax Code">
        <section>
          <div className="flex items-center gap-1 text-caption font-semibold text-fg-2">
            <h2>Added · 1</h2>
          </div>
        </section>
      </PoolAssignedView>,
      { wrapper: setup().wrapper },
    );
    const additiveShell = additive.container.querySelector(
      '[data-pool-assigned-view="mcode"]',
    );
    expect(additiveShell?.getAttribute("data-hide-additive-headings")).toBe(
      "true",
    );
    expect(additiveShell?.className).toMatch(/:has\(>h2\)/);
    additive.unmount();

    const switching = render(
      <PoolAssignedView appType="claude" appName="Claude Code">
        <div data-testid="upstream-list">cards</div>
      </PoolAssignedView>,
      { wrapper: setup().wrapper },
    );
    const switchingShell = switching.container.querySelector(
      '[data-pool-assigned-view="claude"]',
    );
    expect(switchingShell?.getAttribute("data-hide-additive-headings")).toBe(
      "false",
    );
    expect(switchingShell?.className).not.toMatch(/:has\(>h2\)/);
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
