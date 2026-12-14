/**
 * 中栏的包层：计数条 + 补集灰显区（T-35，DEV-PLAN §4.6）。
 *
 * 上游 `ProviderList.tsx` 渲染的**本来就是该 agent 的 providers**，投影落地后它天然
 * 就是"指派给这个 agent 的那几条"——所以中栏不改一行，只从外面包这一层
 * （`App.tsx` 的受控触点 2）。补集行由我们自绘，因此**只承载"指派"这一个动作**：
 * 配额页脚、故障转移徽标那些都在真卡片上，由上游自己维护，我们复制一份就会漂一份。
 *
 * kill switch 关闭时直接返回 children，不插入任何 DOM（NFR-4 / AC-10.1）——
 * 这条不是性能选择，是验收条件：功能没开的时候界面必须和上游一模一样。
 */

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";
import {
  useAssignPoolEntry,
  usePoolDecide,
  usePoolEntries,
  usePoolProvidersForApp,
  usePoolStatus,
} from "@/lib/query/pool";
import type { PoolEntry } from "@/types/pool";
import { PoolEntryRow } from "./PoolEntryRow";
import { deriveRailView } from "./poolState";
import { registerPoolBundle } from "@/i18n/pool";

registerPoolBundle();

export interface PoolAssignedViewProps {
  appType: string;
  appName?: string;
  children: ReactNode;
}

export function PoolAssignedView({
  appType,
  appName,
  children,
}: PoolAssignedViewProps) {
  const { t } = useTranslation();
  const { data: status } = usePoolStatus();
  const enabled = status?.enabled ?? false;
  const entries = usePoolEntries(enabled);
  const forApp = usePoolProvidersForApp(appType, enabled);
  const assign = useAssignPoolEntry();
  const [showComplement, setShowComplement] = useState(false);
  const label = appName ?? appType;

  const view = useMemo(
    () =>
      deriveRailView({
        enabled,
        entries: entries.data ?? [],
        assignments: forApp.data ?? [],
      }),
    [enabled, entries.data, forApp.data],
  );

  // 关闭时零插入 DOM：这一层不能给界面留下任何可测量的痕迹
  if (!enabled) return <>{children}</>;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div
        className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-border px-6 py-1.5 text-xs text-fg-3"
        data-pool-count-strip
      >
        <span>
          {t("pool.assignedView.title", {
            assigned: view.counts.assigned,
            pooled: view.counts.pooled,
            app: label,
          })}
        </span>
        {view.counts.notAssigned > 0 && (
          <button
            type="button"
            className="text-fg-2 underline decoration-fg-3 decoration-dotted underline-offset-2"
            onClick={() => setShowComplement((prev) => !prev)}
          >
            {showComplement
              ? t("pool.assignedView.hideNotAssigned")
              : t("pool.assignedView.showNotAssigned", {
                  count: view.counts.notAssigned,
                })}
          </button>
        )}
      </div>

      {children}

      {showComplement && view.complement.length > 0 && (
        <ul className="flex flex-col gap-1.5 px-6 pb-6" data-pool-complement>
          {view.complement.map((entry) => (
            <ComplementRow
              key={entry.id}
              entry={entry}
              appType={appType}
              appName={label}
              pending={assign.isPending}
              onAssign={() => assign.mutate({ poolId: entry.id, appType })}
            />
          ))}
        </ul>
      )}
    </div>
  );
}

/**
 * 补集里的一行。判定查询放在这一层，是为了让 `PoolEntryRow` 保持成不用 hooks 的
 * 纯渲染件（右栏与中栏共用它，`usePoolDecide` 的 key 是 `(appType, wire)`，
 * 同协议的行只会打一次 `pool_decide`）。
 */
function ComplementRow({
  entry,
  appType,
  appName,
  pending,
  onAssign,
}: {
  entry: PoolEntry;
  appType: string;
  appName: string;
  pending: boolean;
  onAssign: () => void;
}) {
  const { t } = useTranslation();
  const { data: decision } = usePoolDecide(appType, entry.wire);
  return (
    <PoolEntryRow
      entry={entry}
      assigned={false}
      decision={decision}
      drifted={false}
      pending={pending}
      slotLabels={{
        assign: t("pool.assignedView.assignAction", { app: appName }),
        unassign: t("pool.assignedView.keptInPool"),
      }}
      onToggle={onAssign}
    />
  );
}
