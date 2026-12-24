//! 家庭日历与共同待办（v3.2.27）：数据只存云端，本机在 Rust 端保留一份镜像。
//!
//! 放在 Rust 端而不是前端：没有打开应用也要按时提醒，主窗口与应用窗口也要用同一份数据。
//! - [`mirror`]：合并增量、展开、待办状态与落盘；
//! - [`alerts`]：什么时候提醒、提醒哪一次、还要不要留在弹窗里；
//! - [`service`]：核对与补拉、转发写请求、通知前端。

mod alerts;
pub(crate) mod mirror;
mod service;

pub use alerts::{AlertState, FamilyReminder};
pub use mirror::{FamilyOccurrenceRow, FamilyTodoCard};
pub use service::{remove_cache, FamilyService, FamilyState, FamilyStatus};
