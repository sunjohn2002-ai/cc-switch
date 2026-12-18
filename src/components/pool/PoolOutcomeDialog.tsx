/**
 * 一次写命令没成（`failed` / `blocked`）时把理由**弹窗**说清楚（D-24）。
 *
 * 之前那句话画在池行下面（`data-outcome`），把一行挤高、还像常驻说明。
 * 人明确要求：不要显示在 provider 下方，必须要显示的话改成弹窗。
 *
 * 理由码到句子仍然走 `pool.reason.<code>`（I-8：判定与文案不在组件里重抄）。
 */

import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import type { ApplyOutcome } from "@/types/pool";

export interface PoolOutcomeDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 失败的那条池条目的名字（只做上下文提示） */
  entryName?: string;
  /** 动作对象（左栏当前 agent）的名字 */
  appName?: string;
  outcome: ApplyOutcome | null;
}

export function PoolOutcomeDialog({
  open,
  onOpenChange,
  entryName,
  appName,
  outcome,
}: PoolOutcomeDialogProps) {
  const { t } = useTranslation();
  const reason = outcome?.reason
    ? t(`pool.reason.${outcome.reason}`, {
        defaultValue: outcome.detail ?? outcome.reason,
      })
    : (outcome?.detail ?? "");
  const context = [entryName, appName].filter(Boolean).join(" · ");

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <AlertTriangle aria-hidden className="size-4 shrink-0 text-danger-text" />
            {t("pool.alert.title", { defaultValue: "Action not completed" })}
          </DialogTitle>
          {context && (
            <p className="text-xs text-fg-3" data-pool-alert-context="">
              {context}
            </p>
          )}
          <DialogDescription className="whitespace-pre-wrap">
            {reason}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            {t("pool.alert.close", { defaultValue: "Close" })}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
