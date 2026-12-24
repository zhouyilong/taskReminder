use std::sync::{Arc, Mutex};

use crate::cloud::CloudSyncService;
use crate::db::DbManager;
use crate::family::FamilyService;
use crate::focus::FocusService;
use crate::models::UiStatePayload;
use crate::review::ReviewService;
use crate::scheduler::ReminderScheduler;

#[derive(Clone)]
pub struct AppState {
    pub db: DbManager,
    pub scheduler: ReminderScheduler,
    pub sync: CloudSyncService,
    /// 家庭日历的本机镜像（v3.2.27）。
    pub family: FamilyService,
    pub focus: FocusService,
    pub review: ReviewService,
    pub updater: crate::updater::UpdaterService,
    /// 本地接口（v3.2.3，AI 工具经 REST / MCP 访问待办）。
    pub local_api: crate::local_api::LocalApiService,
    /// 语音通话窗口（v3.2.17）。
    pub call: crate::call::CallService,
    /// 截图会话（v3.2.16）。
    pub screenshot: crate::screenshot::ScreenshotService,
    pub instance_lock: Arc<Mutex<Option<crate::single_instance::InstanceLock>>>,
    pub ui_state: Arc<Mutex<Option<UiStatePayload>>>,
}
