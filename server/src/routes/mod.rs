pub mod admin;
pub mod auth;
pub mod chat;
pub mod chat_files;
pub mod console;
pub mod data;
pub mod family;
pub mod inventory;
pub mod qr_login;
pub mod reading;
pub mod roles;
pub mod sessions;
mod share_page;
pub mod sync;
pub mod system;
mod updates;
pub mod workbench;

use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, patch, post, put},
    Router,
};
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::state::AppState;

/// 单次同步/合并请求体最大 16 MB，满足大数据集全量合并需求。
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// 后台分页默认每页条数与上限。
pub const DEFAULT_PAGE_SIZE: i64 = 20;
pub const MAX_PAGE_SIZE: i64 = 100;

/// 规范化分页参数；未传 `page` 时返回 `None`（由调用方决定是否分页）。
pub fn clamp_page(page: Option<i64>, page_size: Option<i64>) -> Option<(i64, i64)> {
    let page = page?.max(1);
    let page_size = page_size
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .clamp(1, MAX_PAGE_SIZE);
    Some((page, page_size))
}

pub fn build_router(state: AppState) -> Router {
    let upload_limit = DefaultBodyLimit::max(state.config.release_upload_body_limit());
    let chat_upload_limit = DefaultBodyLimit::max(state.config.chat_upload_body_limit());
    let inventory_upload_limit = DefaultBodyLimit::max(state.config.inventory_upload_body_limit());
    let reading_upload_limit = DefaultBodyLimit::max(state.config.reading_upload_body_limit());
    let api = Router::new()
        // 系统
        .route("/health", get(system::health))
        .route("/time", get(system::server_time))
        // 认证
        .route("/auth/login", post(auth::login))
        .route("/auth/refresh", post(auth::refresh))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/me", get(auth::me))
        .route("/auth/password", put(auth::change_password))
        .route("/auth/profile", put(auth::update_profile))
        .route("/auth/qr/sessions", post(qr_login::create_session))
        .route("/auth/qr/poll", post(qr_login::poll))
        .route("/auth/qr/cancel", post(qr_login::cancel))
        .route("/auth/qr/scan", post(qr_login::scan))
        .route("/auth/qr/confirm", post(qr_login::confirm))
        .route("/auth/qr/reject", post(qr_login::reject))
        .route("/auth/sessions", get(sessions::my_sessions))
        .route("/auth/sessions/{sid}", delete(sessions::revoke_my_session))
        // 同步与 SSE
        .route("/sync/pull", get(sync::pull))
        .route("/sync/push", post(sync::push))
        .route("/sync/merge", post(sync::merge))
        .route("/sync/events", get(sync::events))
        // 在线聊天
        .route("/chat/contacts", get(chat::list_contacts))
        .route("/chat/conversations", get(chat::list_conversations))
        .route("/chat/conversations/direct", post(chat::open_direct))
        .route("/chat/conversations/group", post(chat::create_group))
        .route(
            "/chat/conversations/{id}",
            get(chat::get_conversation)
                .patch(chat::update_conversation)
                .delete(chat::dissolve_group),
        )
        .route("/chat/conversations/{id}/members", post(chat::add_members))
        .route(
            "/chat/conversations/{id}/members/{uid}",
            delete(chat::remove_member),
        )
        .route(
            "/chat/conversations/{id}/messages",
            get(chat::list_messages).post(chat::send_message),
        )
        .route(
            "/chat/conversations/{id}/messages/{msg_id}/recall",
            post(chat::recall_message),
        )
        .route("/chat/conversations/{id}/read", post(chat::mark_read))
        // v3.2.17：会话内置顶消息、收藏、一对一语音通话的信令
        .route("/chat/conversations/{id}/pins", get(chat::list_pins))
        .route(
            "/chat/conversations/{id}/messages/{msg_id}/pin",
            put(chat::pin_message).delete(chat::unpin_message),
        )
        .route(
            "/chat/favorites",
            get(chat::list_favorites).post(chat::add_favorite),
        )
        .route("/chat/favorites/{id}", delete(chat::remove_favorite))
        .route("/chat/conversations/{id}/calls", post(chat::start_call))
        .route("/chat/calls/ringing", get(chat::ringing_call))
        .route("/chat/calls/{id}/accept", post(chat::accept_call))
        .route("/chat/calls/{id}/signal", post(chat::signal_call))
        .route("/chat/calls/{id}/ping", post(chat::ping_call))
        .route("/chat/calls/{id}/hangup", post(chat::hang_up_call))
        // v3.2.4：删除消息（只对自己）、清空聊天记录与历史消息搜索
        .route(
            "/chat/conversations/{id}/messages/hide",
            post(chat::hide_messages),
        )
        .route(
            "/chat/conversations/{id}/messages/search",
            get(chat::search_messages),
        )
        .route(
            "/chat/conversations/{id}/clear",
            post(chat::clear_conversation),
        )
        // v3.2.6：图片与文件（秒传、上传）、正在输入
        .route("/chat/files/lookup", post(chat::lookup_file))
        .route(
            "/chat/files",
            post(chat::upload_file).layer(chat_upload_limit),
        )
        .route("/chat/conversations/{id}/typing", post(chat::typing))
        // v3.2.16：个人头像与群头像（请求体为图片原始字节）
        .route(
            "/chat/avatar",
            get(chat::my_avatar)
                .put(chat::set_my_avatar)
                .delete(chat::remove_my_avatar),
        )
        .route("/chat/avatars/{sha256}", get(chat::download_avatar))
        .route(
            "/chat/conversations/{id}/avatar",
            put(chat::set_group_avatar).delete(chat::remove_group_avatar),
        )
        // v3.2.18：微盘（`{key}` 为 personal 或会话 ID）
        .route("/drive/spaces", get(chat::drive_spaces))
        .route("/drive/spaces/{key}/snapshot", get(chat::drive_snapshot))
        .route(
            "/drive/spaces/{key}/folders",
            post(chat::drive_create_folder),
        )
        .route("/drive/spaces/{key}/files", post(chat::drive_add_files))
        .route("/drive/spaces/{key}/import", post(chat::drive_import_files))
        .route(
            "/drive/spaces/{key}/nodes/move",
            post(chat::drive_move_nodes),
        )
        .route(
            "/drive/spaces/{key}/nodes/delete",
            post(chat::drive_delete_nodes),
        )
        .route(
            "/drive/spaces/{key}/nodes/{id}",
            patch(chat::drive_rename_node),
        )
        .route("/drive/spaces/{key}/trash", get(chat::drive_trash))
        .route(
            "/drive/spaces/{key}/trash/restore",
            post(chat::drive_restore_nodes),
        )
        .route(
            "/drive/spaces/{key}/trash/purge",
            post(chat::drive_purge_nodes),
        )
        .route(
            "/drive/spaces/{key}/chat-files",
            get(chat::drive_chat_files),
        )
        // v3.2.23：微盘分享（分享人管理、应用内打开与保存）
        .route("/drive/spaces/{key}/shares", post(chat::drive_create_share))
        .route(
            "/drive/spaces/{key}/save-share",
            post(chat::drive_save_shared),
        )
        .route("/drive/shares", get(chat::drive_list_shares))
        .route("/drive/shares/cancel", post(chat::drive_cancel_shares))
        .route("/drive/shares/{id}", patch(chat::drive_update_share))
        .route("/drive/shared/{code}/open", post(chat::drive_open_shared))
        // 公开分享（不需要登录，提取码换取的令牌放在 `?t=`）
        .route("/shares/{code}", get(chat::share_public_info))
        .route("/shares/{code}/unlock", post(chat::share_public_unlock))
        .route("/shares/{code}/nodes", get(chat::share_public_nodes))
        // 管理员账号管理
        .route(
            "/admin/users",
            get(admin::list_users).post(admin::create_user),
        )
        .route(
            "/admin/users/{id}",
            get(admin::get_user)
                .patch(admin::update_user)
                .delete(admin::delete_user),
        )
        .route(
            "/admin/users/{id}/reset-password",
            post(admin::reset_password),
        )
        // 后台：概览、权限点、角色、审计
        .route("/admin/overview", get(console::overview))
        .route("/admin/permissions", get(roles::list_permissions))
        .route(
            "/admin/roles",
            get(roles::list_roles).post(roles::create_role),
        )
        .route(
            "/admin/roles/{key}",
            patch(roles::update_role).delete(roles::delete_role),
        )
        .route("/admin/audit-logs", get(console::audit_logs))
        // 后台：聊天文件（v3.2.6）
        // 工作台（v3.2.8）
        .route("/workbench/catalog", get(workbench::catalog))
        .route(
            "/workbench/prefs",
            get(workbench::get_prefs).put(workbench::put_prefs),
        )
        .route("/admin/workbench/apps", get(workbench::admin_list_apps))
        .route(
            "/admin/workbench/apps/status",
            post(workbench::admin_set_status),
        )
        .route(
            "/admin/workbench/apps/{key}",
            patch(workbench::admin_update_app),
        )
        .route(
            "/admin/workbench/categories",
            get(workbench::admin_list_categories).post(workbench::admin_create_category),
        )
        .route(
            "/admin/workbench/categories/{key}",
            patch(workbench::admin_update_category).delete(workbench::admin_delete_category),
        )
        // 物品管理（v3.2.9）
        .route(
            "/inventory/spaces",
            get(inventory::list_spaces).post(inventory::create_family),
        )
        .route(
            "/inventory/spaces/{id}",
            patch(inventory::rename_space).delete(inventory::dissolve_space),
        )
        .route(
            "/inventory/spaces/{id}/owner",
            post(inventory::transfer_owner),
        )
        .route(
            "/inventory/spaces/{id}/members",
            get(inventory::list_members),
        )
        .route(
            "/inventory/spaces/{id}/members/{uid}",
            delete(inventory::remove_member),
        )
        .route(
            "/inventory/spaces/{id}/invites",
            get(inventory::list_space_invites).post(inventory::create_invites),
        )
        .route("/inventory/users", get(inventory::search_users))
        .route("/inventory/invites/{id}", delete(inventory::cancel_invite))
        .route(
            "/inventory/invites/{id}/accept",
            post(inventory::accept_invite),
        )
        .route(
            "/inventory/invites/{id}/decline",
            post(inventory::decline_invite),
        )
        .route("/inventory/spaces/{id}/snapshot", get(inventory::snapshot))
        .route("/inventory/spaces/{id}/changes", get(inventory::changes))
        .route(
            "/inventory/spaces/{id}/locations",
            post(inventory::create_location),
        )
        .route(
            "/inventory/spaces/{id}/locations/restore",
            post(inventory::restore_locations),
        )
        .route(
            "/inventory/spaces/{id}/locations/{loc}",
            patch(inventory::update_location).delete(inventory::delete_location),
        )
        .route(
            "/inventory/spaces/{id}/categories",
            post(inventory::create_category),
        )
        .route(
            "/inventory/spaces/{id}/categories/{cat}",
            patch(inventory::update_category).delete(inventory::delete_category),
        )
        .route("/inventory/spaces/{id}/items", post(inventory::create_item))
        .route(
            "/inventory/spaces/{id}/items/batch",
            post(inventory::batch_items),
        )
        .route(
            "/inventory/spaces/{id}/items/delete",
            post(inventory::delete_items),
        )
        .route(
            "/inventory/spaces/{id}/items/restore",
            post(inventory::restore_items),
        )
        .route(
            "/inventory/spaces/{id}/items/transfer",
            post(inventory::transfer_items),
        )
        .route(
            "/inventory/spaces/{id}/items/{item}",
            patch(inventory::update_item),
        )
        // 采购（v3.2.24）
        .route(
            "/inventory/spaces/{id}/purchases",
            post(inventory::create_purchase),
        )
        .route(
            "/inventory/spaces/{id}/purchases/delete",
            post(inventory::delete_purchases),
        )
        .route(
            "/inventory/spaces/{id}/purchases/receive",
            post(inventory::receive_purchases),
        )
        .route(
            "/inventory/spaces/{id}/purchases/family-todo",
            post(inventory::send_to_family),
        )
        .route(
            "/inventory/spaces/{id}/purchases/not-bought",
            post(inventory::mark_not_bought),
        )
        .route(
            "/inventory/spaces/{id}/purchases/{purchase}",
            patch(inventory::update_purchase),
        )
        .route("/inventory/spaces/{id}/trash", get(inventory::trash))
        .route(
            "/inventory/spaces/{id}/trash/purge",
            post(inventory::purge_trash),
        )
        .route(
            "/inventory/spaces/{id}/activities",
            get(inventory::activities),
        )
        .route("/inventory/files/lookup", post(inventory::lookup_file))
        .route(
            "/inventory/files",
            post(inventory::upload_file).layer(inventory_upload_limit),
        )
        // 家庭日历（v3.2.27）
        .route("/family/spaces/{id}/snapshot", get(family::snapshot))
        .route("/family/spaces/{id}/changes", get(family::changes))
        .route("/family/spaces/{id}/occurrences", get(family::occurrences))
        .route("/family/spaces/{id}/trash", get(family::trash))
        .route("/family/spaces/{id}/activities", get(family::activities))
        .route("/family/spaces/{id}/people", post(family::create_person))
        .route(
            "/family/spaces/{id}/people/{person}",
            patch(family::update_person).delete(family::delete_person),
        )
        .route("/family/spaces/{id}/entries", post(family::create_entry))
        .route(
            "/family/spaces/{id}/entries/{entry}",
            patch(family::update_entry),
        )
        .route(
            "/family/spaces/{id}/entries/{entry}/split",
            post(family::split_entry),
        )
        .route(
            "/family/spaces/{id}/entries/{entry}/delete",
            post(family::delete_entry),
        )
        .route(
            "/family/spaces/{id}/entries/{entry}/restore",
            post(family::restore_entry),
        )
        .route(
            "/family/spaces/{id}/entries/{entry}/complete",
            post(family::complete_entry),
        )
        // 阅读成长（v3.2.14）
        .route(
            "/reading/readers",
            get(reading::list_readers).post(reading::create_reader),
        )
        .route(
            "/reading/readers/{id}",
            patch(reading::update_reader).delete(reading::delete_reader),
        )
        .route("/reading/readers/{id}/snapshot", get(reading::snapshot))
        .route(
            "/reading/readers/{id}/logs",
            get(reading::year_logs).post(reading::create_log),
        )
        .route(
            "/reading/readers/{id}/logs/{log}",
            patch(reading::update_log).delete(reading::delete_log),
        )
        .route("/reading/readers/{id}/books", post(reading::create_book))
        .route(
            "/reading/readers/{id}/books/{book}",
            patch(reading::update_book).delete(reading::delete_book),
        )
        .route("/reading/readers/{id}/plans", post(reading::create_plan))
        .route(
            "/reading/readers/{id}/plans/{plan}",
            patch(reading::update_plan).delete(reading::delete_plan),
        )
        .route(
            "/reading/readers/{id}/invites",
            post(reading::create_invites),
        )
        .route(
            "/reading/readers/{id}/managers/{uid}",
            delete(reading::remove_manager),
        )
        .route("/reading/users", get(reading::search_users))
        .route("/reading/plan-requests", post(reading::request_plan_for))
        .route("/reading/invites/{id}", delete(reading::cancel_invite))
        .route("/reading/invites/{id}/accept", post(reading::accept_invite))
        .route(
            "/reading/invites/{id}/decline",
            post(reading::decline_invite),
        )
        .route("/reading/files/lookup", post(reading::lookup_file))
        .route(
            "/reading/files",
            post(reading::upload_file).layer(reading_upload_limit),
        )
        .route("/admin/chat-files", get(chat_files::list))
        .route("/admin/chat-files/stats", get(chat_files::stats))
        .route(
            "/admin/chat-files/batch-delete",
            post(chat_files::batch_delete),
        )
        .route("/admin/chat-files/cleanup", post(chat_files::cleanup))
        .route("/admin/chat-files/{id}", delete(chat_files::delete))
        // 后台：登录设备
        .route(
            "/admin/users/{id}/sessions",
            get(sessions::admin_list_sessions).delete(sessions::admin_revoke_all_sessions),
        )
        .route(
            "/admin/users/{id}/sessions/{sid}",
            delete(sessions::admin_revoke_session),
        )
        // 后台：业务数据维护
        .route("/admin/users/{id}/data/summary", get(data::summary))
        .route("/admin/users/{id}/export", get(data::export))
        .route("/admin/users/{id}/tasks", get(data::list_tasks))
        .route("/admin/users/{id}/tasks/batch", post(data::batch_tasks))
        .route(
            "/admin/users/{id}/tasks/{task_id}",
            get(data::get_task).patch(data::update_task),
        )
        .route("/admin/users/{id}/recurring", get(data::list_recurring))
        .route(
            "/admin/users/{id}/recurring/batch",
            post(data::batch_recurring),
        )
        .route(
            "/admin/users/{id}/recurring/{recurring_id}",
            get(data::get_recurring).patch(data::update_recurring),
        )
        .route("/admin/users/{id}/records", get(data::list_records))
        .route("/admin/users/{id}/records/batch", post(data::batch_records))
        .route(
            "/admin/users/{id}/records/cleanup",
            post(data::cleanup_records),
        )
        .route("/updates/latest", get(updates::latest))
        .route(
            "/admin/releases",
            post(updates::upload).layer(upload_limit).get(updates::list),
        )
        .route(
            "/admin/releases/{id}",
            patch(updates::patch).delete(updates::delete),
        )
        .layer(CompressionLayer::new())
        // MSI 流保留原始长度与字节，供客户端显示进度与校验。
        .route("/updates/download/{id}", get(updates::download))
        // 聊天文件同样按原始字节返回（客户端按长度与哈希校验）。
        .route(
            "/chat/conversations/{id}/messages/{msg_id}/file",
            get(chat::download_file),
        )
        .route(
            "/chat/favorites/{id}/file",
            get(chat::download_favorite_file),
        )
        .route(
            "/drive/spaces/{key}/nodes/{id}/file",
            get(chat::drive_download_node),
        )
        .route(
            "/shares/{code}/nodes/{id}/file",
            get(chat::share_public_download),
        )
        .route("/admin/chat-files/{id}/download", get(chat_files::download))
        .route(
            "/inventory/spaces/{id}/files/{sha}",
            get(inventory::download_file),
        )
        .route(
            "/reading/readers/{id}/files/{sha}",
            get(reading::download_file),
        );

    Router::new()
        .nest("/api/v1", api)
        // v3.2.23：浏览器打开的分享页（静态页面，内容经上面的公开接口读取）。
        .route("/s/{code}", get(share_page::page))
        .route("/s/assets/{name}", get(share_page::asset))
        // v3.2.10：记下请求来源（X-Client-Source），收纳动态据此标注“经本地 AI”。
        .layer(axum::middleware::from_fn(inventory::capture_client_source))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
