/**
 * 右栏 Provider Pool（D-14 起的"池自己的视图" · D-15 起用原版的添加 / 编辑整页）。
 *
 * 三条实现纪律值得写在前头：
 *
 * 1. **这一栏的列表与计数与选中的 agent 无关**（DEV-PLAN §11 D-14）。它读的是**全部**接线
 *    （`pool_all_assignments`），不是"当前 agent 那一份"——所以切 agent 时条目与计数一个
 *    像素都不变。**动作**的对象却是当前 agent：指派与收回都一键作用于它（D-16 / D-17），
 *    而且每一行用一个颜色标出它是否已指派给当前 agent（D-21）。中栏那条计数条
 *    （`PoolAssignedView`）仍然是 per-agent 的，它归中栏，不归这里。
 * 2. **添加与编辑用的是原版整页**（D-15）：`AddProviderDialog` / `EditProviderDialog` 本来
 *    就收 `onSubmit`，所以池一个字不改上游，只把提交换成"解成统一语言 → 写池"
 *    （`usePoolEntrySink`）。新建走原版两步（先选厂商模板、再填表），编辑走原版的预填表单。
 * 3. **一切计数与四态都出自 `poolState.derivePoolView`**，组件自己不算数。
 */

import { Suspense, lazy, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import {
  useAssignPoolEntry,
  usePoolAllAssignments,
  usePoolAutoCollect,
  usePoolDecide,
  usePoolDraft,
  usePoolEntries,
  usePoolInventory,
  useUnassignPoolEntry,
} from "@/lib/query/pool";
import type { ApplyOutcome, PoolEntry, PoolWire } from "@/types/pool";
import { PoolEntryGlobalRow } from "./PoolEntryGlobalRow";
import { PoolImportDialog } from "./PoolImportDialog";
import { PoolOutcomeDialog } from "./PoolOutcomeDialog";
import {
  derivePoolView,
  driftedPoolIds,
  type HolderRef,
  type RecentOutcome,
} from "./poolState";
import { usePoolEntrySink } from "./usePoolEntrySink";
import { registerPoolBundle } from "@/i18n/pool";

// 自有 bundle 在模块加载时挂上去：不碰上游 `src/i18n/index.ts`（I-5 零 diff）。
registerPoolBundle();

// 两扇门都懒加载（上游在 `App.tsx` 里也是这么用的）：它们各自带着几千行表单。
const AddProviderDialog = lazy(() =>
  import("@/components/providers/AddProviderDialog").then((m) => ({
    default: m.AddProviderDialog,
  })),
);
const EditProviderDialog = lazy(() =>
  import("@/components/providers/EditProviderDialog").then((m) => ({
    default: m.EditProviderDialog,
  })),
);

/**
 * 新建池条目时可选的三门方言（按 wire 各取一家代表）。
 * D-23 起 19 家都有读取器，但新建表单只借这三家的原版页面；池条目本身与 agent 无关。
 */
const DIALECTS: AppId[] = ["claude", "codex", "gemini"];

/** 这条协议用哪门方言的表单与预设（编辑时定；新建时由下面那颗选择器给）。 */
const DIALECT_FOR_WIRE: Record<PoolWire, AppId> = {
  anthropic: "claude",
  openai_chat: "codex",
  openai_responses: "codex",
  gemini_native: "gemini",
};

export interface PoolRailProps {
  /**
   * 左栏当前选中的 agent。「指派」与「收回」一键作用的就是它（D-16 / D-17），行上那个
   * 已指派 / 未指派的颜色也跟着它变（D-21）——**列表与计数仍然与它无关**（D-14）。
   */
  currentApp: string;
}

export function PoolRail({ currentApp }: PoolRailProps) {
  const { t } = useTranslation();
  const entries = usePoolEntries();
  const assignments = usePoolAllAssignments();

  // 漂移只来自"刚刚发生的写"：读路径今天不返回漂移（见 poolState.ts 的注释）。
  const [recent, setRecent] = useState<RecentOutcome[]>([]);
  // 写失败 / 被拒的理由改用弹窗说（D-24）：不再画在池行下面。
  const [failure, setFailure] = useState<{
    entryName: string;
    appName: string;
    outcome: ApplyOutcome;
  } | null>(null);
  const [adding, setAdding] = useState(false);
  /** 新建时用哪门方言的预设与表单（池与 agent 无关，所以这是池自己的选择，不是"当前 agent"） */
  const [dialect, setDialect] = useState<AppId>("claude");
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  // 计数总览一次写入都没有，所以右栏一挂载就问它，不必等任何前置条件
  const { data: inventory } = usePoolInventory();

  // D-23：每次进入池视图都扫一遍全部 agent 已有的 provider，把没进池的补进来
  // （去重并集；幂等、没事可做时零写入）。启动序列里也跑一次。
  const { mutate: autoCollect } = usePoolAutoCollect();
  useEffect(() => {
    autoCollect();
  }, [autoCollect]);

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
  const sink = usePoolEntrySink();

  const record = (poolId: string, outcome: ApplyOutcome) =>
    setRecent((prev) => [
      ...prev.filter((report) => report.poolId !== poolId),
      { poolId, outcomes: [outcome] },
    ]);

  // 写侧的结果：漂移记进 `recent`；失败 / 被拒弹一扇说明理由的窗口
  // （D-24：理由不画在 provider 行下）。
  const reportOutcome = (entry: PoolEntry, appType: string, outcome: ApplyOutcome) => {
    record(entry.id, outcome);
    if (outcome.state === "failed" || outcome.state === "blocked") {
      setFailure({
        entryName: entry.name,
        appName: APP_DISPLAY_NAME[appType as AppId] ?? appType,
        outcome,
      });
    }
  };

  const onAssign = (entry: PoolEntry, appType: string) =>
    assign.mutate(
      { poolId: entry.id, appType },
      { onSuccess: (outcome) => reportOutcome(entry, appType, outcome) },
    );
  const onUnassign = (entry: PoolEntry, appType: string) =>
    unassign.mutate(
      { poolId: entry.id, appType },
      { onSuccess: (outcome) => reportOutcome(entry, appType, outcome) },
    );

  const pending = assign.isPending || unassign.isPending;

  const editingEntry =
    editing === null
      ? null
      : (entries.data?.find((item) => item.id === editing) ?? null);
  const editingDialect = editingEntry
    ? DIALECT_FOR_WIRE[editingEntry.wire]
    : "claude";
  // 回填只在编辑门开着时问，且每次打开都重新问（`staleTime: 0`）
  const draft = usePoolDraft(editingDialect, editing, editing !== null);

  const stateLine = () => {
    const count = view.counts;
    if (view.state === "attention") {
      // 「没投影出来过」也是要人看一眼的事：算进计数，否则会出现
      // 「有 0 条需要看一眼」配着 attention 状态的自相矛盾。
      const look = new Set([
        ...view.missing.keys(),
        ...view.notProjected.keys(),
      ]).size;
      return t("pool.state.attention", {
        count: look + view.driftedIds.size,
        defaultValue: `${look + view.driftedIds.size} entries need a look`,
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

          它点开的是**原版的添加整页**（D-15）：先选厂商模板、再填表——但提交换成我们的，
          条目落进池、不指派，所以不会出现在中栏。改这之前它开的是上游的 `AddProviderDialog`
          且提交也是上游的，写的是当前 agent 的私有 provider 行。人定的原则是：agent 侧那份
          方言 provider 是在池指派过去的基础信息之上建出来的。 */}
      <div className="flex shrink-0 flex-col gap-1.5">
        <Button
          variant="solid"
          size="regular"
          className="w-full justify-center gap-1"
          data-tour="add-provider"
          onClick={() => setAdding(true)}
        >
          <Plus aria-hidden className="h-4 w-4" />
          {t("provider.addProvider")}
        </Button>
        {/* 原版页面里没有"协议"那一格（它按 appId 走），所以方言在这里选：它决定
            第 1 步给看哪些厂商模板、第 2 步是哪张表单；协议由提交时的解码结果给出。 */}
        <label className="flex items-center gap-1.5 text-xs text-fg-3">
          {t("pool.add.dialect", { defaultValue: "Add with" })}
          <select
            value={dialect}
            onChange={(event) => setDialect(event.target.value as AppId)}
            aria-label={t("pool.add.dialect", { defaultValue: "Add with" })}
            className="rounded-md border border-border bg-transparent px-1.5 py-1 text-xs text-fg-2"
          >
            {DIALECTS.map((appId) => (
              <option key={appId} value={appId}>
                {APP_DISPLAY_NAME[appId] ?? appId}
              </option>
            ))}
          </select>
        </label>
        <p className="text-xs text-fg-4">
          {t("pool.add.landsInPool", {
            defaultValue:
              "Opens the original add page. What you pick and fill in lands in the pool — nothing reaches an agent until you assign it.",
          })}
        </p>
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

      {/* 原版的添加整页（D-15）。`onOpenAuthCenter` 刻意不传：账号登录那几张开出去的是
          授权中心，池装不下 OAuth 凭据；不传时它们会填进表单，保存时被解码拒并说明理由。 */}
      {adding && (
        <Suspense fallback={null}>
          <AddProviderDialog
            open={adding}
            onOpenChange={setAdding}
            appId={dialect}
            onSubmit={(provider) => sink.submitNew(dialect, provider)}
          />
        </Suspense>
      )}

      {/* 原版的编辑整页（D-15）：预填用 `pool_translate` 回填的那份 + 条目自己的图标 /
          备注；`isProxyTakeover` 关掉 live 读取——池不写任何生效文件（I-3），那句
          "改动会写进 ~/.claude/settings.json" 在池模式下是假的。 */}
      {editingEntry && draft.data && (
        <Suspense fallback={null}>
          <EditProviderDialog
            open
            onOpenChange={(next) => !next && setEditing(null)}
            appId={editingDialect}
            provider={
              {
                id: editingEntry.id,
                name: draft.data.name,
                settingsConfig: draft.data.settingsConfig as Record<
                  string,
                  unknown
                >,
                websiteUrl: editingEntry.websiteUrl ?? undefined,
                notes: editingEntry.notes ?? undefined,
                icon: editingEntry.icon ?? undefined,
                iconColor: editingEntry.iconColor ?? undefined,
                category:
                  (editingEntry.category as Provider["category"]) ?? undefined,
              } satisfies Provider
            }
            isProxyTakeover
            onSubmit={({ provider }) =>
              sink.submitEdit(editingEntry.id, editingDialect, provider)
            }
          />
        </Suspense>
      )}

      {/* 回填失败（这条在这门方言里表达不出来）时**不开一扇空的门**，把理由说出来。 */}
      {editingEntry && draft.isError && (
        <p className="text-xs text-danger-text" data-testid="pool-draft-failed">
          {t("pool.form.draftFailed", {
            detail: draft.error.message,
            defaultValue: `This entry cannot be expressed in the form's dialect, so there is nothing to edit here: ${draft.error.message}`,
          })}
        </p>
      )}

      <PoolImportDialog
        open={importing}
        onOpenChange={setImporting}
        onAdopted={() => {
          void entries.refetch();
        }}
      />

      <PoolOutcomeDialog
        open={failure !== null}
        onOpenChange={(next) => {
          if (!next) setFailure(null);
        }}
        entryName={failure?.entryName}
        appName={failure?.appName}
        outcome={failure?.outcome ?? null}
      />

      {view.state !== "empty" && entries.data && entries.data.length > 0 && (
        <>
          <p className="text-xs text-fg-3">{stateLine()}</p>
          <ul className="flex flex-col gap-1.5">
            {entries.data.map((entry) => (
              <PoolRailRow
                key={entry.id}
                entry={entry}
                currentApp={currentApp}
                holders={view.holders.get(entry.id) ?? []}
                missing={view.missing.get(entry.id) ?? []}
                notProjected={view.notProjected.get(entry.id) ?? []}
                drifted={view.driftedIds.has(entry.id)}
                pending={pending}
                onAssign={() => onAssign(entry, currentApp)}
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

/**
 * 一行 = 一次判定查询（当前 agent 能不能接这条的协议）。
 *
 * `usePoolDecide` 的 key 是 `(appType, wire)`，所以十条同协议的条目只会打一次
 * `pool_decide`；判定是纯函数，缓存到永远。
 */
function PoolRailRow({
  entry,
  currentApp,
  ...rest
}: {
  entry: PoolEntry;
  currentApp: string;
  holders: HolderRef[];
  missing: string[];
  notProjected: string[];
  drifted: boolean;
  pending: boolean;
  onAssign: () => void;
  onUnassign: (appId: string) => void;
  onReproject: (appId: string) => void;
  onEdit: () => void;
}) {
  const { data: decision } = usePoolDecide(currentApp, entry.wire);
  return (
    <PoolEntryGlobalRow
      entry={entry}
      assignTarget={{
        appId: currentApp,
        name: APP_DISPLAY_NAME[currentApp as AppId] ?? currentApp,
      }}
      decision={decision}
      {...rest}
    />
  );
}
