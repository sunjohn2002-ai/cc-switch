/**
 * 右栏里的一条池条目（DEV-PLAN §4.6 的"行 anatomy"）。
 *
 * 三条来自设计稿的纪律，写在这里而不是散在 JSX 里：
 *
 * 1. **动作槽位置恒定、语义翻转**（FR-12）：行右端永远只有一枚按钮，未指派是
 *    `+`（点一下即指派，无对话框），已指派是 `−`（点一下即收回）。位置从不移动，
 *    所以"收回看得见、指派找不到"那个 v0.1 的失误不会重来。图标用 lucide 的
 *    SVG，不用 Unicode 符号——§4.6 实测过本机 Segoe UI 缺字形。
 * 2. **收回永远不画成垃圾桶**（FR-6 / I-7）：语义是"解除接线，凭据留在池里"。
 * 3. **能不能指派由后端说**：徽章与"点不动"的理由码都来自 `pool_decide`，
 *    组件自己不判断协议（I-8 判定表只有一份）。
 */

import { useTranslation } from "react-i18next";
import { Minus, Plus, TriangleAlert } from "lucide-react";
import { HoverTip } from "@/components/ui/hover-tip";
import type { DecisionView, PoolEntry } from "@/types/pool";

export interface PoolEntryRowProps {
  entry: PoolEntry;
  /** 当前 agent 是否已持有这条（决定动作槽是 `+` 还是 `−`） */
  assigned: boolean;
  /** 能不能指派给当前 agent；读路径未回来时是 `undefined`，此时动作槽不亮 */
  decision?: DecisionView;
  /**
   * 动作槽两态的文案，由外层给（右栏带 agent 名："指派给 Codex"）。
   * 不带时用通用文案——**这里不放假数字**：持有者名单要一次 `pool_entry_holders`
   * 查询，等删除确认框（T-37）一起接，宁可不显示也不写"1 agents"这种凑数的东西。
   */
  slotLabels?: { assign: string; unassign: string };
  /** 最近一次保存后这个条目上有 agent 被跳过（漂移） */
  drifted: boolean;
  onToggle: () => void;
  /** 写侧进行中：动作槽禁用，避免连点产生两次扇出 */
  pending?: boolean;
}

export function PoolEntryRow({
  entry,
  assigned,
  decision,
  slotLabels,
  drifted,
  onToggle,
  pending = false,
}: PoolEntryRowProps) {
  const { t } = useTranslation();
  const canAssign = decision?.canAssign ?? false;
  const blocked = !assigned && decision !== undefined && !canAssign;

  // 动作槽永远存在（位置恒定），只是不 always 可点：非法目标要**显示理由**而不是
  // 消失——§4.6："不可指派项保留可见并附理由，不折叠成'将成功'"。
  const slotLabel = assigned
    ? (slotLabels?.unassign ??
      t("pool.unassignGeneric", {
        defaultValue: "Unassign — credential kept in pool",
      }))
    : (slotLabels?.assign ??
      t("pool.assignGeneric", { defaultValue: "Assign to this agent" }));
  const blockReason = decision?.reasonCode
    ? t(`pool.reason.${decision.reasonCode}`, {
        defaultValue: decision.reasonCode,
      })
    : null;

  return (
    <li
      className="flex items-center gap-2 rounded-lg border border-border px-2.5 py-2"
      data-pool-entry-id={entry.id}
      data-assigned={assigned ? "true" : "false"}
      data-drifted={drifted ? "true" : "false"}
    >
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
        <div className="mt-0.5 flex items-center gap-1.5 text-xs text-fg-3">
          {/* 协议串直接显示：它是用户自己填的那个值，翻译只会让它对不上后端 */}
          <span className="rounded bg-subtle px-1 py-px">{entry.wire}</span>
          {decision && (
            <span>
              {decision.reasonCode
                ? t(`pool.reason.${decision.reasonCode}`, {
                    defaultValue: decision.reasonCode,
                  })
                : t("pool.via.direct")}
            </span>
          )}
        </div>
        {drifted && (
          <p className="mt-1 text-xs text-fg-3">{t("pool.drift.pending")}</p>
        )}
      </div>

      <HoverTip
        content={blocked ? (blockReason ?? slotLabel) : slotLabel}
        side="left"
      >
        <button
          type="button"
          // 没有理由码 ≠ 可以点：判定还没回来时保持禁用，不做"多半能用"的假设
          disabled={blocked || !decision || pending}
          onClick={onToggle}
          aria-label={slotLabel}
          aria-pressed={assigned}
          className="inline-flex size-7 shrink-0 items-center justify-center rounded-md border border-border text-fg-2 hover:bg-subtle disabled:opacity-40"
        >
          {assigned ? (
            <Minus aria-hidden className="size-4" />
          ) : (
            <Plus aria-hidden className="size-4" />
          )}
        </button>
      </HoverTip>
    </li>
  );
}
