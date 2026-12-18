/**
 * 池自己的视图里的一行（D-14）。
 *
 * 与 `PoolEntryRow`（中栏那条"这个 agent 与池的关系"）是两回事，别混用：这一行画的是
 * 一条池条目本身，**不列出**它被哪几个 agent 持有（D-21）——只有左栏当前选中的那个
 * agent 与它的关系用一个颜色说出来（已指派 = 绿色边框/底色 + 圆点，未指派 = 灰色圆点）。
 *
 * 三条纪律：
 * 1. **收回永远不画成垃圾桶**（FR-6 / I-7）：收回是"解除接线，凭据留在池里"。
 * 2. **能不能指派由后端说**：按钮点不点得动、点不动时显示什么理由，都来自 `pool_decide`
 *    （I-8 判定表只有一份），组件自己不看协议。判定没回来之前**保持禁用**，不做
 *    "多半能用，先点了再说"的假设。
 * 3. **「指派」与「收回」都作用于左栏当前选中的那个 agent**（D-16 / D-17）：两样都是一键，
 *    不弹选择列表。「我在看这家 agent，给它挂上/摘下这条」——对象就是当前这家，多一次
 *    选择是多余的。当前 agent 是否持有由颜色（`data-assigned-to-current`）表示，切换
 *    agent 时它跟着变。
 */

import { useTranslation } from "react-i18next";
import { Minus, Pencil, Plus, TriangleAlert } from "lucide-react";
import { HoverTip } from "@/components/ui/hover-tip";
import { ProviderIconBox } from "@/components/ProviderIconBox";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { cn } from "@/lib/utils";
import type { AppId } from "@/lib/api/types";
import type { DecisionView, PoolEntry } from "@/types/pool";
import type { HolderRef } from "./poolState";

const appName = (appId: string) => APP_DISPLAY_NAME[appId as AppId] ?? appId;

export interface PoolEntryGlobalRowProps {
  entry: PoolEntry;
  holders: HolderRef[];
  /** 副本已被上游删掉的持有者（T-70，逐 agent 的事实） */
  missing: string[];
  /**
   * **从来没投影出来过**的持有者（逐 agent 的事实）。
   *
   * 与 `missing` 是两件事：那边是"投影出来过、后来那一行没了"，这边是"一次都没
   * 成功过"。说"被删掉了"在这里是撒谎——没有东西被删过。
   */
  notProjected: string[];
  /** 最近一次写有 agent 被跳过（手改过的那份没被覆盖） */
  drifted: boolean;
  /** 「指派」的对象 = 左栏当前选中的 agent（D-16：一键，不弹列表） */
  assignTarget: { appId: string; name: string };
  /** 当前 agent 能不能接这条（`pool_decide`）；没回来时是 `undefined` */
  decision?: DecisionView;
  pending?: boolean;
  onAssign: () => void;
  onUnassign: (appId: string) => void;
  /** 重新投影 = 对那个 agent 再 `pool_assign` 一次（幂等） */
  onReproject: (appId: string) => void;
  onEdit: () => void;
}

export function PoolEntryGlobalRow({
  entry,
  holders,
  missing,
  notProjected,
  drifted,
  assignTarget,
  decision,
  pending = false,
  onAssign,
  onUnassign,
  onReproject,
  onEdit,
}: PoolEntryGlobalRowProps) {
  const { t } = useTranslation();

  const heldByTarget = holders.some(
    (holder) => holder.enabled && holder.appId === assignTarget.appId,
  );
  const canAssign = decision?.canAssign === true;
  const blockedReason = decision?.reasonCode
    ? t(`pool.reason.${decision.reasonCode}`, {
        defaultValue: decision.reasonCode,
      })
    : null;
  const assignLabel = t("pool.row.assignToCurrent", {
    app: assignTarget.name,
    defaultValue: `Assign to ${assignTarget.name}`,
  });
  const assignTip = heldByTarget
    ? t("pool.row.alreadyHeld", {
        app: assignTarget.name,
        defaultValue: `${assignTarget.name} already holds this entry`,
      })
    : (blockedReason ?? assignLabel);
  const unassignLabel = t("pool.row.unassignFromCurrent", {
    app: assignTarget.name,
    defaultValue: `Unassign from ${assignTarget.name}`,
  });
  const unassignTip = heldByTarget
    ? unassignLabel
    : t("pool.row.notHeld", {
        app: assignTarget.name,
        defaultValue: `${assignTarget.name} does not hold this entry`,
      });
  const assignedStatus = heldByTarget
    ? t("pool.row.assignedToCurrent", {
        app: assignTarget.name,
        defaultValue: `Assigned to ${assignTarget.name}`,
      })
    : t("pool.row.notAssignedToCurrent", {
        app: assignTarget.name,
        defaultValue: `Not assigned to ${assignTarget.name}`,
      });

  return (
    <li
      className={cn(
        "flex flex-col gap-1.5 rounded-lg border px-2.5 py-2 transition-colors",
        heldByTarget
          ? "border-success/50 bg-success-soft/60"
          : "border-border",
      )}
      data-pool-entry-id={entry.id}
      data-holders={holders.length}
      data-drifted={drifted ? "true" : "false"}
      data-assigned-to-current={heldByTarget ? "true" : "false"}
    >
      <div className="flex items-start gap-2">
        <ProviderIconBox
          icon={entry.icon ?? undefined}
          name={entry.name}
          color={entry.iconColor ?? undefined}
          className="bg-transparent text-fg-1"
          fallbackClassName="bg-transparent text-fg-2"
        />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <span
              aria-hidden
              data-assigned-dot=""
              className={cn(
                "size-2 shrink-0 rounded-full transition-colors",
                heldByTarget ? "bg-success" : "bg-fg-4/40",
              )}
            />
            <span className="sr-only" data-assigned-status="">
              {assignedStatus}
            </span>
            <span className="truncate text-sm font-medium text-fg-1">
              {entry.name}
            </span>
            {drifted && (
              <HoverTip content={t("pool.drift.tooltip")}>
                <TriangleAlert
                  aria-hidden
                  className="size-3.5 shrink-0 text-warning"
                />
              </HoverTip>
            )}
          </div>
          <div className="mt-0.5 flex flex-wrap items-center gap-1 text-xs text-fg-3">
            {/* 协议串直接显示：它是用户自己填的那个值，翻译只会让它对不上后端 */}
            <span className="rounded bg-subtle px-1 py-px">{entry.wire}</span>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          {/* 一键指派给左栏当前选中的 agent（D-16）。点不动时把理由写在提示里，
              不把按钮藏掉——"不可指派项保留可见并附理由"。 */}
          <HoverTip content={assignTip} side="left">
            <button
              type="button"
              onClick={onAssign}
              disabled={pending || heldByTarget || !canAssign}
              aria-label={
                heldByTarget || blockedReason
                  ? `${assignLabel} — ${assignTip}`
                  : assignLabel
              }
              className="inline-flex h-7 items-center gap-1 rounded-md border border-border px-2 text-xs text-fg-2 hover:bg-subtle disabled:opacity-40"
            >
              <Plus aria-hidden className="size-3.5" />
              {t("pool.row.assign", { defaultValue: "Assign" })}
            </button>
          </HoverTip>
          {/* 一键收回：对象同样是左栏当前选中的 agent（D-17）。没持有时点不动，
              理由写在提示里；持有者徽标仍然逐家列着，不因为不弹列表就少了信息。 */}
          <HoverTip content={unassignTip} side="left">
            <button
              type="button"
              onClick={() => onUnassign(assignTarget.appId)}
              disabled={pending || !heldByTarget}
              aria-label={
                heldByTarget
                  ? unassignLabel
                  : `${unassignLabel} — ${unassignTip}`
              }
              className="inline-flex h-7 items-center gap-1 rounded-md border border-border px-2 text-xs text-fg-2 hover:bg-subtle disabled:opacity-40"
            >
              <Minus aria-hidden className="size-3.5" />
              {t("pool.row.unassign", { defaultValue: "Unassign" })}
            </button>
          </HoverTip>
          <HoverTip
            content={t("pool.row.edit", { defaultValue: "Edit pool entry" })}
            side="left"
          >
            <button
              type="button"
              onClick={onEdit}
              aria-label={t("pool.row.edit", {
                defaultValue: "Edit pool entry",
              })}
              className="inline-flex size-7 shrink-0 items-center justify-center rounded-md border border-border text-fg-2 hover:bg-subtle"
            >
              <Pencil aria-hidden className="size-3.5" />
            </button>
          </HoverTip>
        </div>
      </div>

      {/* 接线在、那份副本没了：不说这句，那颗持有者徽标就是在撒谎（T-70）。
          重投影是一次写，所以要人点，不自动补——自动补等于替用户决定要这一行。 */}
      {missing.map((appId) => (
        <p
          key={appId}
          className="flex flex-wrap items-center gap-1.5 text-xs text-danger-text"
          data-missing-copy={appId}
        >
          <span>
            {t("pool.row.missingCopy", {
              app: appName(appId),
              defaultValue: `${appName(appId)}'s copy was deleted`,
            })}
          </span>
          <button
            type="button"
            className="underline underline-offset-4 hover:text-fg-1"
            onClick={() => onReproject(appId)}
            disabled={pending}
          >
            {t("pool.row.reproject", { defaultValue: "Re-project" })}
          </button>
        </p>
      ))}

      {/* 从来没投影出来过：这里**不能说**"被删掉了"——没有东西被删过。
          能补就补（重新投影 = 再指派一次，幂等）；补不了的那一句在理由码里。 */}
      {notProjected.map((appId) => (
        <p
          key={appId}
          className="flex flex-wrap items-center gap-1.5 text-xs text-fg-3"
          data-not-projected={appId}
        >
          <span>
            {t("pool.row.notProjectedCopy", {
              app: appName(appId),
              defaultValue: `${appName(appId)}'s copy was never projected`,
            })}
          </span>
          <button
            type="button"
            className="underline underline-offset-4 hover:text-fg-1"
            onClick={() => onReproject(appId)}
            disabled={pending}
          >
            {t("pool.row.reproject", { defaultValue: "Re-project" })}
          </button>
        </p>
      ))}

    </li>
  );
}
