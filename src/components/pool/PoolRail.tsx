/**
 * 右栏 Provider Pool（T-30 骨架 + 五态，DEV-PLAN §4.6）。
 *
 * 三条实现纪律值得写在前头：
 *
 * 1. **一切计数与五态都出自 `poolState.deriveRailView`**，组件自己不算数——
 *   "N of M" 与 "Show not assigned (M-N)" 必须来自同一份数据（§4.6）。
 * 2. **kill switch 关闭时这里只剩一块小板**（五态里的 `off`），而中栏那层包装
 *   （`PoolAssignedView`）直接不插 DOM。后端也有同一道闸：关闭时读命令返回空、
 *   写命令拒绝，所以这里就算被误渲染也写不进任何东西（NFR-4 / AC-10.1）。
 * 3. **只做后端今天真支持的动作**：指派 / 收回 / 新建条目。归并向导（M4）与漂移的
 *   两个出口（要一条 override 命令）在这里都**画成说明，不画成按钮**——
 *   一个点了没反应的按钮比一句"还没做"更坏。
 */

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  useAssignPoolEntry,
  useCreatePoolEntry,
  usePoolEntries,
  usePoolDecide,
  usePoolInventory,
  usePoolProvidersForApp,
  usePoolStatus,
  useSetPoolEnabled,
  useUnassignPoolEntry,
} from "@/lib/query/pool";
import type { PoolEntry, PoolWire } from "@/types/pool";
import { PoolEntryRow } from "./PoolEntryRow";
import { PoolImportDialog } from "./PoolImportDialog";
import {
  deriveRailView,
  driftedPoolIds,
  type RecentOutcome,
} from "./poolState";
import { registerPoolBundle } from "@/i18n/pool";

// 自有 bundle 在模块加载时挂上去：不碰上游 `src/i18n/index.ts`（I-5 零 diff）。
registerPoolBundle();

/** 协议选项。串必须与后端 `Wire::parse` 认得的四个一致，多一个都算不一致。 */
const WIRES: PoolWire[] = [
  "anthropic",
  "openai_chat",
  "openai_responses",
  "gemini_native",
];

export interface PoolRailProps {
  /** 指派上下文 = 左栏当前 agent（DEV-PLAN §4.6） */
  appType: string;
  /** 显示名；缺省时用 appType 原样，避免为了一个名字再加一次查询 */
  appName?: string;
  /**
   * 池头那颗「添加供应商」要做的事：由 `App.tsx` 交过来，就是上游那颗按钮原本做的事
   * （打开 `AddProviderDialog`，带预设与各家 agent 自己的表单）。表单留在 App 那边，
   * 右栏不接管它的状态——我们只把入口搬过来，不复制一份对话框。
   */
  onAddProvider?: () => void;
}

export function PoolRail({ appType, appName, onAddProvider }: PoolRailProps) {
  const { t } = useTranslation();
  const { data: status } = usePoolStatus();
  const enabled = status?.enabled ?? false;
  const entries = usePoolEntries(enabled);
  const forApp = usePoolProvidersForApp(appType, enabled);
  const setEnabled = useSetPoolEnabled();

  // 漂移只来自"刚刚发生的写"：读路径今天不返回漂移（见 poolState.ts 的注释）。
  const [recent, setRecent] = useState<RecentOutcome[]>([]);
  const [adding, setAdding] = useState(false);
  const [importing, setImporting] = useState(false);
  // 故意不按 enabled 传：关闭态那张卡要靠它说话（见 usePoolInventory 的注释）
  const { data: inventory } = usePoolInventory();

  const view = useMemo(
    () =>
      deriveRailView({
        enabled,
        entries: entries.data ?? [],
        assignments: forApp.data ?? [],
        driftedIds: driftedPoolIds(recent),
      }),
    [enabled, entries.data, forApp.data, recent],
  );

  const assign = useAssignPoolEntry();
  const unassign = useUnassignPoolEntry();
  const label = appName ?? appType;

  const record = (poolId: string, outcome: RecentOutcome["outcomes"][number]) =>
    setRecent((prev) => [
      ...prev.filter((r) => r.poolId !== poolId),
      { poolId, outcomes: [outcome] },
    ]);

  const toggle = (entry: PoolEntry, assigned: boolean) => {
    const variables = { poolId: entry.id, appType };
    if (assigned) {
      unassign.mutate(variables, {
        onSuccess: (outcome) => record(entry.id, outcome),
      });
    } else {
      assign.mutate(variables, {
        onSuccess: (outcome) => record(entry.id, outcome),
      });
    }
  };

  const pending = assign.isPending || unassign.isPending;

  const stateLine = () => {
    const count = view.counts;
    switch (view.state) {
      case "drift":
        return t("pool.state.drift", {
          count: view.driftedIds.size,
          defaultValue: `${view.driftedIds.size} entries were not overwritten`,
        });
      case "allAssigned":
        return t("pool.state.allAssigned", {
          count: count.pooled,
          assigned: count.assigned,
          pooled: count.pooled,
          app: label,
        });
      default:
        return t("pool.state.partial", {
          count: count.pooled,
          assigned: count.assigned,
          pooled: count.pooled,
          app: label,
        });
    }
  };

  return (
    <aside
      aria-label={t("pool.title")}
      className="flex w-[320px] shrink-0 flex-col gap-2 overflow-y-auto border-s border-border bg-app px-3 py-3"
      data-pool-rail={view.state}
    >
      <header className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="truncate text-sm font-semibold text-fg-1">
            {t("pool.title")}
          </h2>
          {enabled && (
            <p className="truncate text-xs text-fg-3">
              {t("pool.assigningTo", { app: label })}
            </p>
          )}
        </div>
        <HoverTip
          content={enabled ? t("pool.disable") : t("pool.enable")}
          side="bottom"
        >
          <Switch
            checked={enabled}
            disabled={setEnabled.isPending}
            onCheckedChange={(next) => setEnabled.mutate(next)}
            aria-label={enabled ? t("pool.disable") : t("pool.enable")}
          />
        </HoverTip>
      </header>

      {/* 「添加」只在池头发生（FR-7 / §4.6），而且**就是上游那颗按钮**：同一个
          `variant="solid"`、同一句 `t("provider.addProvider")`、点开同一个上游新增
          对话框——开池前后用户看到的是同一个动作，只是从页头搬进了池头（页头那颗
          因此让位，见 `App.tsx`）。我们不自造一颗"看起来像但功能小一号"的按钮。

          下面那条次级链接是唯一真正写 `pool_create_entry` 的入口：先攒进池、暂不
          指派。它必须留着一个界面调用点——上游守卫
          `tests/lib/registeredCommands.test.ts` 把"注册了却没人调的命令"当缺陷（§5.4）。 */}
      {enabled && (
        <div className="flex shrink-0 flex-col gap-1.5">
          {onAddProvider && (
            <Button
              variant="solid"
              size="regular"
              className="w-full justify-center gap-1"
              onClick={onAddProvider}
            >
              <Plus aria-hidden className="h-4 w-4" />
              {t("provider.addProvider")}
            </Button>
          )}
          {adding ? (
            <PoolAddForm
              onCancel={() => setAdding(false)}
              onCreated={() => {
                setAdding(false);
                void entries.refetch();
              }}
            />
          ) : (
            <button
              type="button"
              className="self-start text-xs text-fg-3 underline decoration-fg-3 decoration-dotted underline-offset-2"
              onClick={() => setAdding(true)}
            >
              {t("pool.add")}
            </button>
          )}
        </div>
      )}

      {!enabled && (
        <div className="rounded-lg border border-border px-3 py-3 text-xs text-fg-3">
          <p className="text-sm font-medium text-fg-1">{t("pool.off.title")}</p>
          <p className="mt-1">{t("pool.off.body")}</p>
          {/* 首次运行的落地页（§4.13-C）：计数来自一条**不受开关挡、也不写任何字节**的
              读命令，所以这句"检测到 N 家"在池还没启用、我们自己的表还没建起来时就能说。
              点一下 = 启用 + 打开预览，两步都在用户手上，没有启动路径上的自动行为。 */}
          {inventory && inventory.readableRows > 0 && (
            <div className="mt-2 flex flex-col gap-1.5">
              <p>
                {t("pool.off.detected", {
                  count: inventory.readableRows,
                  defaultValue: `检测到 ${inventory.readableRows} 家原版填过的供应商`,
                })}
                {inventory.sameAddressGroups > 0 && (
                  <span className="text-fg-4">
                    {" · "}
                    {t("pool.off.detectedGroups", {
                      // count 决定复数形式（i18next 认的是 count，不是任意变量名），
                      // groups 留给文案本身插值用——少传一个就会静默退回 defaultValue
                      count: inventory.sameAddressGroups,
                      groups: inventory.sameAddressGroups,
                      defaultValue: `${inventory.sameAddressGroups} 组同地址（是不是同一家由你确认）`,
                    })}
                  </span>
                )}
              </p>
              {inventory.officialRows > 0 && (
                <p className="text-fg-4">
                  {t("pool.off.officialSkipped", {
                    count: inventory.officialRows,
                    defaultValue: `已排除 ${inventory.officialRows} 张官方订阅卡（不入池）`,
                  })}
                </p>
              )}
              {inventory.unreadableRows > 0 && (
                <p className="text-fg-4">
                  {t("pool.off.unreadable", {
                    count: inventory.unreadableRows,
                    defaultValue: `另有 ${inventory.unreadableRows} 行我们的读取器还不认（不会猜）`,
                  })}
                </p>
              )}
              <Button
                size="sm"
                variant="solid"
                className="w-full justify-center"
                disabled={setEnabled.isPending}
                onClick={() =>
                  setEnabled.mutate(true, {
                    onSuccess: () => setImporting(true),
                  })
                }
              >
                {t("pool.off.enableAndImport", {
                  defaultValue: "启用并收拢…",
                })}
              </Button>
            </div>
          )}
        </div>
      )}

      {enabled && entries.isPending && (
        <p className="text-xs text-fg-3">{t("pool.loading")}</p>
      )}

      {enabled && (entries.isError || forApp.isError) && (
        <div className="text-xs text-fg-3">
          <p>{t("pool.error")}</p>
          <Button
            size="sm"
            variant="ghost"
            className="mt-1 px-0"
            onClick={() =>
              void Promise.all([entries.refetch(), forApp.refetch()])
            }
          >
            {t("pool.retry")}
          </Button>
        </div>
      )}

      {enabled && entries.data?.length === 0 && !entries.isPending && (
        <div className="rounded-lg border border-dashed border-border px-3 py-3 text-xs text-fg-3">
          <p className="text-sm font-medium text-fg-1">
            {t("pool.empty.title")}
          </p>
          <p className="mt-1">{t("pool.empty.body")}</p>
          {/* 空池有两条路：手工建一条，或者把原版填过的收拢进来。两个入口都给，
              但都不自动动用户的数据——收拢永远是一次点出来的动作（FR-8）。 */}
          {inventory && inventory.readableRows > 0 && (
            <button
              type="button"
              className="mt-2 block self-start text-xs text-fg-3 underline decoration-fg-3 decoration-dotted underline-offset-2"
              onClick={() => setImporting(true)}
            >
              {t("pool.empty.importFromUpstream", {
                count: inventory.readableRows,
                defaultValue: `从 CC Switch 已有的 ${inventory.readableRows} 家里收拢…`,
              })}
            </button>
          )}
          <p className="mt-2">{t("pool.empty.consolidatePending")}</p>
        </div>
      )}

      <PoolImportDialog
        open={importing}
        onOpenChange={setImporting}
        onAdopted={() => {
          void entries.refetch();
        }}
      />

      {enabled &&
        view.state !== "off" &&
        entries.data &&
        entries.data.length > 0 && (
          <>
            <p className="text-xs text-fg-3">{stateLine()}</p>
            <ul className="flex flex-col gap-1.5">
              {entries.data.map((entry) => (
                <PoolRailRow
                  key={entry.id}
                  entry={entry}
                  appType={appType}
                  appName={label}
                  assigned={view.assignedIds.has(entry.id)}
                  drifted={view.driftedIds.has(entry.id)}
                  pending={pending}
                  onToggle={() => toggle(entry, view.assignedIds.has(entry.id))}
                />
              ))}
            </ul>
          </>
        )}
    </aside>
  );
}

/**
 * 一行 = 一次判定查询。
 *
 * `usePoolDecide` 的 key 是 `(appType, wire)`，所以十条同协议的条目只会打一次
 * `pool_decide`（`poolQueries.test.tsx` 里钉着这件事）。
 */
function PoolRailRow({
  entry,
  appType,
  appName,
  assigned,
  drifted,
  pending,
  onToggle,
}: {
  entry: PoolEntry;
  appType: string;
  appName: string;
  assigned: boolean;
  drifted: boolean;
  pending: boolean;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const { data: decision } = usePoolDecide(appType, entry.wire);
  return (
    <PoolEntryRow
      entry={entry}
      assigned={assigned}
      decision={decision}
      // 持有者名单要一次 `pool_entry_holders` 查询，等删除确认框（T-37）一起接：
      // 宁可不显示，也不写一个凑数的 "1 agents"（§4.6 的计数纪律）。
      drifted={drifted}
      pending={pending}
      onToggle={onToggle}
      slotLabels={{
        assign: t("pool.assign", { app: appName }),
        unassign: t("pool.unassign", { app: appName }),
      }}
    />
  );
}

/** 最小新建表单：三个必填/半必填字段，其余留给上游的供应商编辑器（T-32）。 */
function PoolAddForm({
  onCancel,
  onCreated,
}: {
  onCancel: () => void;
  onCreated: () => void;
}) {
  const { t } = useTranslation();
  const create = useCreatePoolEntry();
  const [name, setName] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [wire, setWire] = useState<PoolWire>("anthropic");
  const valid = name.trim().length > 0 && baseUrl.trim().length > 0;

  return (
    <form
      className="flex flex-col gap-1.5 rounded-lg border border-border px-2.5 py-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid) return;
        create.mutate(
          { name: name.trim(), baseUrl: baseUrl.trim(), apiKey, wire },
          { onSuccess: onCreated },
        );
      }}
    >
      <Input
        value={name}
        onChange={(event) => setName(event.target.value)}
        placeholder={t("pool.form.name")}
        aria-label={t("pool.form.name")}
      />
      <Input
        value={baseUrl}
        onChange={(event) => setBaseUrl(event.target.value)}
        // RFC 5737 的文档地址段：占位符也不能长得像一个真的能用的端点
        placeholder="https://192.0.2.10"
        aria-label={t("pool.form.baseUrl")}
      />
      <Input
        type="password"
        value={apiKey}
        onChange={(event) => setApiKey(event.target.value)}
        placeholder="sk-****"
        aria-label={t("pool.form.apiKey")}
      />
      <select
        value={wire}
        onChange={(event) => setWire(event.target.value as PoolWire)}
        aria-label={t("pool.form.protocol")}
        className="rounded-md border border-border bg-transparent px-1.5 py-1 text-xs text-fg-2"
      >
        {WIRES.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
      </select>
      <div className="flex gap-1.5">
        <Button type="submit" size="sm" disabled={!valid || create.isPending}>
          {t("pool.form.submit")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
          {t("pool.form.cancel")}
        </Button>
      </div>
    </form>
  );
}
