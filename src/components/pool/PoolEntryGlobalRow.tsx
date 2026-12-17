/**
 * 池自己的视图里的一行（D-14）。
 *
 * 与 `PoolEntryRow`（中栏那条"这个 agent 与池的关系"）是两回事，别混用：这一行**不随
 * 选中的 agent 变**，它画的是"这条池条目此刻被谁拿着"。
 *
 * 三条纪律从 `PoolEntryRow` 继承过来，只改一条：
 * 1. **收回永远不画成垃圾桶**（FR-6 / I-7）：收回是"解除接线，凭据留在池里"。
 * 2. **能不能指派由后端说**：菜单里每一家能不能点、点不动时显示什么理由，都来自
 *    `pool_decide`（I-8 判定表只有一份），组件自己不看协议。
 * 3. **动作槽恒定**在这里改成"两颗显式的菜单"：指派要选 agent、收回也要选 agent——
 *    因为行本身不再属于任何一个 agent，没有"当前 agent"可以隐含（FR-12 那条
 *    "⊕/⊖ 一键翻转"的纪律随"池与 agent 解耦"一起作废，理由写在 DEV-PLAN §11 D-14）。
 */

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Minus, Pencil, Plus, TriangleAlert } from "lucide-react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import { usePoolDecisions } from "@/lib/query/pool";
import type { PoolEntry, PoolWire } from "@/types/pool";
import type { HolderRef } from "./poolState";

/** 全部 agent（从上游那张显示名表里取，不另抄一份清单——抄一份就会漂）。 */
const APP_IDS = Object.keys(APP_DISPLAY_NAME) as AppId[];

const appName = (appId: string) => APP_DISPLAY_NAME[appId as AppId] ?? appId;

export interface PoolEntryGlobalRowProps {
  entry: PoolEntry;
  holders: HolderRef[];
  /** 副本已被上游删掉的持有者（T-70，逐 agent 的事实） */
  missing: string[];
  /** 最近一次写有 agent 被跳过（手改过的那份没被覆盖） */
  drifted: boolean;
  pending?: boolean;
  onAssign: (appId: string) => void;
  onUnassign: (appId: string) => void;
  /** 重新投影 = 对那个 agent 再 `pool_assign` 一次（幂等） */
  onReproject: (appId: string) => void;
  onEdit: () => void;
}

export function PoolEntryGlobalRow({
  entry,
  holders,
  missing,
  drifted,
  pending = false,
  onAssign,
  onUnassign,
  onReproject,
  onEdit,
}: PoolEntryGlobalRowProps) {
  const { t } = useTranslation();
  return (
    <li
      className="flex flex-col gap-1.5 rounded-lg border border-border px-2.5 py-2"
      data-pool-entry-id={entry.id}
      data-holders={holders.length}
      data-drifted={drifted ? "true" : "false"}
    >
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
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
            {holders.length === 0 ? (
              <span data-holders="none">
                {t("pool.row.noHolders", {
                  defaultValue: "no agent holds this yet",
                })}
              </span>
            ) : (
              holders.map((holder) => (
                <span
                  key={holder.appId}
                  data-holder={holder.appId}
                  data-holder-enabled={holder.enabled ? "true" : "false"}
                  className={
                    holder.enabled
                      ? "rounded bg-subtle px-1 py-px text-fg-2"
                      : "rounded bg-subtle px-1 py-px text-fg-4 line-through"
                  }
                >
                  {appName(holder.appId)}
                </span>
              ))
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <AssignMenu
            wire={entry.wire}
            holderIds={holders
              .filter((holder) => holder.enabled)
              .map((h) => h.appId)}
            pending={pending}
            onPick={onAssign}
          />
          <UnassignMenu
            holders={holders}
            pending={pending}
            onPick={onUnassign}
          />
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

      {drifted && (
        <p className="text-xs text-fg-3">{t("pool.drift.pending")}</p>
      )}
    </li>
  );
}

/** 「指派给 ▾」：列出还没持有这条的 agent；点不动的那些**带着理由**留着，不藏掉。 */
function AssignMenu({
  wire,
  holderIds,
  pending,
  onPick,
}: {
  wire: PoolWire;
  holderIds: string[];
  pending: boolean;
  onPick: (appId: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const candidates = APP_IDS.filter((appId) => !holderIds.includes(appId));
  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          disabled={pending}
          aria-label={t("pool.row.assignTo", { defaultValue: "Assign to…" })}
          className="inline-flex h-7 items-center gap-1 rounded-md border border-border px-2 text-xs text-fg-2 hover:bg-subtle disabled:opacity-40"
        >
          <Plus aria-hidden className="size-3.5" />
          {t("pool.row.assign", { defaultValue: "Assign" })}
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="max-h-80 w-64 overflow-y-auto"
      >
        <DropdownMenuLabel>
          {t("pool.row.assignTo", { defaultValue: "Assign to…" })}
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        {/* 内容只在菜单开着时挂载（Radix 关着时不渲染），所以那 N 条判定也只在
            这时候才发——见 `usePoolDecisions` 的注释。 */}
        {open && (
          <AssignCandidates
            wire={wire}
            candidates={candidates}
            pending={pending}
            onPick={(appId) => {
              setOpen(false);
              onPick(appId);
            }}
          />
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function AssignCandidates({
  wire,
  candidates,
  pending,
  onPick,
}: {
  wire: PoolWire;
  candidates: string[];
  pending: boolean;
  onPick: (appId: string) => void;
}) {
  const { t } = useTranslation();
  const decisions = usePoolDecisions(candidates, wire, true);
  if (candidates.length === 0) {
    return (
      <p className="px-2 py-1.5 text-xs text-fg-3">
        {t("pool.row.noCandidates", {
          defaultValue: "Every agent already holds this entry",
        })}
      </p>
    );
  }
  return (
    <>
      {candidates.map((appId, index) => {
        const decision = decisions[index]?.data;
        const can = decision?.canAssign === true;
        const reason = decision?.reasonCode
          ? t(`pool.reason.${decision.reasonCode}`, {
              defaultValue: decision.reasonCode,
            })
          : null;
        return (
          <DropdownMenuItem
            key={appId}
            disabled={pending || !can}
            onSelect={() => onPick(appId)}
            className="flex flex-col items-start gap-0.5"
          >
            <span>{appName(appId)}</span>
            <span className="text-[11px] text-fg-4">
              {/* 判定没回来之前不写"多半能用"：先显示在读 */}
              {decision
                ? (reason ?? t("pool.via.direct"))
                : t("common.loading")}
            </span>
          </DropdownMenuItem>
        );
      })}
    </>
  );
}

/** 「收回 ▾」：只列**真的持有**的 agent（`enabled = false` 的已经不在用了）。 */
function UnassignMenu({
  holders,
  pending,
  onPick,
}: {
  holders: HolderRef[];
  pending: boolean;
  onPick: (appId: string) => void;
}) {
  const { t } = useTranslation();
  const enabled = holders.filter((holder) => holder.enabled);
  if (enabled.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          disabled={pending}
          aria-label={t("pool.row.unassignFrom", {
            defaultValue: "Unassign from…",
          })}
          className="inline-flex h-7 items-center gap-1 rounded-md border border-border px-2 text-xs text-fg-2 hover:bg-subtle disabled:opacity-40"
        >
          <Minus aria-hidden className="size-3.5" />
          {t("pool.row.unassign", { defaultValue: "Unassign" })}
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        <DropdownMenuLabel>
          {t("pool.row.unassignFrom", { defaultValue: "Unassign from…" })}
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        {enabled.map((holder) => (
          <DropdownMenuItem
            key={holder.appId}
            disabled={pending}
            onSelect={() => onPick(holder.appId)}
          >
            {appName(holder.appId)}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
