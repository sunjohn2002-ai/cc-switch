/**
 * Provider Pool 的 invoke 封装（下游分支自有；DEV-PLAN §4.5）。
 *
 * 约定与仓库其余 `src/lib/api/*` 一致：一命令一方法，参数名用 camelCase
 * （Tauri 把 Rust 的 snake_case 参数按 camelCase 收）。**这里不放业务规则**：
 * 判定、投影、扇出都在 Rust 里，本文件只负责把命令名与参数形状对上。
 *
 * 为什么每个命令都真的要有前端够得着的包装：仓库自带的守卫
 * `tests/lib/registeredCommands.test.ts` 会红——"注册了但没人调"的 Tauri 命令在
 * 这个仓库是被当作缺陷的。这条守卫也提醒我们：注册命令和提供调用点是**同一件事**
 * 的两半，不能先注册完再补界面。
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ApplyOutcome,
  DecisionView,
  DeleteReport,
  FanoutReport,
  PoolAdoptReport,
  PoolCollectReport,
  PoolAssignment,
  PoolDraft,
  PoolDraftRead,
  PoolEntry,
  PoolEntryInput,
  PoolInventory,
  PoolScanReport,
  PoolWire,
} from "@/types/pool";

export const poolApi = {
  /** 池的全部条目。自有两张表由 Rust 侧在第一次用到时立起来（幂等） */
  async listEntries(): Promise<PoolEntry[]> {
    return invoke("pool_list_entries");
  },

  /** 点名效应（FR-7）：这个条目被哪些 agent 持有；删除确认框原样列出 */
  async entryHolders(poolId: string): Promise<string[]> {
    return invoke("pool_entry_holders", { poolId });
  },

  /** 某个 agent 现在挂着哪些池条目（中间那一列的数据源） */
  async providersForApp(appType: string): Promise<PoolAssignment[]> {
    return invoke("pool_providers_for_app", { appType });
  },

  /**
   * **全部**接线，每一行带自己的 `projected`（D-14：右栏与 agent 解耦之后的数据源）。
   * 切 agent 时右栏读的是这一份，所以它一个字节都不变。
   */
  async allAssignments(): Promise<PoolAssignment[]> {
    return invoke("pool_all_assignments");
  },

  /** 新建条目：只入池，不指派（FR-1） */
  async createEntry(input: PoolEntryInput): Promise<PoolEntry> {
    return invoke("pool_create_entry", { input });
  },

  /** 编辑条目 → 同一次调用里扇出到每个持有者（FR-11），返回逐 agent 六态报告 */
  async updateEntry(input: PoolEntryInput): Promise<FanoutReport> {
    return invoke("pool_update_entry", { input });
  },

  /**
   * 删除条目（FR-13）。仍被指派且 `unassignAll=false` 时会失败，文本以
   * `POOL_STILL_ASSIGNED:` 开头并带名单——用 `stillAssignedTo()` 解析，别自己数。
   */
  async deleteEntry(
    poolId: string,
    unassignAll = false,
  ): Promise<DeleteReport> {
    return invoke("pool_delete_entry", { poolId, unassignAll });
  },

  /** 指派（FR-3）：接线 + 立刻投影成这个 agent 的一行 */
  async assign(poolId: string, appType: string): Promise<ApplyOutcome> {
    return invoke("pool_assign", { poolId, appType });
  },

  /** 收回（FR-6）：解除接线；投影行按漂移情况决定删除还是降级成本地供应商 */
  async unassign(poolId: string, appType: string): Promise<ApplyOutcome> {
    return invoke("pool_unassign", { poolId, appType });
  },

  /** 能不能指派（纯函数判定，不碰库）：`＋` 点不点得动 + 理由码 */
  async decide(appType: string, wire: PoolWire): Promise<DecisionView> {
    return invoke("pool_decide", { appType, wire });
  },

  /**
   * 池条目 ⇄ 某个 agent 的方言（D-11 / T-72）。池的编辑器复用上游那张表单，
   * 而表单说的是 `settingsConfig`——回填用 `poolId`，提交前解码用 `settingsConfig`。
   * 两个参数**恰好给一个**；两个都不给或都给是调用方的 bug，后端直接拒。
   *
   * 解码方向失败时错误文本以 `codec::Refusal` 的码开头（用 `translateRefusalCode()` 取）。
   */
  async translate(
    appType: string,
    poolId?: string | null,
    settingsConfig?: Record<string, unknown> | null,
  ): Promise<PoolDraft | PoolDraftRead> {
    return invoke("pool_translate", { appType, poolId, settingsConfig });
  },

  /**
   * 存量供应商计数总览。**一个字节都不写**，也是唯一"我们自己的表还不存在时
   * 也成立"的命令，所以右栏一挂载就问它（AC-18.1）。
   * 返回里只有计数：没有名字、地址、Key。
   */
  async inventory(): Promise<PoolInventory> {
    return invoke("pool_inventory");
  },

  /**
   * 收拢候选清单（要把明文地址与 Key 指纹送到前端）。
   * 候选里带的是 `keyMask` / `keyHash`，明文 Key 从不过界（A-5）。
   */
  async scanProviders(): Promise<PoolScanReport> {
    return invoke("pool_scan_providers");
  },

  /**
   * 收拢勾中的源行进池（FR-18）。回传的只有 `sourceKey`（`"{app}:{id}"`）——
   * 后端自己回库里读凭据。后端会先做一次整库备份再写（FR-8）。
   */
  async adoptProviders(sourceKeys: string[]): Promise<PoolAdoptReport> {
    return invoke("pool_adopt_providers", { sourceKeys });
  },

  /**
   * 自动收拢（D-23）：扫全部 agent 已有的 provider，按 (地址, 协议, Key) 去重后
   * 补进池。幂等；没事可做时零写入。后端只在真有新行时先整库备份。
   */
  async autoCollect(): Promise<PoolCollectReport> {
    return invoke("pool_auto_collect");
  },
};
