/**
 * 中栏的 provider 排序以右侧 Provider 池的排序为准（D-27）。
 *
 * 上游 `ProviderList` 按每行的 `sortIndex` → `createdAt` → 名字排；池投影行没有独占的
 * `sortIndex`，`createdAt` 又是各自入池的时间，于是中栏顺序会跟右栏（`pool_list_entries`
 * 的顺序：`sort_index` 在前，其余按名字）对不上。
 *
 * 上游 `ProviderList` 会先按 `sortProvidersForDisplay` 重排一遍（`sortIndex` → `createdAt`
 * → 名字），所以只改对象键的顺序不够。这里在 App 把 `providers` 交给 `ProviderList`
 * 之前，给每一行算一份临时 `sortIndex`：是池条目的行（id 命中 `pool_list_entries`）按池里
 * 的先后拿 0..k-1，排在前面；其余本地行保持原来的相对顺序拿 k..（所以有 `sortIndex` 的
 * 本地行也一定跟在池条目后面）。只动内存里的展示顺序，不写库、不增删任何一行。
 */

import { useMemo } from "react";
import { usePoolEntries } from "@/lib/query/pool";

export function usePoolOrderedProviders<
  T extends Record<string, { id: string; sortIndex?: number }>,
>(providers: T): T {
  const entries = usePoolEntries();
  return useMemo(() => {
    const order = entries.data;
    if (!order || order.length === 0) return providers;
    const rank = new Map(order.map((entry, index) => [entry.id, index]));
    const values = Object.values(providers);
    const pooled = values
      .filter((provider) => rank.has(provider.id))
      .sort((a, b) => rank.get(a.id)! - rank.get(b.id)!);
    if (pooled.length < 2) return providers;
    const others = values.filter((provider) => !rank.has(provider.id));
    const ordered: Record<string, { id: string; sortIndex?: number }> = {};
    [...pooled, ...others].forEach((provider, index) => {
      ordered[provider.id] = { ...provider, sortIndex: index };
    });
    return ordered as T;
  }, [providers, entries.data]);
}
