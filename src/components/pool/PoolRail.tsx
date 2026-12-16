/**
 * 右栏 Provider Pool（T-30 骨架 + 四态，DEV-PLAN §4.6）。
 *
 * 三条实现纪律值得写在前头：
 *
 * 1. **一切计数与四态都出自 `poolState.deriveRailView`**，组件自己不算数——
 *   "N of M" 与 "Show not assigned (M-N)" 必须来自同一份数据（§4.6）。
 * 2. **这一栏永远在**（DEV-PLAN §11 D-9）。顶上那颗"禁用 provider 池"的开关、它背后
 *   的 `pool_status` / `pool_set_enabled` 两条命令、以及五态里的 `off` 都在人的一句话
 *   之后删了：池就是这款产品本身，没有"关掉之后长得和上游一模一样"这个状态。
 *   ——同理，池条目的新增与编辑**复用上游那张表单**（`PoolEntryDialog`），
 *   不另起一副面孔（DEV-PLAN §11 D-11）。
 * 3. **只做后端今天真支持的动作**：指派 / 收回 / 新建 / 编辑条目。归并向导（M4）与漂移的
 *   两个出口（要一条 override 命令）在这里都**画成说明，不画成按钮**——
 *   一个点了没反应的按钮比一句"还没做"更坏。
 */

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  useAssignPoolEntry,
  usePoolEntries,
  usePoolDecide,
  usePoolInventory,
  usePoolProvidersForApp,
  useUnassignPoolEntry,
} from "@/lib/query/pool";
import type { PoolEntry } from "@/types/pool";
import { PoolEntryDialog } from "./PoolEntryDialog";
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
  const entries = usePoolEntries();
  const forApp = usePoolProvidersForApp(appType);

  // 漂移只来自"刚刚发生的写"：读路径今天不返回漂移（见 poolState.ts 的注释）。
  const [recent, setRecent] = useState<RecentOutcome[]>([]);
  /** `null` = 关着；"new" = 新建；其余 = 编辑那个 id（T-69 / D-11） */
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  // 计数总览一次写入都没有，所以右栏一挂载就问它，不必等任何前置条件
  const { data: inventory } = usePoolInventory();

  const view = useMemo(
    () =>
      deriveRailView({
        entries: entries.data ?? [],
        assignments: forApp.data ?? [],
        driftedIds: driftedPoolIds(recent),
      }),
    [entries.data, forApp.data, recent],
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
          <p className="truncate text-xs text-fg-3">
            {t("pool.assigningTo", { app: label })}
          </p>
        </div>
        {/* 顶上原来是一颗「禁用 provider 池」的开关。它、它背后那两条命令
            （`pool_status` / `pool_set_enabled`）与五态里的 `off` 一起在
            DEV-PLAN §11 D-9 里被划掉了：池没有"关着"的样子。 */}
      </header>

      {/* 「添加」只在池头发生（FR-7 / §4.6），而且**就是上游那颗按钮**：同一个
          `variant="solid"`、同一句 `t("provider.addProvider")`、点开同一个上游新增
          对话框——`data-tour="add-provider"` 也跟着搬了过来，新手引导指的就是这颗。
          我们不自造一颗"看起来像但功能小一号"的按钮。

          下面那条次级链接是真正写 `pool_create_entry` 的入口：先攒进池、暂不指派，
          点开的是 `PoolEntryDialog`——**里面就是上游那张表单**（D-11），不是我们
          自造的五格小表单（那颗已删）。它必须留着一个界面调用点——上游守卫
          `tests/lib/registeredCommands.test.ts` 把"注册了却没人调的命令"当缺陷（§5.4）。 */}
      <div className="flex shrink-0 flex-col gap-1.5">
        {onAddProvider && (
          <Button
            variant="solid"
            size="regular"
            className="w-full justify-center gap-1"
            data-tour="add-provider"
            onClick={onAddProvider}
          >
            <Plus aria-hidden className="h-4 w-4" />
            {t("provider.addProvider")}
          </Button>
        )}
        <button
          type="button"
          className="self-start text-xs text-fg-3 underline decoration-fg-3 decoration-dotted underline-offset-2"
          onClick={() => setEditing("new")}
        >
          {t("pool.add")}
        </button>
        {/* 收拢的常驻入口，只在**池里已经有条目**时挂出来：池还空着的时候空态卡片
            自己就是那颗按钮，同一屏不该有两个入口。原版那边后来可能又添了几家，
            所以有了条目以后这条也得一直够得着。 */}
        {inventory &&
          inventory.readableRows > 0 &&
          (entries.data?.length ?? 0) > 0 && (
            <button
              type="button"
              className="self-start text-xs text-fg-3 underline decoration-fg-3 decoration-dotted underline-offset-2"
              onClick={() => setImporting(true)}
            >
              {t("pool.empty.importFromUpstream", {
                count: inventory.readableRows,
                defaultValue: `Import from the ${inventory.readableRows} providers CC Switch already has…`,
              })}
            </button>
          )}
      </div>

      {entries.isPending && (
        <p className="text-xs text-fg-3">{t("pool.loading")}</p>
      )}

      {(entries.isError || forApp.isError) && (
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

      {entries.data?.length === 0 && !entries.isPending && (
        <div className="rounded-lg border border-dashed border-border px-3 py-3 text-xs text-fg-3">
          <p className="text-sm font-medium text-fg-1">
            {t("pool.empty.title")}
          </p>
          <p className="mt-1">{t("pool.empty.body")}</p>
          {/* 第一次打开就说得出口的一句人话：池里还空着，但原版那边已经填过 N 家。
              计数来自一条**一个字节都不写**的读命令，所以我们自己的表还不存在时
              它也已经能说话。两个入口都给，但都不自动动用户的数据（FR-8）。 */}
          {inventory && inventory.readableRows > 0 && (
            <div className="mt-2 flex flex-col gap-1.5">
              <p>
                {t("pool.empty.detected", {
                  count: inventory.readableRows,
                  defaultValue: `Found ${inventory.readableRows} providers already filled in by CC Switch`,
                })}
                {inventory.sameAddressGroups > 0 && (
                  <span className="text-fg-4">
                    {" · "}
                    {t("pool.empty.detectedGroups", {
                      // count 决定复数形式（i18next 认的是 count，不是任意变量名），
                      // groups 留给文案本身插值用——少传一个就会静默退回 defaultValue
                      count: inventory.sameAddressGroups,
                      groups: inventory.sameAddressGroups,
                      defaultValue: `${inventory.sameAddressGroups} groups share an address (you decide whether they're the same vendor)`,
                    })}
                  </span>
                )}
              </p>
              {inventory.officialRows > 0 && (
                <p className="text-fg-4">
                  {t("pool.empty.officialSkipped", {
                    count: inventory.officialRows,
                    defaultValue: `${inventory.officialRows} official subscription cards excluded (those never enter the pool)`,
                  })}
                </p>
              )}
              {inventory.unreadableRows > 0 && (
                <p className="text-fg-4">
                  {t("pool.empty.unreadable", {
                    count: inventory.unreadableRows,
                    defaultValue: `${inventory.unreadableRows} more rows we cannot read yet — we won’t guess their dialects`,
                  })}
                </p>
              )}
              <Button
                size="sm"
                variant="solid"
                className="w-full justify-center"
                onClick={() => setImporting(true)}
              >
                {t("pool.empty.importNow", {
                  defaultValue: "Import…",
                })}
              </Button>
            </div>
          )}
          <p className="mt-2">{t("pool.empty.consolidatePending")}</p>
        </div>
      )}

      <PoolEntryDialog
        open={editing !== null}
        onOpenChange={(next) => !next && setEditing(null)}
        appType={appType}
        appName={label}
        poolId={editing === "new" ? null : editing}
        onSaved={() => void entries.refetch()}
      />

      <PoolImportDialog
        open={importing}
        onOpenChange={setImporting}
        onAdopted={() => {
          void entries.refetch();
        }}
      />

      {view.state !== "empty" && entries.data && entries.data.length > 0 && (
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
                missing={view.missingIds.has(entry.id)}
                pending={pending}
                onToggle={() => toggle(entry, view.assignedIds.has(entry.id))}
                onEdit={() => setEditing(entry.id)}
                onReproject={() => toggle(entry, false)}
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
  missing,
  pending,
  onToggle,
  onEdit,
  onReproject,
}: {
  entry: PoolEntry;
  appType: string;
  appName: string;
  assigned: boolean;
  drifted: boolean;
  missing: boolean;
  pending: boolean;
  onToggle: () => void;
  onEdit: () => void;
  onReproject: () => void;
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
      missing={missing}
      pending={pending}
      onToggle={onToggle}
      onEdit={onEdit}
      onReproject={onReproject}
      slotLabels={{
        assign: t("pool.assign", { app: appName }),
        unassign: t("pool.unassign", { app: appName }),
      }}
    />
  );
}
