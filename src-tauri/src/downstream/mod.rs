//! 下游分支自有功能的中立目录（Provider Pool，PLAN §3 / DEV-PLAN §4.1）。
//!
//! 这个目录存在的理由是 NFR-1：自有代码 ≥90% 落在新增文件里，上游文件只留
//! `lib.rs` 的 `mod downstream;` 与 `generate_handler!` 末尾两处加性改动
//! （受控触点 1）。本目录不改上游表结构、不占 `SCHEMA_VERSION` 梯子（版本写进
//! `settings.downstream_schema_version`），也不自建 live 写入路径（I-3：所有生效
//! 文件写入都必须走 `services::provider::live::sync_current_to_live`）。
//!
//! I-3 有一个必须先看清的例外：**某个 agent 处于路由模式时，它的生效文件归上游的
//! `mode::controller` 写**（内容是本地代理地址），`sync_current_to_live` 那时不是
//! 生效文件的作者。我们的漂移检测照常能读文件，但"改完 L1 立刻读文件验证生效"这类
//! 断言在那个模式下不成立（DEV-PLAN §13.12）。今天没有任何一条路径会把 agent 推进
//! 路由模式（[`router`] 只是登记表，没有写路径）。
//!
//! ## 没有总开关（人定的，DEV-PLAN §11 D-9）
//!
//! 这一版**不提供"关掉 Provider Pool"的按钮**：池就是这款产品本身，界面始终有它。
//! 原来那个 kill switch（`settings.pool.downstream_enabled` + 一个开关 + 两条命令）因此
//! 整块删掉了，连带删掉的是 NFR-4 / AC-10.1 那句"关闭 == 未部署"。取代它的是三条更具体的：
//!
//! 1. **除了收拢并集，只在被点的时候写**。指派 / 收回 / 编辑 / 手动收拢全部要一只手点一下
//!    （FR-8）。唯一的自动行为是人明确要求的 D-23：**每次运行检测所有 agent 已有的
//!    provider 并补进池**（[`inventory::auto_collect`]，启动时跑一次、池视图挂载时再跑
//!    一次）——它只建/合并池条目，不指派、不改源行、不碰生效文件，而且真写之前先整库备份。
//! 2. **只写我们自己的地盘**。三张自有表 + 三个带命名空间的 settings 键，
//!    生效文件永远走上游的 I-3 出口，源行 `providers` 永远不改。
//! 3. **建表推迟到第一次真的用到**（见 [`commands`] 的模块文档）；D-23 的自动收拢
//!    在启动序列里调用时自己先 `schema::ensure`（幂等，仍是"用到才建"）。
//!
//! 代价要写明白：少了一个"出了事先关掉再说"的现场止血阀。剩下的止血手段是把 fork
//! 换回上游版本——自有表与自有键都是加性的，删掉应用不会在用户配置里留下半成品。

pub mod codec;
pub mod commands;
pub mod dao;
pub mod decide;
pub mod inventory;
pub mod model;
pub mod project;
pub mod router;
pub mod schema;
pub mod service;

/// NFR-7：临时 HOME + 内存库，断言磁盘上的生效文件（L2 / I-7 / 漂移）。
/// 单元测试证不了"用户打开配置文件看得见的那份"，所以单独一份集成测试。
#[cfg(test)]
mod integration_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// 我们在上游 `settings` 表里留下的键必须带自己的命名空间，而且这四条字符串
    /// 一旦被改就是"改数据契约"级别的事，所以钉在这里让人不得不想一想再改。
    /// （原先那条同名测试钉的是 kill switch 的键；开关删了，钉的东西换成还活着的这几条。）
    #[test]
    fn our_settings_keys_carry_our_namespace() {
        let ours = [
            schema::VERSION_KEY,
            inventory::ONBOARDED_KEY,
            inventory::KEY_SALT_KEY,
        ];
        for key in ours {
            assert!(
                key.starts_with("downstream") || key.starts_with("pool."),
                "自有 settings 键 {key:?} 没有命名空间前缀，将来会和上游的键撞"
            );
            assert!(
                !key.starts_with("enable_") && !key.starts_with("proxy_"),
                "自有 settings 键 {key:?} 长得像上游的键名"
            );
        }
        assert_eq!(schema::VERSION_KEY, "downstream_schema_version");
        assert_eq!(inventory::ONBOARDED_KEY, "pool.onboarded_at");
    }
}
