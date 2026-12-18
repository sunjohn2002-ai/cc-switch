/**
 * Provider Pool 的前端类型（下游分支自有；DEV-PLAN §4.5 / §4.6）。
 *
 * 这些形状是 Rust 侧 `src-tauri/src/downstream/` 的 serde 输出镜像（一律
 * camelCase）。**这里不重述判定规则**：`decision()` 命令把 `canAssign` 与理由码
 * 一起返回，前端因此完全不需要知道 `Wire` 有哪些、哪个 agent 原生说什么
 * （I-8：判定表只有一份，在 Rust 里）。
 *
 * 一处命名差异值得说明：Rust 的 `ApplyState::NeedsRouter` 在这里是
 * `"needsRouter"`，`Blocked` 是 `"blocked"`。它们是"写之前就被拒"的两种结局，
 * 与 `skippedDrift`（写过、但你的手改更值钱）不是一回事，见 DEV-PLAN §13.1。
 */

/** 供应商说话的协议；与 `downstream::model::Wire` 的 serde 改名一致。 */
export type PoolWire =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

/** 池条目：与 agent 无关的一份凭据 + 展示信息。 */
export interface PoolEntry {
  id: string;
  name: string;
  baseUrl: string;
  /** 明文回传给本机 UI；导出脱敏是 FR-9 的事，不在这里做 */
  apiKey: string;
  wire: PoolWire;
  category?: string | null;
  icon?: string | null;
  iconColor?: string | null;
  notes?: string | null;
  websiteUrl?: string | null;
  sortIndex?: number | null;
  createdAt?: number | null;
  /**
   * 条目的来历（后端 `provider_pool.meta`，原样序列化）。收拢时读出来的 `model` 与
   * **模板身份** `presetId` / `presetName` 住在这里（D-13：模板身份只在建的时候写）。
   * 老条目与收拢来的条目没有那个键。
   */
  meta?: Record<string, unknown> | null;
}

/** 一个池条目与一个 agent 之间的接线。删掉它 = 收回，凭据仍在池里（FR-6）。 */
export interface PoolAssignment {
  poolId: string;
  appId: string;
  enabled: boolean;
  isCurrent: boolean;
  sortIndex?: number | null;
  inFailoverQueue: boolean;
  overrideJson?: Record<string, unknown>;
  /** 上次投影写出的那行内容的指纹；`null` = 从未投影 */
  projectedHash?: string | null;
  /**
   * 那一行**此刻还在不在**（T-70）。`false` = 接线挂着、`providers` 里那行却不在了：
   * 上游的删除只管自己那张卡，不解除我们的接线。右栏据此说"那一行被删掉了"，
   * 而不是继续画一个点得动却什么也不发生的"已指派"。
   */
  projected?: boolean;
  /**
   * 这一份**曾经**投影出来过吗（后端看的是接线行上的指纹）。
   *
   * 它把"行不在"分成两种，界面说的不是同一句话：
   * - `true` + `projected: false` → 投影出来过，后来那一行没了 → "被删掉了 · 重新投影"（T-70）。
   * - `false` + `projected: false` → **从来没投影出来过**（被判定拒了 / 投影失败了）。
   *   这时候说"被删掉了"是撒谎——没有东西被删过。
   */
  everProjected?: boolean;
  /**
   * 这一份要**经本地路由器**才生效吗（协议不匹配、但路由器转得动）。
   * 判定表只有一份，在 Rust 里算好送过来（I-8）。
   */
  routed?: boolean;
}

/** 创建 / 更新入参。`id` 只在更新时用，且必须带 `pool-` 前缀（DEV-PLAN §13.2 旁注）。 */
export interface PoolEntryInput {
  id?: string | null;
  name: string;
  baseUrl: string;
  apiKey?: string;
  wire: PoolWire;
  category?: string | null;
  icon?: string | null;
  iconColor?: string | null;
  notes?: string | null;
  websiteUrl?: string | null;
  sortIndex?: number | null;
  /**
   * 建这条目时选的是哪个厂商模板（上游表单交出来的 `presetId`）。
   * **只在新建时传**：后端 `update_entry` 根本不认它——模板在首次创建时确定（D-13）。
   */
  presetId?: string | null;
  /** 那个模板当时显示的名字；同上，只在建的时候记。 */
  presetName?: string | null;
}

/**
 * 逐 agent 的结局。**六个**，不是四个。
 *
 * `blocked` 是"写之前就被判定表拒掉"的结局，一个字节都没碰；`needsRouter` 现在说的是
 * 另一件事：那一行**写好了**，但它不是直连卡，要经本地路由器才生效（T-25b 落地后
 * 路由投影真的会写出那一行，见 DEV-PLAN §13.27）。
 */
export type ApplyState =
  | "appliedLive"
  | "waitsUntilSwitch"
  | "skippedDrift"
  | "needsRouter"
  | "blocked"
  | "failed";

/** 一个 agent 的结局。界面渲染 `reason`，永远不翻译 `detail`。 */
export interface ApplyOutcome {
  appId: string;
  state: ApplyState;
  /** 机器可读理由码：`Reason::code()` 或 `service::reason::*` */
  reason?: string | null;
  /** 人读兜底文本，供日志与"复制详情"；语言不保证跟随 UI 语言 */
  detail?: string | null;
}

/** 一次写侧操作的完整结果；扇出条画的就是它（DEV-PLAN §4.6）。 */
export interface FanoutReport {
  entry: PoolEntry;
  outcomes: ApplyOutcome[];
}

/** 删除条目的结果（FR-13）。仍被指派且未确认时会失败，见 `POOL_STILL_ASSIGNED`。 */
export interface DeleteReport {
  removed: string;
  unassignedFrom: string[];
}

/**
 * 存量收拢：计数总览（DEV-PLAN §4.13）。**只有计数**——没有名字、地址、Key，
 * 所以这块可以在池还没启用之前就画出来（AC-18.1）。
 */
export interface PoolInventory {
  /** 收拢做过的时间戳；`null` = 这台机器还没收拢过 → 画首次运行那张卡 */
  onboardedAt?: number | null;
  totalRows: number;
  projectedRows: number;
  officialRows: number;
  /** 官方卡以外、我们的读取器读得出的行数 */
  readableRows: number;
  unreadableRows: number;
  sameAddressGroups: number;
  perApp: PoolAppCounts[];
}

export interface PoolAppCounts {
  appId: string;
  total: number;
  official: number;
  projected: number;
  readable: number;
  noReader: number;
  noStaticKey: number;
  /** Key 有，但它所在的鉴权形状池里带不了（claude 的 x-api-key 那种、跨家网关） */
  keyShapeNotPortable: number;
  /** 有凭据但没有可搬的地址（Bedrock / Vertex 那类） */
  noAddress: number;
  unknownWire: number;
  brokenDialect: number;
}

/** 一条收拢候选。`keyMask` / `keyHash` 取代明文 Key：明文从不过界（A-5）。 */
export interface PoolCandidate {
  appId: string;
  sourceId: string;
  /** `"{源 app}:{源行 id}"`——收拢时回传给后端的就是它，不传凭据 */
  sourceKey: string;
  name: string;
  baseUrl: string;
  wire: PoolWire;
  model?: string | null;
  keyMask: string;
  keyHash: string;
  /** 这一行里有、但带不进池的键 */
  lost: string[];
  alreadyAdopted: boolean;
}

/** 同地址 + 同协议的一组。同键 ≠ 同一家，是不是同一家由人确认（FR-8）。 */
export interface PoolCandidateGroup {
  address: string;
  wire: PoolWire;
  candidates: PoolCandidate[];
  /** 组内 Key 指纹不止一种：必须先选一条，不许提交（AC-18.2） */
  keyConflict: boolean;
}

export interface PoolSkipped {
  appId: string;
  sourceId: string;
  name: string;
  reasonCode: string;
  i18nKey: string;
  officialRule?: string | null;
}

export interface PoolScanReport {
  groups: PoolCandidateGroup[];
  skipped: PoolSkipped[];
}

export interface PoolAdoptReport {
  created: { poolId: string; sourceKey: string; name: string }[];
  already: { poolId: string; sourceKey: string; name: string }[];
  failed: { sourceKey: string; error: string }[];
}

/**
 * 自动收拢（D-23）：每次运行时把全部 agent 已有的 provider 收进池、按
 * (地址, 协议, Key) 去重成并集。`merged` 是身份与池里已有条目相同、被并进去的源行。
 */
export interface PoolCollectReport {
  created: { poolId: string; sourceKey: string; name: string }[];
  merged: { poolId: string; sourceKey: string; name: string }[];
  already: { poolId: string; sourceKey: string; name: string }[];
  failed: { sourceKey: string; error: string }[];
}

/**
 * 一次收拢勾中了哪些源行（排序后返回，断言与快照都稳）。
 * 默认全不勾是刻意的（FR-8 / AC-8.1）。
 */
export function selectedSourceKeys(
  groups: PoolCandidateGroup[],
  chosen: ReadonlySet<string>,
): string[] {
  const keys: string[] = [];
  for (const group of groups) {
    for (const candidate of group.candidates) {
      if (chosen.has(candidate.sourceKey)) keys.push(candidate.sourceKey);
    }
  }
  return keys.sort();
}

/** 冲突组里没勾出**恰好一条**时，整次提交要停住（AC-18.2）。 */
export function unresolvedConflicts(
  groups: PoolCandidateGroup[],
  chosen: ReadonlySet<string>,
): PoolCandidateGroup[] {
  return groups.filter(
    (group) =>
      group.keyConflict &&
      group.candidates.filter((candidate) => chosen.has(candidate.sourceKey))
        .length !== 1,
  );
}

export type DecisionOutcome = "direct" | "routed" | "blocked";

/** `pool_decide` 的返回：`＋` 点不点得动 + 说不清时用哪个文案键。 */
export interface DecisionView {
  outcome: DecisionOutcome;
  canAssign: boolean;
  reasonCode?: string | null;
  i18nKey?: string | null;
}

/** `pool_delete_entry` 被拒时的前缀码（`dao::STILL_ASSIGNED_CODE`）。 */
export const POOL_STILL_ASSIGNED = "POOL_STILL_ASSIGNED";

/**
 * 把删除被拒的文本拆成"名单"。前端按前缀分支，不自己数名字（DEV-PLAN §13.2）。
 * 不是那个前缀就返回 `null`，让调用方原样显示服务端文本。
 */
export function stillAssignedTo(message: string): string[] | null {
  const prefix = `${POOL_STILL_ASSIGNED}:`;
  if (!message.startsWith(prefix)) return null;
  return message
    .slice(prefix.length)
    .split(",")
    .map((name) => name.trim())
    .filter((name) => name.length > 0);
}

/**
 * 投影行的 id 就是池条目的 id（`pool-<32hex>`，Rust 侧
 * `downstream/model.rs::PROJECTED_ID_PREFIX`）。中栏那张卡靠这一个前缀认出
 * "我删的不是我那张卡"——所以判断写成函数，不散落 `startsWith`。
 */
export const POOL_ROW_ID_PREFIX = "pool-";

export function isPoolRowId(id: string): boolean {
  return id.startsWith(POOL_ROW_ID_PREFIX);
}

/**
 * `pool_translate` 把池条目翻成某个 agent 的方言后回的东西（D-11 / T-69）。
 * 表单说的是 `settingsConfig`，池说的是 `baseUrl` + `apiKey`——这一层就是那道翻译。
 */
export interface PoolDraft {
  settingsConfig: Record<string, unknown>;
  name: string;
  wire: PoolWire;
}

/**
 * 方言里读出来的池字段（提交前解码用）。`lost` 是**这一行里有、但池装不下的键**——
 * 界面必须把它说出来，不许静默丢（codec 那边同一句话）。
 */
export interface PoolDraftRead {
  baseUrl: string;
  apiKey: string;
  wire: PoolWire;
  model?: string | null;
  readVia: string;
  lost: string[];
}

/**
 * 解码失败时的前缀码（`codec::Refusal::code()`，如 `NO_READER`）。
 * 与 `stillAssignedTo` 同一套做法：前端按前缀分支，不自己解析句子。
 */
export function translateRefusalCode(message: string): string | null {
  const match = /^([A-Z_]+):/.exec(message);
  return match ? match[1] : null;
}

/**
 * 扇出条的分段计数（`⌁2 ◌1 ⚠1 …`）。各段之和恒等于 `outcomes.length`——
 * DEV-PLAN §4.6 的"每个计数出自同一份数据"要求在这里天然成立：只有一个来源。
 */
export function summarizeOutcomes(
  outcomes: ApplyOutcome[],
): Record<ApplyState, number> {
  const totals: Record<ApplyState, number> = {
    appliedLive: 0,
    waitsUntilSwitch: 0,
    skippedDrift: 0,
    needsRouter: 0,
    blocked: 0,
    failed: 0,
  };
  for (const outcome of outcomes) totals[outcome.state] += 1;
  return totals;
}
