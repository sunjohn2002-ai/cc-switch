/**
 * 中栏的包层：计数条 + 补集灰显区（T-35，DEV-PLAN §4.6）。
 *
 * 上游 `ProviderList.tsx` 渲染的**本来就是该 agent 的 providers**，投影落地后它天然
 * 就是"指派给这个 agent 的那几条"——所以中栏不改一行，只从外面包这一层
 * （`App.tsx` 的受控触点 2）。补集行由我们自绘，因此**只承载"指派"这一个动作**：
 * 配额页脚、故障转移徽标那些都在真卡片上，由上游自己维护，我们复制一份就会漂一份。
 *
 * 这一层现在**永远**插进去：池没有"关着"的样子可画了（DEV-PLAN §11 D-9）。原先它挡在
 * 一句 `if (!enabled) return <>{children}</>` 后面——那是 AC-10.1"没开就等于没部署"的前半。
 */

import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";
import {
  useAssignPoolEntry,
  usePoolDecide,
  usePoolEntries,
  usePoolProvidersForApp,
} from "@/lib/query/pool";
import { appHas } from "@/config/appSpecs";
import { cn } from "@/lib/utils";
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
  const entries = usePoolEntries();
  const forApp = usePoolProvidersForApp(appType);
  const assign = useAssignPoolEntry();
  const [showComplement, setShowComplement] = useState(false);
  const label = appName ?? appType;
  // D-25：累加式应用的原版列表在卡片上方画「已添加 · N / 可添加 · N」两条分组标题；
  // 池接管后这两条既不算数也不好看（人明确要求去掉），但 ProviderList 是上游文件
  // （受控触点用满，不改它）——所以在我们这层包壳上用 CSS 把分组标题藏掉：
  // `div:has(>h2)` 只命中 `renderSectionTitle` 那一个容器（ProviderList 里只有它直接含 h2），
  // `section > div.pt-1` 是分组标题外面那圈留白。搜索框所在那一行不动。
  const hideAdditiveHeadings = appHas(appType, "additive");

  const view = useMemo(
    () =>
      deriveRailView({
        entries: entries.data ?? [],
        assignments: forApp.data ?? [],
      }),
    [entries.data, forApp.data],
  );

  return (
    <div
      className={cn(
        "flex min-h-0 flex-1 flex-col",
        hideAdditiveHeadings &&
          // 分组标题容器、分组标题外圈留白都藏掉；标题抬到首行那把只剩空壳的
          // 行（`min-h-8`，里面没有输入框时）也藏掉——不然中栏上方白掉一大块（D-27）。
          // 搜索打开时行里有 input，`:not(:has(input))` 不命中，搜索框照常出现。
          "[&_div:has(>h2)]:hidden [&_section>div.pt-1]:hidden [&_div.min-h-8:not(:has(input))]:hidden",
      )}
      data-pool-assigned-view={appType}
      data-hide-additive-headings={hideAdditiveHeadings ? "true" : "false"}
    >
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
