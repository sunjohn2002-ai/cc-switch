/**
 * 存量收拢预览（T-45 / T-63，DEV-PLAN §4.11 · §4.13）。
 *
 * 四条界面纪律，每条都对着一条验收：
 *
 * 1. **默认一条都不勾**（FR-8 / AC-8.1）。"帮你全选上"在这里是坏事：收拢完的东西
 *    会出现在池里，用户会以为是自己一条条建的。
 * 2. **同地址不同 Key 的组必须人先选一条**（AC-18.2）。没选出来就不许提交——
 *    last-write-wins 会把一家供应商悄悄换成另一把 Key，而且没人知道是哪把。
 * 3. **界面只认 `sourceKey`**。列表里根本没有明文凭据（`keyMask` / `keyHash` 而已），
 *    提交也只回 `sourceKey`，凭据由后端回库里再读一次（A-5）。
 * 4. **读不出来的行照单列出来**，带理由码（I-8：判定表在 Rust 里，界面只翻译理由码）。
 *    "为什么那三家没进候选"必须有一句话的答案，而不是让人猜我们漏了。
 */

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Check } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { useAdoptPoolProviders, usePoolScan } from "@/lib/query/pool";
import {
  selectedSourceKeys,
  unresolvedConflicts,
  type PoolAdoptReport,
  type PoolCandidate,
  type PoolCandidateGroup,
} from "@/types/pool";

export interface PoolImportDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 收拢成功后回调（右栏据此刷新条目列表并关掉首次运行那张卡） */
  onAdopted?: (report: PoolAdoptReport) => void;
}

export function PoolImportDialog({
  open,
  onOpenChange,
  onAdopted,
}: PoolImportDialogProps) {
  const { t } = useTranslation();
  const scan = usePoolScan(open);
  const adopt = useAdoptPoolProviders();
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [done, setDone] = useState<PoolAdoptReport | null>(null);

  // 每次打开都从"一条都没勾"开始：勾选是一次决定，不是偏好
  useEffect(() => {
    if (open) {
      setChosen(new Set());
      setDone(null);
    }
  }, [open]);

  const groups = scan.data?.groups ?? [];
  const skipped = scan.data?.skipped ?? [];
  const conflicts = useMemo(
    () => unresolvedConflicts(groups, chosen),
    [groups, chosen],
  );
  const picked = useMemo(
    () => selectedSourceKeys(groups, chosen),
    [groups, chosen],
  );
  // 已经收拢过的不算"待办"：勾不了，也不计入按钮上的数字
  const pending = picked.filter(
    (key) =>
      !groups
        .flatMap((group) => group.candidates)
        .find((candidate) => candidate.sourceKey === key)?.alreadyAdopted,
  );

  const toggle = (candidate: PoolCandidate, group: PoolCandidateGroup) => {
    if (candidate.alreadyAdopted) return;
    setChosen((prev) => {
      const next = new Set(prev);
      // 冲突组里是单选：选了这把就放下那把，避免出现"两条都要"这种没收拢过的形状
      if (group.keyConflict) {
        if (next.has(candidate.sourceKey) && next.size === 1) {
          next.delete(candidate.sourceKey);
        } else {
          next.clear();
          next.add(candidate.sourceKey);
        }
        return next;
      }
      if (next.has(candidate.sourceKey)) next.delete(candidate.sourceKey);
      else next.add(candidate.sourceKey);
      return next;
    });
  };

  const submit = () => {
    adopt.mutate(pending, {
      onSuccess: (report) => {
        setDone(report);
        onAdopted?.(report);
      },
    });
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg" zIndex="base">
        <DialogHeader className="space-y-2 border-b-0 bg-transparent pb-0">
          <DialogTitle className="text-lg font-semibold">
            {t("pool.import.title", {
              defaultValue: "Consolidate providers CC Switch already has",
            })}
          </DialogTitle>
          <DialogDescription className="text-sm leading-relaxed">
            {t("pool.import.intro", {
              defaultValue:
                "These are providers already filled in by CC Switch. Tick the ones to consolidate — they get copied into the Provider Pool; none of the original rows are modified.",
            })}
          </DialogDescription>
        </DialogHeader>

        {scan.isPending && (
          <p className="px-6 text-xs text-fg-3">
            {t("pool.import.scanning", { defaultValue: "Counting…" })}
          </p>
        )}

        {scan.isError && (
          <p className="px-6 text-xs text-fg-3">
            {t("pool.import.error", { defaultValue: "The scan failed." })}{" "}
            <Button
              size="sm"
              variant="ghost"
              className="px-0"
              onClick={() => void scan.refetch()}
            >
              {t("pool.retry", { defaultValue: "Retry" })}
            </Button>
          </p>
        )}

        {!scan.isPending && groups.length === 0 && !done && (
          <p className="px-6 text-xs text-fg-3">
            {t("pool.import.nothingToAdopt", {
              defaultValue:
                "Nothing to consolidate — either the pool already has them, or we cannot read the dialect of those rows yet.",
            })}
          </p>
        )}

        {!done && (
          <div className="flex max-h-[50vh] flex-col gap-3 overflow-y-auto px-6 pt-2">
            {groups.map((group) => (
              <GroupBlock
                key={`${group.address}#${group.wire}`}
                group={group}
                chosen={chosen}
                onToggle={toggle}
              />
            ))}

            {conflicts.length > 0 && (
              <p className="flex items-start gap-1.5 text-xs text-warning-text">
                <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                {t("pool.import.conflictBlocked", {
                  count: conflicts.length,
                  defaultValue:
                    "{{count}} groups have the same address but different keys — choose one key in each first",
                })}
              </p>
            )}

            {skipped.length > 0 && (
              <details className="text-xs text-fg-3">
                <summary className="cursor-pointer">
                  {t("pool.import.skippedSummary", {
                    count: skipped.length,
                    defaultValue:
                      "{{count}} rows did not make the list (open for the reasons)",
                  })}
                </summary>
                <ul className="mt-1 flex flex-col gap-0.5">
                  {skipped.map((item) => (
                    <li
                      key={`${item.appId}:${item.sourceId}`}
                      className="truncate"
                    >
                      {item.name}
                      <span className="text-fg-4">
                        {" · "}
                        {t(item.i18nKey, { defaultValue: item.reasonCode })}
                      </span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </div>
        )}

        {done && (
          <div className="px-6 pt-2 text-xs text-fg-2">
            <p className="flex items-center gap-1.5 text-sm text-fg-1">
              <Check className="h-4 w-4 text-accent" />
              {t("pool.import.done", {
                // 复数走 count；created / already 是文案里要显示的两个数
                count: done.created.length,
                created: done.created.length,
                already: done.already.length,
                defaultValue:
                  "Done: {{created}} new entries, {{already}} already pooled.",
              })}
            </p>
            <p className="mt-1 text-fg-3">
              {t("pool.import.backupHint", {
                defaultValue:
                  "A full database backup was taken first; the original provider rows were not modified.",
              })}
            </p>
            {done.failed.length > 0 && (
              <ul className="mt-2 flex flex-col gap-0.5 text-fg-3">
                {done.failed.map((item) => (
                  <li key={item.sourceKey} className="truncate">
                    {item.sourceKey} · {item.error}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}

        <DialogFooter className="mt-2 flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
            {done
              ? t("pool.import.close", { defaultValue: "Close" })
              : t("pool.import.cancel", { defaultValue: "Cancel" })}
          </Button>
          {!done && (
            <Button
              variant="solid"
              size="sm"
              disabled={
                pending.length === 0 || conflicts.length > 0 || adopt.isPending
              }
              onClick={submit}
            >
              {t("pool.import.submit", {
                count: pending.length,
                defaultValue: "Consolidate {{count}} entries",
              })}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/**
 * 一组 = 同地址同协议的若干行。是不是"同一家"由人判断，界面只负责把线索摆齐：
 * 来源、Key 尾四位、指纹是否一致、会丢什么。
 */
function GroupBlock({
  group,
  chosen,
  onToggle,
}: {
  group: PoolCandidateGroup;
  chosen: ReadonlySet<string>;
  onToggle: (candidate: PoolCandidate, group: PoolCandidateGroup) => void;
}) {
  const { t } = useTranslation();
  return (
    <section className="rounded-lg border border-border px-2.5 py-2">
      <header className="flex flex-wrap items-baseline gap-x-2 text-xs text-fg-3">
        <span className="font-mono text-fg-2">{group.address}</span>
        <span>{group.wire}</span>
        {group.keyConflict && (
          <span className="text-warning-text">
            {t("pool.import.keyConflict", {
              defaultValue: "Keys differ — pick one",
            })}
          </span>
        )}
      </header>
      <ul className="mt-1.5 flex flex-col gap-1.5">
        {group.candidates.map((candidate) => {
          const checked = chosen.has(candidate.sourceKey);
          return (
            <li key={candidate.sourceKey}>
              <label className="flex cursor-pointer items-start gap-2 text-xs">
                <input
                  type={group.keyConflict ? "radio" : "checkbox"}
                  name={`${group.address}#${group.wire}`}
                  checked={checked || candidate.alreadyAdopted}
                  disabled={candidate.alreadyAdopted}
                  onChange={() => onToggle(candidate, group)}
                  className="mt-0.5"
                />
                <span className="min-w-0">
                  <span className="block truncate text-fg-1">
                    {candidate.name}
                  </span>
                  <span className="block truncate text-fg-3">
                    {candidate.appId} · {candidate.keyMask}
                    {candidate.model ? ` · ${candidate.model}` : ""}
                    {candidate.alreadyAdopted
                      ? ` · ${t("pool.import.alreadyInPool", { defaultValue: "already pooled" })}`
                      : ""}
                  </span>
                  {candidate.lost.length > 0 && (
                    <span className="block truncate text-fg-4">
                      {t("pool.import.willLose", {
                        keys: candidate.lost.join(", "),
                        defaultValue: `not carried over: ${candidate.lost.join(", ")}`,
                      })}
                    </span>
                  )}
                </span>
              </label>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
