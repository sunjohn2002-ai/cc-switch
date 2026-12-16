/**
 * 池条目的新增 / 编辑对话框（T-69 / D-11）。
 *
 * **这个文件里唯一的"我们自己的东西"是外壳那三行**：标题、协议选择、以及"这次
 * 保存会扇出到哪里"那句说明。表单本体是**上游那张**——`forms/ProviderForm`，
 * 也就是"添加供应商"与"编辑供应商"共用的同一份。理由写在 DEV-PLAN §11 D-11：
 * 同一个动作不该有两副面孔，而我们上一版那个五格小表单正是本仓库注释里自己
 * 禁止的"看起来像但功能小一号"那颗。
 *
 * 复用是**零受控触点**的：`ProviderForm` 的 props 全可注入（`appId` / `initialData` /
 * `onSubmit` / `submitLabel`），我们不改 `AddProviderDialog.tsx`、也不改
 * `EditProviderDialog.tsx`，只 import 它们共用的那份表单。
 *
 * 两件事必须在文档里说清，不藏：
 *
 * 1. **`isProxyTakeover: true` 是借来的开关**。上游表单会去读 live 配置文件做冲突
 *    提示（"你正在改的这家正生效着，改动会写进 ~/.claude/settings.json"）。
 *    池条目**不直接写任何 live 文件**（I-3：生效只有一个出口 = 上游的同步函数），
 *    那句话在池模式下是假的，所以用这个开关把 live 读取关掉。它是上游的内部语义，
 *    上游哪天改名或改语义，我们这里会红——那是好事。
 * 2. **装不下的字段要说出来**。上游表单能编辑成本倍率、自定义 User-Agent、`meta`…
 *    池条目只有 `baseUrl` / `apiKey` / `wire` / `model` 这一份最小事实。解码时
 *    codec 已经把这些算成 `lost[]`，我们把它原样列出来，**不静默丢**。
 * 3. **表单说哪个 agent 的方言是问出来的，不是猜的**（见下面 `dialectApp`）。
 *    今天只有 3/19 家有方言，所以大多数窗口里这支笔打开的是"老家人"的表单，界面上
 *    方那句话就是为这个准备的。不退的后果不是崩（这一点我先前写错过，DEV-PLAN §13.23
 *    认账）：19 家各有各的表单分支，`ProviderForm` 那句 throw 只是 claude-desktop 的
 *    不可达守卫。不退的后果是**空表 + 假话**——没方言 = `pool_translate` 直接拒，
 *    表单里那些字段名说的又是另一个 agent 的话。
 *
 * 还有一条**决定**记在这里（DEV-PLAN §11 D-12，人是这么定的）：**编辑态不给厂商模板选择器**。
 *
 * 开关查清楚了：通用表单里那台选择器写的是
 * `presetSelector = !initialData && <ProviderPresetSelector/>`（`ProviderForm.tsx:2795`）。
 * 我们**新建**时不传 `initialData`，于是那台机器原样在——"添加供应商保持原版模板界面"就是
 * 靠这一条成立的，用的是上游那台，不是我们仿的一台。（"通用供应商 / universal"那一格我们这里
 * 没有：我们没传 `onUniversalPresetSelect`，上游据此不画它，见 `ProviderPresetSelector.tsx:728`。
 * 那是 universal 跨厂商网关，跟"聚合服务 / aggregator"不是一类，别说混。）
 *
 * **编辑**时要传初值回填，同一道门因此把模板关掉。一个已知的例外，别当成不变式：回填本身
 * 失败时（这家 agent 表达不出这条目 → `pool_translate` 拒）`initialData` 也是 `undefined`，
 * 于是编辑态反而看得见那台模板机，而表单是空的。今天不拦——点了保存才写得进去，而界面上方
 * 那句红字已经把"这家表达不出"说出来了；但有一条用例把它钉在原样上，见 PoolRail.test 的
 * "翻译不回来"那一条。
 *
 * 两处别搞错：**(a)** 这条门是**通用表单** `ProviderFormFull` 的。kimi / qoder / copilot /
 * claude-desktop 那些有自己的分支，各自渲染自己的 `ProviderPresetSelector`（如
 * `KimiProviderForm.tsx:397`）——今天我们的方言只有 claude / codex / gemini 三门，都走通用表单，
 * 将来加第四门要回来看这条。**(b)** 要在编辑里留住模板，得给 `ProviderForm` 加一个默认关闭的
 * prop，并把另外两处 `!initialData`（codex 的自定义模板种子 `:1024`、gemini 系自定义投影
 * `:1250`）一起放开——那是第 9 个受控触点，NFR-1 现在 8/8 满。换厂商模板今天走两步：
 * **新增一条（有模板）+ 把旧的收回**。
 */

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { AppId } from "@/lib/api/types";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import {
  useCreatePoolEntry,
  useDecodePoolDraft,
  usePoolDecide,
  usePoolDraft,
  useUpdatePoolEntry,
} from "@/lib/query/pool";
import { toast } from "@/lib/toast";
import type { PoolWire } from "@/types/pool";
import { translateRefusalCode } from "@/types/pool";

const WIRES: PoolWire[] = [
  "anthropic",
  "openai_chat",
  "openai_responses",
  "gemini_native",
];

/** 没有条目可翻译时（新建），用这张表挑一个"能直连说这个协议的 agent"当表单语言。 */
const DIALECT_FOR_WIRE: Record<PoolWire, string> = {
  anthropic: "claude",
  openai_chat: "codex",
  openai_responses: "codex",
  gemini_native: "gemini",
};

/** `codec::Refusal::code()` → 我们 bundle 里那句人话（收拢预览用的是同一批键）。 */
const REFUSAL_KEYS: Record<string, string> = {
  NO_READER: "pool.import.refusal.noReader",
  NO_STATIC_KEY: "pool.import.refusal.noStaticKey",
  KEY_SHAPE_NOT_PORTABLE: "pool.import.refusal.keyShape",
  NO_ADDRESS: "pool.import.refusal.noAddress",
  UNKNOWN_WIRE: "pool.import.refusal.unknownWire",
  BROKEN_DIALECT: "pool.import.refusal.brokenDialect",
};

export interface PoolEntryDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** 当前这个 agent：编辑时用它当翻译语言，新建时先试它、不行再按协议换 */
  appType: string;
  appName: string;
  /** `null` = 新建（FR-1：只入池、不指派） */
  poolId?: string | null;
  /** 保存成功后回调（右栏据此刷新条目） */
  onSaved?: () => void;
}

export function PoolEntryDialog({
  open,
  onOpenChange,
  appType,
  appName,
  poolId = null,
  onSaved,
}: PoolEntryDialogProps) {
  const { t } = useTranslation();
  const isEdit = Boolean(poolId);
  const decode = useDecodePoolDraft();
  const create = useCreatePoolEntry();
  const update = useUpdatePoolEntry();
  const [wire, setWire] = useState<PoolWire>("anthropic");

  // 用哪个 agent 的方言当表单语言。**问后端，不抄表**（I-8：判定表只有一份）：
  // 当前这个 agent 说得通这个协议就用它，说不通才退到"这个协议的老家人"。
  //
  // 编辑时**也要退**。理由不是"表单会崩"（我先前这么写，读宽了 `ProviderForm.tsx:453`
  // 那句 throw——它只是 claude-desktop 落进通用表单时的不可达守卫，19 家各有各的分支），
  // 而是：没有方言 = `pool_translate` 拒（`CAPABILITY_UNKNOWN`），表单**空着**打开，
  // 而且字段名说的是另一个 agent 的话。空表 + 假话，比少个功能更糟。
  const { data: decision, isError: decideFailed } = usePoolDecide(
    appType,
    wire,
    open,
  );
  // 判定没回来之前**不挂载表单**：先用错的 agent 挂一次再换，`key` 一变整份重建，
  // 用户正在打的字就没了（ProviderForm 拿 initialData 当 useEffect 依赖，见下面）。
  const dialectReady = decision !== undefined || decideFailed;
  const dialectApp = decision?.canAssign
    ? appType
    : (DIALECT_FOR_WIRE[wire] ?? "claude");
  // 退到了别人的方言 = 表单上那些字段是"另一个 agent 的说法"，得说出来
  const fallbackDialect = dialectReady && dialectApp !== appType;

  const draft = usePoolDraft(dialectApp, poolId ?? null, open);
  // 编辑时协议是条目自己带的，回填一进来就对上；新建时默认 anthropic，用户可改
  useEffect(() => {
    if (open && draft.data?.wire) setWire(draft.data.wire);
  }, [open, draft.data?.wire]);

  // 回填要用一个**稳定**的对象：ProviderForm 拿它当 useEffect 的依赖，
  // 每次渲染换一个新对象会让表单被重灌、用户正在打的字被冲掉。
  const initialData = useMemo(
    () =>
      draft.data
        ? {
            name: draft.data.name,
            settingsConfig: draft.data.settingsConfig as Record<
              string,
              unknown
            >,
          }
        : undefined,
    [draft.data],
  );

  const pending = decode.isPending || create.isPending || update.isPending;
  // 新建时 draft 那条查询是 `enabled: false`——它在 v5 里永远停在 pending，
  // 所以**只有编辑**才等它，否则"新增"这个入口会永远转圈（挂载即死）。
  const waitingForDraft = isEdit && draft.isPending;
  const submitting = pending || waitingForDraft || !dialectReady;

  const submit = async (values: ProviderFormValues) => {
    // 上游表单把配置当**一段 JSON 文本**收（`schemas/provider.ts` 的 `settingsConfig`
    // 是 z.string().min(1) + JSON.parse 校验），所以这里 parse 一次再交给 codec。
    let settingsConfig: Record<string, unknown>;
    try {
      settingsConfig = JSON.parse(
        String(values.settingsConfig ?? "{}"),
      ) as Record<string, unknown>;
    } catch {
      toast.error(
        t("pool.form.badJson", {
          defaultValue: "The config text isn't valid JSON",
        }),
      );
      return;
    }
    let decoded: Awaited<ReturnType<typeof decode.mutateAsync>>;
    try {
      decoded = await decode.mutateAsync({
        appType: dialectApp,
        settingsConfig,
      });
    } catch (error) {
      // 解码失败 = 这份方言里读不出一个能进池的供应商（OAuth、x-api-key 那种形状…）。
      // 把理由码翻成人话，而不是丢一句后端原文给用户。
      const message = error instanceof Error ? error.message : String(error);
      // 前缀解析只有一处（`types/pool.ts` 的 `translateRefusalCode`，与
      // `stillAssignedTo` 同一套做法）：组件自己不数正则，后端改码形状时只有一处要改。
      const code = translateRefusalCode(message);
      const key = code ? REFUSAL_KEYS[code] : undefined;
      toast.error(
        key
          ? t(key)
          : t("pool.form.decodeFailed", {
              defaultValue: "Couldn't read a poolable provider from this form",
            }),
        { description: message, closeButton: true },
      );
      return;
    }

    const input = {
      id: poolId,
      name: values.name,
      baseUrl: decoded.baseUrl,
      apiKey: decoded.apiKey,
      wire,
      websiteUrl: values.websiteUrl ? values.websiteUrl : null,
      notes: values.notes ? values.notes : null,
    };

    // 装不下的字段：先说，再保存。顺序反过来的话，用户会先看到"已保存"，
    // 再看到"其实有几个字段没进去"。
    if (decoded.lost.length > 0) {
      toast.info(
        t("pool.form.lost", {
          fields: decoded.lost.join(" · "),
          defaultValue: `These fields don't fit in the pool and were left on the agent side: ${decoded.lost.join(" · ")}`,
        }),
      );
    }

    if (isEdit) {
      update.mutate(input, {
        onSuccess: () => {
          onSaved?.();
          onOpenChange(false);
        },
      });
    } else {
      create.mutate(input, {
        onSuccess: () => {
          onSaved?.();
          onOpenChange(false);
        },
      });
    }
  };

  const appId = dialectApp as AppId;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>
            {isEdit
              ? t("pool.form.editTitle", {
                  defaultValue: "Edit pool entry",
                })
              : t("pool.form.addTitle", {
                  defaultValue: "Add to pool",
                })}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? t("pool.form.editHint", {
                  app: appName,
                  defaultValue:
                    "Saved through the same form as upstream's provider editor. Saving fans out to every agent that holds this entry.",
                })
              : t("pool.form.addHint", {
                  defaultValue:
                    "Goes into the pool only — assigning it to an agent is a separate click.",
                })}
          </DialogDescription>
        </DialogHeader>

        {/* 协议是"这家上游到底说什么话"——它决定投影怎么写、要不要绕路由器，
            不是上游表单里的字段，所以放在外壳这一层由我们自己收。 */}
        <label className="flex items-center gap-2 text-xs text-fg-3">
          {t("pool.form.protocol")}
          <select
            value={wire}
            onChange={(event) => setWire(event.target.value as PoolWire)}
            aria-label={t("pool.form.protocol")}
            className="rounded-md border border-border bg-transparent px-1.5 py-1 text-xs text-fg-2"
          >
            {WIRES.map((option) => (
              <option key={option} value={option}>
                {option}
              </option>
            ))}
          </select>
        </label>

        {/* 说的是另一个 agent 的方言时，这句话必须出现在表单上方——否则用户会以为
            自己在编辑 claude-desktop 的字段，而那一格其实是 claude 的说法。 */}
        {fallbackDialect && (
          <p className="text-xs text-fg-3">
            {t("pool.form.dialectNote", {
              dialect: APP_DISPLAY_NAME[dialectApp as AppId] ?? dialectApp,
              defaultValue: `This agent has no dialect of its own yet, so the form speaks ${APP_DISPLAY_NAME[dialectApp as AppId] ?? dialectApp}'s. Only the address, key and model go into the pool.`,
            })}
          </p>
        )}

        {draft.error && (
          <p className="text-xs text-danger-text">
            {t("pool.form.dialectFailed", {
              app: appName,
              detail: draft.error.message,
              defaultValue: `This agent can't express the entry, so the form is empty: ${draft.error.message}`,
            })}
          </p>
        )}

        {submitting ? (
          <p className="py-6 text-sm text-fg-3">{t("pool.loading")}</p>
        ) : (
          <ProviderForm
            // 换条目 / 换语言时整份重建，别把上一份的草稿留在表单里
            key={`${dialectApp}:${poolId ?? "new"}`}
            appId={appId}
            initialData={initialData}
            submitLabel={isEdit ? t("pool.form.save") : t("pool.form.submit")}
            // 池条目不直接写生效文件（I-3）——关掉上游表单那套"改动会写进配置文件"
            // 的 live 读取与提示，它在池模式下说的是假话。见文件头第 1 条。
            isProxyTakeover
            onSubmit={(values) => void submit(values)}
            onCancel={() => onOpenChange(false)}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}
