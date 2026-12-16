import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { I18nextProvider, initReactI18next } from "react-i18next";
import { createInstance } from "i18next";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const apiMocks = vi.hoisted(() => ({
  scanProviders: vi.fn(),
  adoptProviders: vi.fn(),
}));

vi.mock("@/lib/api/pool", () => ({ poolApi: apiMocks }));

import { PoolImportDialog } from "@/components/pool/PoolImportDialog";
import { poolResources } from "@/i18n/pool";
import type { PoolAdoptReport, PoolScanReport } from "@/types/pool";

/**
 * 收拢预览（T-45 / T-63）。这个对话框是整套迁移里唯一一处"用户替我们做判断"的地方，
 * 所以它的默认值比它的功能更值得测：
 *
 * 1. **默认一条都不勾**（FR-8）。勾上了才会被收拢，收拢完就会出现在池里。
 * 2. **同地址不同 Key 的组不解决就不许提交**（AC-18.2）。
 * 3. **提交只带来源键**（A-5），界面里根本没有明文凭据。
 * 4. **读不出来的行要看得见原因**，否则用户只能猜我们漏了什么。
 */

const i18n = createInstance();
beforeAll(async () => {
  await i18n.use(initReactI18next).init({
    lng: "en",
    resources: { en: { translation: poolResources.en } },
    interpolation: { escapeValue: false },
  });
});

function setup() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>
        <I18nextProvider i18n={i18n}>{children}</I18nextProvider>
      </QueryClientProvider>
    ),
  };
}

function candidate(
  sourceKey: string,
  keyTail: string,
  extra: Partial<{
    alreadyAdopted: boolean;
    lost: string[];
    model: string;
  }> = {},
) {
  const [appId, sourceId] = sourceKey.split(":");
  return {
    appId,
    sourceId,
    sourceKey,
    name: `row ${sourceId}`,
    baseUrl: "https://192.0.2.10/v1",
    wire: "anthropic" as const,
    keyMask: keyTail,
    keyHash: keyTail.repeat(4),
    lost: extra.lost ?? [],
    alreadyAdopted: extra.alreadyAdopted ?? false,
    model: extra.model,
  };
}

const REPORT: PoolScanReport = {
  groups: [
    {
      address: "https://192.0.2.10/v1",
      wire: "anthropic",
      keyConflict: false,
      candidates: [
        candidate("claude:solo", "****1111", { lost: ["env.MY_TOGGLE"] }),
      ],
    },
  ],
  skipped: [
    {
      appId: "pi",
      sourceId: "pi-1",
      name: "row pi-1",
      reasonCode: "NO_READER",
      i18nKey: "pool.import.refusal.noReader",
      officialRule: null,
    },
  ],
};

const CONFLICTING: PoolScanReport = {
  groups: [
    {
      address: "https://198.51.100.7/v1",
      wire: "anthropic",
      keyConflict: true,
      candidates: [
        candidate("claude:left", "****1111"),
        candidate("codex:right", "****2222"),
      ],
    },
  ],
  skipped: [],
};

const DONE: PoolAdoptReport = {
  created: [{ poolId: "pool-new", sourceKey: "claude:solo", name: "row solo" }],
  already: [],
  failed: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  apiMocks.scanProviders.mockResolvedValue(REPORT);
  apiMocks.adoptProviders.mockResolvedValue(DONE);
});

describe("PoolImportDialog", () => {
  it("打开就清点，并且一条都不预先勾上", async () => {
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    await screen.findByText("row solo");
    expect(apiMocks.scanProviders).toHaveBeenCalled();

    // Radix 的 Dialog 挂在 body 上的 portal 里，所以一律用 screen 查（container 看不见）
    const boxes = await screen.findAllByRole("checkbox");
    expect(boxes).toHaveLength(1);
    expect(boxes[0]).not.toBeChecked();
    // 提交按钮上写着 0 且点不动
    const submit = screen.getByRole("button", { name: /Consolidate/ });
    expect(submit).toBeDisabled();
    expect(submit.textContent).toMatch(/0/);
  });

  it("勾中之后才允许提交，而且提交只带来源键", async () => {
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    const box = await screen.findByRole("checkbox");
    fireEvent.click(box);
    const submit = screen.getByRole("button", { name: /Consolidate/ });
    await waitFor(() => expect(submit).toBeEnabled());
    fireEvent.click(submit);
    await waitFor(() =>
      expect(apiMocks.adoptProviders).toHaveBeenCalledWith(["claude:solo"]),
    );
  });

  it("会丢的键与读不出来的原因都摆在界面上，不留裸文案键", async () => {
    const { container } = render(
      <PoolImportDialog open onOpenChange={() => {}} />,
      { wrapper: setup().wrapper },
    );
    await screen.findByText(/not carried over: env.MY_TOGGLE/);
    fireEvent.click(screen.getByText(/1 row did not make the list/));
    expect(
      await screen.findByText(/we cannot read this agent's dialect/i),
    ).toBeInTheDocument();

    const raw = [...container.querySelectorAll("*")].filter(
      (node) =>
        node.children.length === 0 &&
        /^pool\.[a-zA-Z.]+$/.test(node.textContent ?? ""),
    );
    expect(raw.map((node) => node.textContent)).toEqual([]);
  });

  /** AC-18.2 的界面那一半。 */
  it("同地址不同 Key：不选不给提交，选了一把就解锁", async () => {
    apiMocks.scanProviders.mockResolvedValue(CONFLICTING);
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    await screen.findByText(/Keys differ/i);
    const submit = screen.getByRole("button", { name: /Consolidate/ });
    const radios = await screen.findAllByRole("radio");
    expect(radios).toHaveLength(2);
    expect(submit).toBeDisabled();

    fireEvent.click(radios[0]);
    await waitFor(() => expect(submit).toBeEnabled());
    fireEvent.click(submit);
    await waitFor(() =>
      expect(apiMocks.adoptProviders).toHaveBeenCalledWith(["claude:left"]),
    );
  });

  it("已经收拢过的行灰着、写着「已在池里」，也不算进提交", async () => {
    apiMocks.scanProviders.mockResolvedValue({
      ...REPORT,
      groups: [
        {
          ...REPORT.groups[0],
          candidates: [
            candidate("claude:solo", "****1111", { alreadyAdopted: true }),
          ],
        },
      ],
    });
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    const box = await screen.findByRole("checkbox");
    expect(box).toBeDisabled();
    expect(screen.getByText(/already pooled/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Consolidate/ })).toBeDisabled();
  });

  it("收拢完给出条数，并提醒备份做过、源行未动", async () => {
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    fireEvent.click(await screen.findByRole("checkbox"));
    fireEvent.click(screen.getByRole("button", { name: /Consolidate/ }));
    expect(await screen.findByText(/1 new entr/)).toBeInTheDocument();
    expect(screen.getByText(/backup was taken/i)).toBeInTheDocument();
  });

  it("没有可收拢的东西时直说，不画一个空列表假装有事", async () => {
    apiMocks.scanProviders.mockResolvedValue({ groups: [], skipped: [] });
    render(<PoolImportDialog open onOpenChange={() => {}} />, {
      wrapper: setup().wrapper,
    });
    expect(
      await screen.findByText(/Nothing to consolidate/),
    ).toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  });
});
