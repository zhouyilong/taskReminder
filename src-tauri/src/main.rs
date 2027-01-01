#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod attention;
mod autostart;
mod backup;
mod call;
mod chat_alert;
mod clipboard;
mod cloud;
mod commands;
mod db;
mod diagnostics;
mod errors;
mod family;
mod focus;
mod holiday_update;
mod holidays;
mod http;
mod kinds;
mod local_api;
mod local_files;
#[cfg(target_os = "macos")]
mod macos_app;
mod macos_menu;
mod maintenance;
mod models;
mod notification_panel;
mod notification_queue;
mod paths;
mod quick_add;
mod quiet_hours;
mod recurrence;
mod reminder_points;
mod review;
mod scheduler;
mod screenshot;
mod secrets;
mod shortcuts;
mod single_instance;
mod state;
mod sync;
mod sync_schema;
mod time;
mod tray;
mod tray_flash;
mod updater;
mod windows;

use std::sync::{Arc, Mutex};

use tauri::Manager;

use crate::cloud::CloudSyncService;
use crate::commands::{
    chat, cloud as cloud_cmd, data, focus as focus_cmd, local_api as local_api_cmd, notification,
    recurring, review as review_cmd, screenshot as screenshot_cmd, settings, sticky, system, tasks,
    trash, updater as update_cmd,
};
use crate::db::DbManager;
use crate::errors::AppError;
use crate::notification_queue::NotificationQueue;
use crate::scheduler::ReminderScheduler;
use crate::single_instance::InstanceLock;
use crate::state::AppState;

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .on_window_event(windows::handle_window_event)
        .invoke_handler(tauri::generate_handler![
            windows::standalone::open_standalone,
            windows::standalone::standalone_pinned,
            windows::standalone::set_standalone_pinned,
            windows::main_window::main_window_pong,
            windows::main_window::show_main_window,
            windows::main_window::hide_window,
            tasks::list_active_tasks,
            tasks::list_completed_tasks,
            recurring::list_recurring_tasks,
            notification::list_reminder_records,
            tasks::create_task,
            tasks::update_task,
            tasks::complete_task,
            tasks::uncomplete_task,
            tasks::delete_task,
            tasks::batch_update_tasks,
            tasks::rename_tag,
            tasks::remove_tag,
            tasks::rename_project,
            tasks::set_task_order,
            tasks::set_task_urgent,
            tasks::set_task_priority,
            tasks::set_task_note,
            tasks::set_task_quadrant,
            recurring::create_recurring_task,
            recurring::update_recurring_task,
            recurring::pause_recurring_task,
            recurring::resume_recurring_task,
            recurring::skip_recurring_occurrence,
            recurring::set_recurring_temp_reminder,
            recurring::preview_recurring_temp_target,
            recurring::delete_recurring_task,
            notification::delete_reminder_record,
            notification::delete_reminder_records,
            notification::delete_reminder_records_before,
            trash::list_trash,
            trash::restore_task,
            trash::restore_recurring_task,
            trash::purge_trash,
            recurring::preview_recurring_triggers,
            recurring::preview_recurring_rule,
            recurring::preview_recurring_advance,
            recurring::check_holiday_updates,
            settings::get_settings,
            settings::save_settings,
            update_cmd::get_updater_status,
            update_cmd::check_for_updates,
            update_cmd::download_update,
            update_cmd::cancel_update_download,
            update_cmd::install_ready_update,
            update_cmd::acknowledge_updater_quit,
            update_cmd::admin_list_releases,
            update_cmd::admin_pick_release_file,
            update_cmd::admin_update_release,
            update_cmd::admin_delete_release,
            update_cmd::admin_upload_release,
            sticky::list_sticky_note_summaries,
            sticky::show_sticky_note,
            sticky::get_sticky_note_by_window_label,
            sticky::get_sticky_note,
            sticky::open_sticky_note,
            sticky::create_sticky_note,
            sticky::save_sticky_note_content,
            sticky::update_sticky_note_title,
            sticky::set_sticky_note_color,
            sticky::update_sticky_note_reminder,
            sticky::update_sticky_note_due,
            sticky::move_sticky_note,
            sticky::close_sticky_note,
            sticky::close_sticky_note_by_window_label,
            sticky::set_sticky_note_pinned_by_window_label,
            sticky::get_sticky_note_pinned_by_window_label,
            sticky::get_todo_sticky_state,
            sticky::open_todo_sticky,
            sticky::close_todo_sticky,
            sticky::set_todo_sticky_pinned,
            sticky::set_todo_sticky_color,
            sticky::set_todo_sticky_family,
            settings::set_autostart,
            notification::ack_notification,
            notification::ack_all_notifications,
            notification::preview_attention,
            notification::preview_notification_popup,
            notification::end_notification_preview,
            notification::is_notification_previewing,
            notification::complete_notification,
            notification::complete_family_notification,
            tasks::quick_add_task,
            settings::apply_quick_add_shortcut,
            recurring::get_holiday_years,
            recurring::get_workday_flags,
            notification::snooze_notification,
            notification::get_notification_queue,
            system::get_current_theme,
            system::get_debug_info,
            system::is_dev_mode,
            system::emit_ui_state_changed,
            system::get_ui_state,
            data::export_data,
            data::import_data,
            data::list_backups,
            data::create_backup_now,
            data::open_backup_dir,
            data::restore_backup,
            cloud_cmd::get_cloud_status,
            cloud_cmd::cloud_test_connection,
            cloud_cmd::cloud_set_server_url,
            cloud_cmd::cloud_login,
            cloud_cmd::cloud_qr_login_start,
            cloud_cmd::cloud_qr_login_poll,
            cloud_cmd::cloud_qr_login_cancel,
            crate::commands::workbench::workbench_catalog,
            crate::commands::workbench::workbench_get_prefs,
            crate::commands::workbench::workbench_save_prefs,
            crate::commands::inventory::inventory_status,
            crate::commands::drive::drive_status,
            crate::commands::drive::drive_api,
            crate::commands::family::family_status,
            crate::commands::family::family_state,
            crate::commands::family::family_occurrences,
            crate::commands::family::family_api,
            crate::commands::family::family_refresh,
            crate::commands::family::family_set_muted,
            crate::commands::family::family_sticky_todos,
            crate::commands::family::list_family_stickies,
            crate::commands::family::get_family_sticky,
            crate::commands::family::open_family_sticky,
            crate::commands::family::close_family_sticky,
            crate::commands::family::set_family_sticky_pinned,
            crate::commands::family::set_family_sticky_color,
            crate::commands::reading::reading_status,
            crate::commands::reading::reading_api,
            crate::commands::reading::reading_upload_cover,
            crate::commands::reading::reading_cover,
            crate::commands::inventory::inventory_api,
            crate::commands::inventory::inventory_upload_photo,
            crate::commands::inventory::inventory_photo,
            crate::commands::inventory::inventory_read_image,
            crate::commands::inventory::inventory_copy_photo,
            crate::commands::inventory::inventory_save_photo,
            crate::commands::inventory::inventory_cache_load,
            crate::commands::inventory::inventory_cache_save,
            crate::commands::inventory::inventory_cache_remove,
            crate::commands::inventory::inventory_create_todo,
            crate::commands::inventory::inventory_todo_states,
            crate::commands::inventory::inventory_save_text,
            cloud_cmd::cloud_logout,
            cloud_cmd::cloud_sync_now,
            cloud_cmd::cloud_reconnect,
            cloud_cmd::get_network_status,
            cloud_cmd::set_network_proxy_mode,
            cloud_cmd::cloud_update_profile,
            cloud_cmd::cloud_change_password,
            cloud_cmd::preview_switch_to_cloud,
            cloud_cmd::switch_to_cloud,
            cloud_cmd::start_cloud_merge,
            cloud_cmd::preview_switch_to_local,
            cloud_cmd::switch_to_local,
            cloud_cmd::admin_list_users,
            cloud_cmd::admin_create_user,
            cloud_cmd::admin_update_user,
            cloud_cmd::admin_reset_password,
            cloud_cmd::admin_delete_user,
            chat::chat_check_availability,
            chat::chat_list_contacts,
            chat::chat_list_conversations,
            chat::chat_get_conversation,
            chat::chat_open_direct,
            chat::chat_create_group,
            chat::chat_update_conversation,
            chat::chat_add_members,
            chat::chat_remove_member,
            chat::chat_dissolve_group,
            chat::chat_list_messages,
            chat::chat_send_message,
            chat::chat_recall_message,
            chat::chat_mark_read,
            chat::chat_list_pins,
            chat::chat_set_pin,
            chat::chat_list_favorites,
            chat::chat_add_favorite,
            chat::chat_remove_favorite,
            crate::commands::call::call_supported,
            crate::commands::call::call_start,
            crate::commands::call::call_ready,
            crate::commands::call::call_dial,
            crate::commands::call::call_accept,
            crate::commands::call::call_signal,
            crate::commands::call::call_ping,
            crate::commands::call::call_hang_up,
            crate::commands::call::call_close,
            chat::chat_search_messages,
            chat::chat_hide_messages,
            chat::chat_clear_conversation,
            chat::chat_alert_snapshot,
            chat::chat_alert_open,
            chat::chat_alert_dismiss,
            chat::chat_alert_mark_seen,
            chat::chat_get_preferences,
            chat::chat_set_preferences,
            chat::chat_set_active_conversation,
            chat::chat_open_link,
            chat::chat_pick_files,
            chat::chat_preview_image,
            chat::chat_inspect_files,
            chat::chat_upload_path,
            chat::chat_upload_bytes,
            chat::chat_file_bytes,
            chat::chat_save_file,
            chat::chat_cancel_download,
            chat::chat_copy_image,
            chat::chat_reveal_file,
            chat::chat_open_folder,
            chat::chat_locate_message,
            chat::chat_send_typing,
            chat::chat_my_avatar,
            chat::chat_set_avatar,
            chat::chat_remove_avatar,
            chat::chat_avatar_bytes,
            screenshot_cmd::screenshot_supported,
            screenshot_cmd::screenshot_start,
            screenshot_cmd::screenshot_frame,
            screenshot_cmd::screenshot_ready,
            screenshot_cmd::screenshot_log,
            screenshot_cmd::screenshot_failed,
            screenshot_cmd::screenshot_cancel,
            screenshot_cmd::screenshot_finish,
            screenshot_cmd::screenshot_save,
            screenshot_cmd::screenshot_take,
            screenshot_cmd::screenshot_scroll_start,
            screenshot_cmd::screenshot_scroll_auto,
            screenshot_cmd::screenshot_scroll_preview,
            screenshot_cmd::screenshot_scroll_finish,
            focus_cmd::get_focus_state,
            focus_cmd::focus_start,
            focus_cmd::focus_pause,
            focus_cmd::focus_resume,
            focus_cmd::focus_stop,
            focus_cmd::focus_skip_break,
            focus_cmd::save_focus_prefs,
            focus_cmd::list_time_sessions,
            focus_cmd::delete_time_session,
            review_cmd::get_review_status,
            review_cmd::save_review_prefs,
            review_cmd::mark_review_shown,
            local_api_cmd::get_local_api_status,
            local_api_cmd::save_local_api_config,
            local_api_cmd::reveal_local_api_token,
            local_api_cmd::regenerate_local_api_token,
            local_api_cmd::list_local_api_calls
        ])
        .setup(|app| {
            let result: Result<(), AppError> = (|| {
                let app_handle = app.handle();
                let data_dir = paths::resolve_data_dir(app_handle)?;
                let lock_path = paths::lock_path(&data_dir);
                let dev_mode = paths::is_dev_mode();
                let dialog_title = if dev_mode {
                    "任务提醒 [开发]"
                } else {
                    "任务提醒"
                };
                let Some(instance_lock) = InstanceLock::try_lock(&lock_path)? else {
                    // 已经在运行：请它显示主窗口（v3.2.12），本进程退出。
                    let activated = single_instance::activation::request(&data_dir);
                    eprintln!(
                        "{}: 应用已经在运行（唤起主窗口：{}）",
                        dialog_title, activated
                    );
                    app_handle.exit(0);
                    return Ok(());
                };
                let activation_handle = app_handle.clone();
                single_instance::activation::listen(&data_dir, move || {
                    windows::main_window::show(&activation_handle);
                });

                // 主窗口初始不可见（v3.2.12）：开机自启时保持隐藏，不再“先最小化再隐藏”。
                if let Some(window) = app.get_webview_window("main") {
                    windows::set_taskbar_icon(&window);
                    if !autostart::launched_from_autostart() {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }

                tray::setup_tray(app_handle).map_err(|e| AppError::System(e.to_string()))?;
                macos_menu::install(app_handle).map_err(|e| AppError::System(e.to_string()))?;
                #[cfg(target_os = "macos")]
                macos_app::init(app_handle);
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                updater::cleanup_macos_backup();

                // 开发模式：窗口标题加 [开发] 标识
                if dev_mode {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.set_title("任务提醒 [开发]");
                    }
                }

                holidays::load(&data_dir);
                let db_path = paths::db_path(&data_dir);
                let is_first_launch = !db_path.exists();
                let db = DbManager::new(db_path)?;
                // 网络代理设置（v3.2.5）须在构建任何 HTTP 客户端之前生效。
                if let Ok(mode) = db.network_proxy_mode() {
                    http::set_proxy_mode(mode);
                }
                let sync = CloudSyncService::new(app_handle.clone(), db.clone());
                // 先按持久化模式切换活动库（云端模式切到 accounts/<user_id>.db），再建立调度与恢复便签。
                sync.start()?;
                let family =
                    family::FamilyService::new(app_handle.clone(), db.clone(), sync.clone());
                let scheduler = ReminderScheduler::new(
                    app_handle.clone(),
                    db.clone(),
                    sync.clone(),
                    family.clone(),
                    NotificationQueue::new(),
                );
                scheduler.schedule_existing()?;
                scheduler.start_watchdog();
                let family_alerts = scheduler.clone();
                maintenance::start_maintenance(db.clone());
                let focus = focus::FocusService::new(app_handle.clone(), db.clone(), sync.clone());
                let review = review::ReviewService::new(app_handle.clone(), db.clone());

                let mut settings = db.load_settings()?;
                let autostart_enabled = autostart::is_autostart_enabled().unwrap_or(false);
                let autostart_current =
                    autostart::is_autostart_configuration_current().unwrap_or(false);
                if !dev_mode && is_first_launch && !autostart_enabled {
                    settings.auto_start_enabled = true;
                    let _ = db.save_settings(&settings);
                    let _ = autostart::enable_autostart();
                } else {
                    if settings.auto_start_enabled != autostart_enabled {
                        settings.auto_start_enabled = autostart_enabled;
                        let _ = db.save_settings(&settings);
                    }
                    if settings.auto_start_enabled && !autostart_current {
                        let _ = autostart::enable_autostart();
                    }
                }
                let db_for_restore = db.clone();

                let updater =
                    updater::UpdaterService::new(app_handle.clone(), db.clone(), &data_dir);
                let local_api =
                    local_api::LocalApiService::new(app_handle.clone(), db.clone(), &data_dir);
                let state = AppState {
                    db,
                    scheduler,
                    sync,
                    family: family.clone(),
                    focus,
                    review,
                    updater: updater.clone(),
                    local_api: local_api.clone(),
                    call: call::CallService::new(app_handle.clone()),
                    screenshot: screenshot::ScreenshotService::new(app_handle.clone()),
                    instance_lock: Arc::new(Mutex::new(Some(instance_lock))),
                    ui_state: Arc::new(Mutex::new(None)),
                };
                app.manage(state);
                family.start();
                family_alerts.start_family_alerts();
                updater.start();
                local_api.start();
                tray::request_refresh(app_handle);
                // 快捷键被占用等失败不应阻止应用启动，设置界面可重新应用并查看原因。
                if let Ok(settings) = db_for_restore.load_settings() {
                    if let Err(err) = shortcuts::apply_shortcuts(app_handle, &settings) {
                        eprintln!("[shortcuts] {}", err);
                    }
                }
                windows::sticky::restore_open_sticky_note_items(app_handle, &db_for_restore)?;
                windows::todo_sticky::restore_todo_sticky(app_handle, &db_for_restore);
                windows::family_sticky::restore(app_handle);
                holiday_update::start(app_handle.clone(), data_dir.clone());
                Ok(())
            })();
            result.map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
        })
        .build(tauri::generate_context!())
        .expect("运行 Tauri 应用失败");
    #[cfg(target_os = "macos")]
    let app = macos_app::prepare(app);
    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            windows::main_window::show(app);
            let handle = app.clone();
            std::thread::spawn(move || {
                if let Some(state) = handle.try_state::<AppState>() {
                    if !state.scheduler.queue().snapshot().is_empty() {
                        let _ = state.scheduler.reveal_pending();
                    }
                }
            });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (app, event);
    });
}
