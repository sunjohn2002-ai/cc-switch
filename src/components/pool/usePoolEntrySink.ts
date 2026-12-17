/**
 * 池的"提交口"（D-15）。
 *
 * 原版的**添加页**（`AddProviderDialog`）与**编辑页**（`EditProviderDialog`）都收一个
 * `onSubmit` prop——页面自己一个字都不写，写不写、写到哪儿由调用方说了算。于是池直接用
 * 原版整页，只把提交换成我们的：那门方言的 `settingsConfig` 交给 `pool_translate` 解成
 * 统一语言（地址 / Key / 协议 / 模型），再写池。**0 个受控触点**。
 *
 * 两条要说清的：
 *
 * 1. **失败要抛。** 原版页面是"提交成功才关"（`await onSubmit(...)` 之后才 `closeDialog()`），
 *    所以解码被拒、写入失败时这里抛出去，页面留在原地、用户填的东西还在；只弹一句人话。
 * 2. **编辑那条路不传模板身份。** 后端 `update_entry` 也不认它——模板在首次创建时定下
 *    （D-13）。这里压根不构造那个字段。
 */

import { useTranslation } from "react-i18next";
import {
  useCreatePoolEntry,
  useDecodePoolDraft,
  useUpdatePoolEntry,
} from "@/lib/query/pool";
import { toast } from "@/lib/toast";
import { translateRefusalCode } from "@/types/pool";

/** `codec::Refusal::code()` → 我们 bundle 里那句人话（收拢预览用的是同一批键）。 */
const REFUSAL_KEYS: Record<string, string> = {
  NO_READER: "pool.import.refusal.noReader",
  NO_STATIC_KEY: "pool.import.refusal.noStaticKey",
  KEY_SHAPE_NOT_PORTABLE: "pool.import.refusal.keyShape",
  NO_ADDRESS: "pool.import.refusal.noAddress",
  UNKNOWN_WIRE: "pool.import.refusal.unknownWire",
  BROKEN_DIALECT: "pool.import.refusal.brokenDialect",
};

/** 原版页面交出来的那份 provider 里，我们用得上的那几格。 */
export interface DialectProvider {
  name: string;
  settingsConfig: Record<string, unknown>;
  websiteUrl?: string;
  notes?: string;
  icon?: string;
  iconColor?: string;
  category?: string;
}

export function usePoolEntrySink() {
  const { t } = useTranslation();
  const decode = useDecodePoolDraft();
  const create = useCreatePoolEntry();
  const update = useUpdatePoolEntry();

  /** 方言 → 池字段。解码被拒时弹理由并**抛出去**（页面因此不关）。 */
  const toPoolFields = async (
    dialectApp: string,
    provider: DialectProvider,
  ) => {
    let decoded: Awaited<ReturnType<typeof decode.mutateAsync>>;
    try {
      decoded = await decode.mutateAsync({
        appType: dialectApp,
        settingsConfig: provider.settingsConfig,
      });
    } catch (error) {
      // 解码失败 = 这份方言里读不出一个能进池的供应商（OAuth、x-api-key 那种形状…）。
      // 把理由码翻成人话，而不是丢一句后端原文给用户。
      const message = error instanceof Error ? error.message : String(error);
      // 前缀解析只有一处（`types/pool.ts` 的 `translateRefusalCode`）：组件自己不数正则。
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
      throw error;
    }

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

    return {
      name: provider.name,
      baseUrl: decoded.baseUrl,
      apiKey: decoded.apiKey,
      wire: decoded.wire,
      websiteUrl: provider.websiteUrl ? provider.websiteUrl : null,
      notes: provider.notes ? provider.notes : null,
      icon: provider.icon ? provider.icon : null,
      iconColor: provider.iconColor ? provider.iconColor : null,
      category: provider.category ?? null,
    };
  };

  return {
    pending: decode.isPending || create.isPending || update.isPending,
    /** 新建：只入池、不指派（FR-1）。 */
    submitNew: async (dialectApp: string, provider: DialectProvider) => {
      const fields = await toPoolFields(dialectApp, provider);
      await create.mutateAsync(fields);
    },
    /** 编辑：改完扇出到每个持有者。**不传模板身份**（D-13）。 */
    submitEdit: async (
      poolId: string,
      dialectApp: string,
      provider: DialectProvider,
    ) => {
      const fields = await toPoolFields(dialectApp, provider);
      await update.mutateAsync({ id: poolId, ...fields });
    },
  };
}
