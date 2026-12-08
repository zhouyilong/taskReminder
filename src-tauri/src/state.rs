use std::sync::{Arc, Mutex};

use crate::cloud::CloudSyncService;
use crate::db::DbManager;
use crate::focus::FocusService;
use crate::models::UiStatePayload;
use crate::review::ReviewService;
use crate::scheduler::ReminderScheduler;

#[derive(Clone)]
pub struct AppState {
    pub db: DbManager,
    pub scheduler: ReminderScheduler,
    pub sync: CloudSyncService,
    pub focus: FocusService,
    pub review: ReviewService,
    pub updater: crate::updater::UpdaterService,
    pub instance_lock: Arc<Mutex<Option<crate::single_instance::InstanceLock>>>,
    pub ui_state: Arc<Mutex<Option<UiStatePayload>>>,
}
