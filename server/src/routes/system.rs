//! 系统接口：健康检查与时钟校准。

use axum::{extract::State, Json};
use chrono::Utc;
use task_reminder_core::chat::{CHAT_FEATURES, CHAT_FEATURE_CALLS};
use task_reminder_core::drive::CHAT_FEATURE_DRIVE;
use task_reminder_core::drive_share::CHAT_FEATURE_DRIVE_SHARE;
use task_reminder_core::family::FAMILY_FEATURES;
use task_reminder_core::inventory::{INVENTORY_FEATURES, INVENTORY_FEATURE_PURCHASE_FAMILY};
use task_reminder_core::protocol::{
    HealthResponse, ServerTimeResponse, SCHEMA_VERSION, SYNC_FEATURES,
};
use task_reminder_core::qr_login::AUTH_FEATURES;
use task_reminder_core::reading::READING_FEATURES;
use task_reminder_core::workbench::WORKBENCH_FEATURES;

use crate::state::AppState;

pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: SCHEMA_VERSION.to_string(),
        chat_enabled: state.config.chat_enabled,
        sync_features: SYNC_FEATURES.iter().map(|f| f.to_string()).collect(),
        chat_features: CHAT_FEATURES
            .iter()
            .copied()
            .chain(
                state
                    .config
                    .chat_calls_enabled
                    .then_some(CHAT_FEATURE_CALLS),
            )
            .chain(state.config.drive_enabled.then_some(CHAT_FEATURE_DRIVE))
            .chain(
                (state.config.drive_enabled && state.config.drive_share_enabled)
                    .then_some(CHAT_FEATURE_DRIVE_SHARE),
            )
            .map(str::to_string)
            .collect(),
        chat_file_limits: Some(super::chat::files::file_limits(&state.config)),
        auth_features: AUTH_FEATURES.iter().map(|f| f.to_string()).collect(),
        workbench_features: WORKBENCH_FEATURES.iter().map(|f| f.to_string()).collect(),
        inventory_features: if state.config.inventory_enabled {
            INVENTORY_FEATURES
                .iter()
                .copied()
                .chain(
                    state
                        .config
                        .family_available()
                        .then_some(INVENTORY_FEATURE_PURCHASE_FAMILY),
                )
                .map(str::to_string)
                .collect()
        } else {
            Vec::new()
        },
        inventory_photo_max_bytes: state
            .config
            .inventory_enabled
            .then_some(state.config.inventory_photo_max_bytes),
        reading_features: if state.config.reading_enabled {
            READING_FEATURES.iter().map(|f| f.to_string()).collect()
        } else {
            Vec::new()
        },
        family_features: if state.config.family_available() {
            FAMILY_FEATURES.iter().map(|f| f.to_string()).collect()
        } else {
            Vec::new()
        },
    })
}

pub async fn server_time() -> Json<ServerTimeResponse> {
    let now = Utc::now();
    Json(ServerTimeResponse {
        unix_millis: now.timestamp_millis(),
        iso_utc: now.to_rfc3339(),
    })
}
