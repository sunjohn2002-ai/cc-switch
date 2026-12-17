import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
  translate: vi.fn(),
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

/**
 * 上游那张表单在本文件里是一枚桩（跟上游自己的 `AddProviderDialog.test.tsx` 同一
 * 做法）：它有几千行、要读配置文件、要发十几条命令，把它整个拖进右栏的每条用例里
 * 只会让这堆测试变慢而不变更可信。**桩证明的是接线**——我们传给了它哪个 agent、
 * 回填了什么、有没有把 live 读取关掉；表单自己长什么样由上游的测试管。
 */
vi.mock("@/components/providers/forms/ProviderForm", async () => {
  const { usePresetStep } = await import(
    "@/components/providers/forms/presetStep"
  );
  const { useEffect } = await import("react");
  return {
    ProviderForm: ({
      appId,
      initialData,
      submitLabel,
      onSubmit,
      isProxyTakeover,
    }: {
      appId: string;
      initialData?: { name?: string };
      submitLabel?: string;
      onSubmit: (values: Record<string, unknown>) => void;
      isProxyTakeover?: boolean;
    }) => {
      // 真实那台厂商模板选择器挂上时会登记（`ProviderPresetSelector.tsx` 的
      // `useEffect(() => registerSelector?.(), …)`），选中时再把步骤推到 "form"。
      // 桩不登记的话，我们外壳里"表单里没有选择器就直接进第 2 步"那条退路会立刻生效，
      // "新建是两步"那条用例就什么也没证。
      const step = usePresetStep();
      useEffect(() => step?.registerSelector?.(), [step]);
      return (
        <div
          data-testid="stub-form"
          data-app={appId}
          data-proxy={String(isProxyTakeover)}
          // 上游那张表单里"厂商模板选择器"的开关就是它（`ProviderForm.tsx` 的
          // `presetSelector = !initialData && …`）——把 initialData 传没传暴露出来，
          // 上面那两条用例才钉得住 D-12 那个决定（见"新建那一条"里的注释）。
          data-initial={initialData ? "yes" : "none"}
        >
          <input
            data-testid="stub-name"
            readOnly
            value={initialData?.name ?? ""}
          />
          <button
            type="button"
            data-testid="stub-pick"
            onClick={() => step?.setStep("form")}
          >
            stub pick a template
          </button>
          <button
            type="button"
            onClick={() =>
              onSubmit({
                name: "Renamed Relay",
                // 上游表单把配置当一段 JSON **文本**交出来（schemas/provider.ts）
                settingsConfig: JSON.stringify({
                  env: { ANTHROPIC_BASE_URL: "https://192.0.2.99" },
                }),
                // 上游 `ProviderFormValues` 本来就带模板身份与图标（D-13）。分类那格叫
                // `presetCategory`（`ProviderFormData` 上并没有 `category` 字段）。
                presetId: "claude-7",
                presetCategory: "third_party",
                icon: "deepseek",
                iconColor: "#4d6bfe",
              })
            }
          >
            {submitLabel}
          </button>
        </div>
      );
    },
  };
});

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
 * 右栏组件（T-30..T-35 的可见那一半）。
 *
 * 两件事是这些测试的存在理由：
 *
 * 1. **四态各画各的**（DEV-PLAN §4.6）。状态算错最直接的症状是把"还没读出来"画成
 *    "池是空的"——用户会以为自己删了东西。以前这里还有第五态 `off`，它连着顶上那颗
 *    "禁用 provider 池"的开关一起被划掉了（DEV-PLAN §11 D-9），所以"关闭"这一态与
 *    "关闭时不许查询"那两条用例一起没了对象。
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
  apiMocks.assign.mockResolvedValue(outcome("waitsUntilSwitch"));
  apiMocks.unassign.mockResolvedValue(outcome("waitsUntilSwitch"));
  // 默认"这台机器没有存量可收拢"：空态卡片里那段"检测到 N 家"因此不出现，
  // 四态的既有断言不受它干扰
  apiMocks.inventory.mockResolvedValue(INVENTORY_NONE);
});

describe("PoolRail 的四态", () => {
  /**
   * 第一次打开就说得出的一句人话（AC-18.1）：池还空着，但原版那边已经填过 N 家。
   *
   * 单独值得一条测试的是那次读的性质：它**一个字节都不写**，所以我们自己的表还没
   * 立起来时它也已经能说话，点一下直接进预览——中间没有"启用"那一步可点（D-9）。
   */
  it("空池也报得出「检测到家数」，点一下直接进预览", async () => {
    apiMocks.inventory.mockResolvedValue(INVENTORY_WITH_ROWS);
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.providersForApp.mockResolvedValue([]);
    apiMocks.scanProviders.mockResolvedValue({ groups: [], skipped: [] });

    const { container } = render(
      <PoolRail appType="claude" appName="Claude Code" />,
      { wrapper: setup().wrapper },
    );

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
 * 于是池头那颗就是上游那颗的同一份形状：同一个 `variant="solid"`、同一个文案键
 * （`provider.addProvider`，上游的键，不另造一句）、点开同一个 `AddProviderDialog`，
 * 连 `data-tour="add-provider"`（新手引导的锚点）也一起搬了过来；页头那颗随之从
 * `App.tsx` 里删掉了。真正写 `pool_create_entry` 的那条降级成池头
 * 下面的一句次级链接——它必须留在界面上，上游守卫
 * `tests/lib/registeredCommands.test.ts` 把"注册了却没人调的命令"当缺陷（§5.4）。
 */
describe("「添加」只在池头", () => {
  const rail = () =>
    render(<PoolRail appType="claude" appName="Claude Code" />, {
      wrapper: setup().wrapper,
    });

  it("池头那颗读的是上游的文案键，点了开的是池自己的对话框（D-14）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    const { container } = rail();

    const buttons = await screen.findAllByRole("button", {
      name: ADD_PROVIDER_LABEL,
    });
    expect(buttons).toHaveLength(1);
    fireEvent.click(buttons[0]);
    // 开的**不是**上游那个 `AddProviderDialog`（那会写当前 agent 的私有行、落中栏），
    // 而是池的对话框：新建是两步，第 1 步就是上游那台厂商模板选择器（D-13）。
    expect(await screen.findByTestId("pool-pick-host")).toBeInTheDocument();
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

  /**
   * 旧的"我们自己的五格小表单"已经删了（DEV-PLAN §11 D-11）：它和上游那张长得像、
   * 能做的事却少一截，正是本仓库注释里自己禁止的那类东西。这条测试因此换了对象——
   * 证的还是同一句承诺（"先攒进池、暂不指派"），但门变成了上游那扇。
   */
  it("池头这一颗写的是 pool_create_entry：点开的是上游那张表单，不是我们小一号的（D-11）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([]);
    const { container } = rail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    const form = await screen.findByTestId("stub-form");
    // 表单语言 = 当前 agent（判定说能直连，就不必换语言）
    expect(form).toHaveAttribute("data-app", "claude");
    // 池条目不直接写生效文件（I-3）→ 借 isProxyTakeover 关掉上游表单的 live 读取与提示
    expect(form).toHaveAttribute("data-proxy", "true");
    // 新建没有东西可翻译：不许白跑一次 pool_translate
    expect(apiMocks.translate).not.toHaveBeenCalled();
    // 协议那一格是我们的外壳独有的（上游表单里没有"这家上游说什么话"这一说）
    expect(screen.getByLabelText("Protocol")).toBeInTheDocument();
    // **D-12 的那条线画在这里**：新建时我们不传 `initialData`，于是上游表单里那台
    // 厂商模板选择器（`presetSelector = !initialData && <ProviderPresetSelector/>`，
    // `ProviderForm.tsx:2795`）就在——"添加沿用原版模板界面"靠的是这一条，不是我们自己
    // 又造了一台。反过来编辑时必须传初值（回填），同一道门因此把模板关掉：那是人的决定，
    // 放开它要花一个受控触点（DEV-PLAN §11 D-12）。哪天我们"顺手"在新增时也塞一个空对象
    // 当初值，模板会整台消失，这条用例就是拦这一下的。
    expect(form).toHaveAttribute("data-initial", "none");
    expectNoRawKeys(container);
  });

  it("行上的笔打开的是同一扇门，并把条目翻译成当前 agent 的方言回填", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    apiMocks.translate.mockResolvedValue({
      settingsConfig: { env: { ANTHROPIC_BASE_URL: relay.baseUrl } },
      name: "Relay",
      wire: "anthropic",
    });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    expect(await screen.findByTestId("stub-form")).toHaveAttribute(
      "data-app",
      "claude",
    );
    // 回填走的是后端那次翻译，不是我们自己拼 settingsConfig（I-8：方言知识只有一份）
    expect(apiMocks.translate).toHaveBeenCalledWith("claude", "pool-relay");
    expect(screen.getByTestId("stub-name")).toHaveValue("Relay");
    // 回填要初值，初值一进来上游就把模板选择器关掉（同上一条评论；D-12 选的是"不为编辑
    // 态花那一格"，要换厂商模板 = 新增一条 + 把旧的收回）。回填失败时这条不成立，
    // 见下面那条"翻译不回来"的用例。
    expect(screen.getByTestId("stub-form")).toHaveAttribute(
      "data-initial",
      "yes",
    );
    expect(screen.getByText("Edit pool entry")).toBeInTheDocument();
  });

  it("翻译不回来的那一格：红字说清表达不出，而模板机在这种情况下是露出来的（已知例外，不是不变式）", async () => {
    // D-12 的例外写进代码注释（PoolEntryDialog 头部）：`initialData` 来自这次翻译，
    // 翻译拒了它就没有 → 上游那道 `!initialData` 的门在**编辑**态也是开着的。
    // 今天不拦（不点保存就什么都不写，红字已经把话说完），但把它钉住：
    // 哪天有人以为"编辑态永远没有模板"并据此改上游，这里会先红。
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    apiMocks.translate.mockRejectedValue(
      new Error("CAPABILITY_UNKNOWN: this agent has no dialect registered"),
    );
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    expect(await screen.findByTestId("stub-form")).toBeInTheDocument();
    expect(screen.getByText(/can't express the entry/)).toBeInTheDocument();
    expect(screen.getByTestId("stub-form")).toHaveAttribute(
      "data-initial",
      "none",
    );
  });

  it("保存前先把方言解回池字段——池里存的是 codec 读出来的那一份，不是表单原文", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    apiMocks.translate.mockImplementation(
      (_appType: string, poolId: string | null | undefined) =>
        poolId
          ? Promise.resolve({
              settingsConfig: { env: { ANTHROPIC_BASE_URL: relay.baseUrl } },
              name: "Relay",
              wire: "anthropic",
            })
          : Promise.resolve({
              baseUrl: "https://192.0.2.99",
              apiKey: "sk-****decoded-fake",
              wire: "anthropic",
              readVia: "template",
              lost: [],
            }),
    );
    apiMocks.updateEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    rail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    fireEvent.click(await screen.findByRole("button", { name: "Save" }));

    await waitFor(() => expect(apiMocks.updateEntry).toHaveBeenCalled());
    expect(apiMocks.translate).toHaveBeenCalledWith("claude", null, {
      env: { ANTHROPIC_BASE_URL: "https://192.0.2.99" },
    });
    const input = apiMocks.updateEntry.mock.calls[0][0];
    expect(input).toMatchObject({
      id: "pool-relay",
      name: "Renamed Relay",
      baseUrl: "https://192.0.2.99",
      apiKey: "sk-****decoded-fake",
    });
  });

  it("当前 agent 没有自己的方言时换一门语言打开，并说清用的是谁的", async () => {
    // 为什么必须换一门语言：没有方言 = `pool_translate` 直接拒（`CAPABILITY_UNKNOWN`），
    // 表单会**空着**打开，而且上面那些字段名说的是另一个 agent 的话——空表 + 一句假话。
    // （这里以前写的是"不换就白屏"，那是我把 `ProviderForm.tsx:453` 那句 throw 读得太宽：
    // 19 家各有各的表单分支，那句只是 claude-desktop 落进通用表单时的不可达守卫。
    // 崩是不会崩的，退这一门语言仍然必要。DEV-PLAN §13.23 认这条错。）
    apiMocks.decide.mockResolvedValue(NO_CONVERT);
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([
      assignment("pool-relay", "kimi"),
    ]);
    apiMocks.translate.mockResolvedValue({
      settingsConfig: { env: { ANTHROPIC_BASE_URL: relay.baseUrl } },
      name: "Relay",
      wire: "anthropic",
    });

    render(<PoolRail appType="kimi" appName="Kimi Code" />, {
      wrapper: setup().wrapper,
    });
    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );

    const form = await screen.findByTestId("stub-form");
    expect(form).toHaveAttribute("data-app", "claude"); // anthropic 的老家人
    expect(form).not.toHaveAttribute("data-app", "kimi");
    expect(screen.getByText(/no dialect of its own yet/)).toBeInTheDocument();
  });

  it("投影行被上游删掉的那一行自己说出口，「重新投影」走的是一次 assign（T-70）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([
      { ...assignment("pool-relay"), projected: false },
    ]);
    const { container } = rail();

    expect(
      await screen.findByText("That agent's copy was deleted"),
    ).toBeInTheDocument();
    // 不是第五态：整栏仍然按它本来的样子画（四态另有截图与测试钉着）
    expect(
      container
        .querySelector("[data-pool-rail]")
        ?.getAttribute("data-pool-rail"),
    ).toBe("allAssigned");

    fireEvent.click(screen.getByRole("button", { name: "Re-project" }));
    await waitFor(() =>
      expect(apiMocks.assign).toHaveBeenCalledWith("pool-relay", "claude"),
    );
  });

  it("这颗按钮每一段都在：池的入口与当前看哪一段、与选中哪个 agent 都无关（D-14）", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([]);
    render(<PoolRail appType="claude" appName="Claude Code" />, {
      wrapper: setup().wrapper,
    });

    await screen.findByText("Relay");
    expect(
      screen.getByRole("button", { name: ADD_PROVIDER_LABEL }),
    ).toBeInTheDocument();
  });
});

/**
 * D-13：新建是两步（先选厂商模板、再填表），模板身份建的时候记下、编辑时不换。
 *
 * 这三件事各有一条用例，因为它们各自会**静默**坏掉：
 * ① 步骤机是我们外壳自己拼的（上游只导出了 Context），哪天退路写错，新建的第 1 步会
 *    变成一张空白页，或者反过来直接跳到表单、等于没有"先选厂商"这回事；
 * ② 模板身份是 `ProviderFormValues.presetId` 带出来的，我们不传它就丢了，而丢掉它
 *    界面不会有任何异样——编辑页只是少说一句"模板已定"；
 * ③ 编辑那条路**不传** `presetId` 是有意的（写侧也不认），传了反而是给"编辑换模板"
 *    留了后门。
 */
describe("D-13 两步与模板身份", () => {
  const renderRail = () =>
    render(<PoolRail appType="claude" appName="Claude Code" />, {
      wrapper: setup().wrapper,
    });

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

  it("新建先停在选厂商那一步，选完才进填写页", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.createEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    renderRail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    expect(await screen.findByTestId("pool-pick-host")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toHaveAttribute("data-step", "pick");

    // 用 findBy：外壳在判定回来之前只画第 1 步的画布，表单是晚一点才挂的
    fireEvent.click(await screen.findByTestId("stub-pick"));
    await waitFor(() =>
      expect(screen.getByRole("dialog")).toHaveAttribute("data-step", "form"),
    );
    expect(screen.queryByTestId("pool-pick-host")).toBeNull();
  });

  it("建条目时把选中的模板身份和图标一起写进 create 的入参", async () => {
    apiMocks.listEntries.mockResolvedValue([]);
    apiMocks.createEntry.mockResolvedValue({ entry: relay, outcomes: [] });
    apiMocks.translate.mockImplementation(
      (_appType: string, poolId: string | null | undefined) =>
        Promise.resolve(draftOf(poolId)),
    );
    renderRail();

    fireEvent.click(
      await screen.findByRole("button", { name: ADD_PROVIDER_LABEL }),
    );
    fireEvent.click(await screen.findByTestId("stub-pick"));
    fireEvent.click(
      await screen.findByRole("button", { name: "Create entry" }),
    );

    await waitFor(() => expect(apiMocks.createEntry).toHaveBeenCalled());
    expect(apiMocks.createEntry.mock.calls[0][0]).toMatchObject({
      presetId: "claude-7",
      icon: "deepseek",
      iconColor: "#4d6bfe",
      category: "third_party",
      baseUrl: "https://192.0.2.99",
    });
  });

  it("编辑页顶部说出模板在首次创建时确定，保存时也不传模板身份", async () => {
    const withTemplate = {
      ...relay,
      meta: { presetId: "claude-7" },
    } as PoolEntry;
    apiMocks.listEntries.mockResolvedValue([withTemplate]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    apiMocks.translate.mockImplementation(
      (_appType: string, poolId: string | null | undefined) =>
        Promise.resolve(draftOf(poolId)),
    );
    apiMocks.updateEntry.mockResolvedValue({
      entry: withTemplate,
      outcomes: [],
    });
    renderRail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    const strip = await screen.findByTestId("pool-template-strip");
    expect(strip).toHaveAttribute("data-preset-id", "claude-7");
    expect(strip.textContent).toMatch(/fixed at creation/i);
    // 编辑态没有第 1 步：模板已定，不再选
    expect(screen.queryByTestId("pool-pick-host")).toBeNull();

    fireEvent.click(await screen.findByRole("button", { name: "Save" }));
    await waitFor(() => expect(apiMocks.updateEntry).toHaveBeenCalled());
    expect(
      apiMocks.updateEntry.mock.calls[0][0].presetId,
      "编辑不许传模板身份：写了就是给换模板留了后门",
    ).toBeUndefined();
  });

  it("没有模板记录的条目直说没有记录，不编一个厂商名", async () => {
    apiMocks.listEntries.mockResolvedValue([relay]);
    apiMocks.providersForApp.mockResolvedValue([assignment("pool-relay")]);
    apiMocks.translate.mockResolvedValue({
      settingsConfig: { env: { ANTHROPIC_BASE_URL: relay.baseUrl } },
      name: "Relay",
      wire: "anthropic",
    });
    renderRail();

    fireEvent.click(
      await screen.findByRole("button", { name: "Edit pool entry" }),
    );
    const strip = await screen.findByTestId("pool-template-strip");
    expect(strip).toHaveAttribute("data-preset-id", "");
    expect(strip.textContent).toMatch(/no template on record/i);
  });
});
