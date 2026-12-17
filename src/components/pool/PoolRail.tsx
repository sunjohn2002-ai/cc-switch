/**
 * 右栏 Provider Pool（D-14 起的"池自己的视图"）。
 *
 * 三条实现纪律值得写在前头：
 *
 * 1. **这一栏与选中的 agent 无关**（DEV-PLAN §11 D-14）。它读的是**全部**接线
 *    （`pool_all_assignments`），不是"当前 agent 那一份"——所以切 agent 时右栏一个像素
 *    都不变。指派与收回都要**显式选 agent**，没有"当前 agent"可以隐含。中栏那条计数条
 *    （`PoolAssignedView`）仍然是 per-agent 的，它归中栏，不归这里。
 * 2. **一切计数与四态都出自 `poolState.derivePoolView`**，组件自己不算数。
 * 3. **只做后端今天真支持的动作**：指派 / 收回 / 新建 / 编辑条目。归并向导与漂移的
 *    两个出口在这里都**画成说明，不画成按钮**——一个点了没反应的按钮比一句"还没做"更坏。
 *
 * 池头那颗「添加供应商」开的是池自己的对话框（`PoolEntryDialog`），条目落进池、不指派
 * （D-14）；它**不是**上游的 `AddProviderDialog`。
 */

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  useAssignPoolEntry,
  usePoolAllAssignments,
  usePoolEntries,
  usePoolInventory,
  useUnassignPoolEntry,
} from "@/lib/query/pool";
import type { ApplyOutcome, PoolEntry } from "@/types/pool";
import { PoolEntryDialog } from "./PoolEntryDialog";
import { PoolEntryGlobalRow } from "./PoolEntryGlobalRow";
import { PoolImportDialog } from "./PoolImportDialog";
import {
  derivePoolView,
  driftedPoolIds,
  type RecentOutcome,
} from "./poolState";
import { registerPoolBundle } from "@/i18n/pool";

// 自有 bundle 在模块加载时挂上去：不碰上游 `src/i18n/index.ts`（I-5 零 diff）。
registerPoolBundle();

/**
 * 右栏**不收任何 agent 相关的东西**（D-14）。以前它收 `appType` / `appName`，
 * 那是因为它画的是"当前 agent 的指派视图"；现在它画池本身。
 */
export function PoolRail() {
  const { t } = useTranslation();
  const entries = usePoolEntries();
  const assignments = usePoolAllAssignments();

  // 漂移只来自"刚刚发生的写"：读路径今天不返回漂移（见 poolState.ts 的注释）。
  const [recent, setRecent] = useState<RecentOutcome[]>([]);
  /** `null` = 关着；"new" = 新建；其余 = 编辑那个 id（T-69 / D-11 / D-13） */
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  // 计数总览一次写入都没有，所以右栏一挂载就问它，不必等任何前置条件
  const { data: inventory } = usePoolInventory();

  const view = useMemo(
    () =>
      derivePoolView({
        entries: entries.data ?? [],
        assignments: assignments.data ?? [],
        driftedIds: driftedPoolIds(recent),
      }),
    [entries.data, assignments.data, recent],
  );

  const assign = useAssignPoolEntry();
  const unassign = useUnassignPoolEntry();

  const record = (poolId: string, outcome: ApplyOutcome) =>
    setRecent((prev) => [
      ...prev.filter((report) => report.poolId !== poolId),
      { poolId, outcomes: [outcome] },
    ]);

  const onAssign = (entry: PoolEntry, appType: string) =>
    assign.mutate(
      { poolId: entry.id, appType },
      { onSuccess: (outcome) => record(entry.id, outcome) },
    );
  const onUnassign = (entry: PoolEntry, appType: string) =>
    unassign.mutate(
      { poolId: entry.id, appType },
      { onSuccess: (outcome) => record(entry.id, outcome) },
    );

  const pending = assign.isPending || unassign.isPending;

  const stateLine = () => {
    const count = view.counts;
    if (view.state === "attention") {
      return t("pool.state.attention", {
        count: view.missing.size + view.driftedIds.size,
        defaultValue: `${view.missing.size + view.driftedIds.size} entries need a look`,
      });
    }
    if (view.state === "held") {
      return t("pool.state.held", {
        count: count.pooled,
        held: count.held,
        pooled: count.pooled,
        defaultValue: `${count.held} of ${count.pooled} pooled entries are held by at least one agent`,
      });
    }
    return t("pool.state.idle", {
      count: count.pooled,
      defaultValue: `${count.pooled} pooled entries, none assigned yet`,
    });
  };

  const editingEntry =
    editing && editing !== "new"
      ? (entries.data?.find((item) => item.id === editing) ?? null)
      : null;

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
          {/* 副标题不再说"正在指派给 X"：池与 agent 无关（D-14） */}
          <p className="truncate text-xs text-fg-3">{t("pool.subtitle")}</p>
        </div>
      </header>

      {/* 「添加」只在池头发生（FR-7 / §4.6），而且**沿用上游那颗按钮的长相**：同一个
          `variant="solid"`、同一句 `t("provider.addProvider")`、`data-tour="add-provider"`
          也跟着搬过来，新手引导指的就是这颗。

          它点开的是**池自己的**对话框（D-14）：条目落进池、不指派，所以不会出现在中栏。
          改这之前它开的是上游的 `AddProviderDialog`，写的是当前 agent 的私有 provider 行——
          于是"添加供应商"之后那张卡直接出现在中栏，既不进池也不归池管。人定的原则是：
          agent 侧那份方言 provider 是在池指派过去的基础信息之上建出来的，所以这条路在
          池头关掉了（中栏空态那颗上游按钮仍在，它是上游自己的入口，不是我们的）。 */}
      <div className="flex shrink-0 flex-col gap-1.5">
        <Button
          variant="solid"
          size="regular"
          className="w-full justify-center gap-1"
          data-tour="add-provider"
          onClick={() => setEditing("new")}
        >
          <Plus aria-hidden className="h-4 w-4" />
          {t("provider.addProvider")}
        </Button>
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

      {(entries.isError || assignments.isError) && (
        <div className="text-xs text-fg-3">
          <p>{t("pool.error")}</p>
          <Button
            size="sm"
            variant="ghost"
            className="mt-1 px-0"
            onClick={() =>
              void Promise.all([entries.refetch(), assignments.refetch()])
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
        poolId={editing === "new" ? null : editing}
        // 编辑页顶部那条"模板在首次创建时确定"要读条目自己记下的 `meta.presetId`（D-13）；
        // 表单说哪门方言也由这条的协议决定（D-14：对话框同样不收"当前 agent"）。
        entry={editingEntry}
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
              <PoolEntryGlobalRow
                key={entry.id}
                entry={entry}
                holders={view.holders.get(entry.id) ?? []}
                missing={view.missing.get(entry.id) ?? []}
                drifted={view.driftedIds.has(entry.id)}
                pending={pending}
                onAssign={(appType) => onAssign(entry, appType)}
                onUnassign={(appType) => onUnassign(entry, appType)}
                // 重新投影 = 对那个 agent 再指派一次（幂等）
                onReproject={(appType) => onAssign(entry, appType)}
                onEdit={() => setEditing(entry.id)}
              />
            ))}
          </ul>
        </>
      )}
    </aside>
  );
}
