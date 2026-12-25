//! 本地接口的 HTTP 层：前置校验（Host、Origin、令牌、限流、请求体大小）、REST 路由与 MCP
//! （Streamable HTTP 的无状态子集：每个 POST 一条 JSON-RPC 消息，只返回 JSON，不开 SSE 流）。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::Router;
use serde_json::{json, Map, Value};
use subtle::ConstantTimeEq;

use super::tools::{self, Dispatcher, ToolError};
use crate::models::LocalApiConfig;

/// 请求体上限。
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
/// MCP 与照片接口可以带 base64 图片（v3.2.12），请求体上限放宽到这么多。
pub const MAX_PHOTO_BODY_BYTES: usize = 48 * 1024 * 1024;
/// 每分钟允许的认证失败次数，超过后返回 429。
const MAX_AUTH_FAILURES_PER_MINUTE: usize = 10;
/// 支持的 MCP 协议版本（新的在前）；客户端请求其他版本时回复第一个。
pub const MCP_PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-06-18", "2025-11-25", "2025-03-26", "2024-11-05"];
const HEALTH_PATH: &str = "/api/v1/health";

const MCP_INSTRUCTIONS: &str = "任务提醒（桌面应用）的待办、记事便签与循环提醒。时间一律为用户本地时间 \
YYYY-MM-DDTHH:mm:ss。记事便签（isNote）不是待办，list_tasks 默认不列出。回答“今天 / 这周要做什么”用 get_agenda；新建前可用 list_labels 沿用已有标签和项目；\
修改时带上读取到的 updatedAt 作为 expectedUpdatedAt；删除前先向用户确认（删除的内容进回收站，可恢复）。\
开放了物品管理时（inventory_ 工具）：找东西用 inventory_find；要买的东西用 inventory_add_purchase 加入采购清单（已有物品补货传 itemId），\
要让家人去买时用 inventory_send_purchases 合成一条家庭待办；\
买到后用 inventory_receive_purchases 入库，结果里没有位置的物品问用户放哪再用 inventory_move_items 放好。\
开放了家庭日历时（family_ 工具）：全家共用的日程和待办用 family_ 工具，只关用户自己的用原来的工具；修改或删除重复的家庭内容前，\
先问清是这一次还是全部；这些改动全家都能看到，并会提醒到别人。";

/// 一次调用的记录（设置页“最近调用”）。
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub time: String,
    pub client: String,
    pub tool: String,
    pub target: String,
    pub ok: bool,
    pub error: Option<String>,
}

pub type Recorder = Arc<dyn Fn(CallRecord) + Send + Sync>;

#[derive(Clone)]
pub struct HttpContext {
    pub dispatcher: Dispatcher,
    pub port: u16,
    pub token: Arc<RwLock<String>>,
    pub config: Arc<RwLock<LocalApiConfig>>,
    pub recorder: Recorder,
    pub version: String,
    failures: Arc<Mutex<VecDeque<Instant>>>,
    /// 最近一次 MCP `initialize` 报上的客户端名称（无状态，只用于“最近调用”的显示）。
    client_name: Arc<Mutex<String>>,
}

impl HttpContext {
    pub fn new(
        dispatcher: Dispatcher,
        port: u16,
        token: Arc<RwLock<String>>,
        config: Arc<RwLock<LocalApiConfig>>,
        recorder: Recorder,
        version: String,
    ) -> Self {
        Self {
            dispatcher,
            port,
            token,
            config,
            recorder,
            version,
            failures: Arc::default(),
            client_name: Arc::new(Mutex::new("MCP".to_string())),
        }
    }

    fn config(&self) -> LocalApiConfig {
        *self.config.read().unwrap_or_else(|e| e.into_inner())
    }

    fn token_matches(&self, presented: &str) -> bool {
        let token = self.token.read().unwrap_or_else(|e| e.into_inner());
        !token.is_empty() && bool::from(token.as_bytes().ct_eq(presented.as_bytes()))
    }

    /// 记一次认证失败，返回最近一分钟内是否已超过上限。
    fn record_failure(&self) -> bool {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        while failures
            .front()
            .is_some_and(|at| now.duration_since(*at) > Duration::from_secs(60))
        {
            failures.pop_front();
        }
        failures.push_back(now);
        failures.len() > MAX_AUTH_FAILURES_PER_MINUTE
    }

    /// 在阻塞线程中执行工具（应用命令会读写数据库、操作窗口）。
    async fn call_tool(&self, client: &str, tool: &str, args: Value) -> Result<Value, ToolError> {
        let dispatcher = self.dispatcher.clone();
        let config = self.config();
        let name = tool.to_string();
        let target_args = args.clone();
        let result = tokio::task::spawn_blocking(move || dispatcher.call(&config, &name, args))
            .await
            .unwrap_or_else(|err| Err(ToolError::Internal(format!("执行失败：{}", err))));
        (self.recorder)(CallRecord {
            time: crate::time::now_string(),
            client: client.to_string(),
            tool: tool.to_string(),
            target: if tools::is_inventory_tool(tool) {
                inventory_target(&target_args, result.as_ref().ok())
            } else if tools::is_reading_tool(tool) {
                super::reading::call_target(&target_args, result.as_ref().ok())
            } else if tools::is_family_tool(tool) {
                super::family::call_target(&target_args, result.as_ref().ok())
            } else {
                call_target(&target_args, result.as_ref().ok())
            },
            ok: result.is_ok(),
            error: result.as_ref().err().map(ToolError::message),
        });
        result
    }
}

/// 调用对象的简短说明：优先标题，其次 ID。
fn call_target(args: &Value, result: Option<&Value>) -> String {
    let pick = |value: &Value| {
        value
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    result
        .and_then(pick)
        .or_else(|| pick(args))
        .or_else(|| args.get("id").and_then(Value::as_str).map(str::to_string))
        .or_else(|| {
            args.get("query")
                .and_then(Value::as_str)
                .map(|q| format!("“{}”", q))
        })
        .unwrap_or_default()
        .chars()
        .take(60)
        .collect()
}

/// 物品管理调用的对象：只记物品 / 位置名称或 ID，不记搜索词与备注（v3.2.10）。
fn inventory_target(args: &Value, result: Option<&Value>) -> String {
    let name = |value: &Value| {
        value
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    result
        .and_then(name)
        .or_else(|| name(args))
        .or_else(|| args.get("id").and_then(Value::as_str).map(str::to_string))
        .or_else(|| {
            args.get("ids")
                .and_then(Value::as_array)
                .map(|ids| format!("{} 项", ids.len()))
        })
        .or_else(|| {
            args.get("entries")
                .and_then(Value::as_array)
                .map(|entries| format!("{} 项", entries.len()))
        })
        .unwrap_or_default()
        .chars()
        .take(60)
        .collect()
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        axum::Json(json!({ "code": code, "message": message })),
    )
        .into_response()
}

fn tool_error_response(err: &ToolError) -> Response {
    let status =
        StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, axum::Json(err.to_json())).into_response()
}

pub fn router(ctx: HttpContext) -> Router {
    let api = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/tasks", get(list_tasks).post(create_task))
        .route(
            "/api/v1/tasks/{id}",
            get(get_task).patch(update_task).delete(delete_task),
        )
        .route("/api/v1/tasks/{id}/{action}", post(task_action))
        .route(
            "/api/v1/recurring",
            get(list_recurring).post(create_recurring),
        )
        .route(
            "/api/v1/recurring/{id}",
            get(get_recurring)
                .patch(update_recurring)
                .delete(delete_recurring),
        )
        .route("/api/v1/recurring/{id}/{action}", post(recurring_action))
        .route("/api/v1/agenda", get(agenda))
        // 物品管理（v3.2.10）
        .route("/api/v1/inventory/spaces", get(inventory_spaces))
        .route("/api/v1/inventory/find", get(inventory_find))
        .route("/api/v1/inventory/reminders", get(inventory_reminders))
        .route(
            "/api/v1/inventory/spaces/{space}/locations",
            get(inventory_locations).post(inventory_create_location),
        )
        .route(
            "/api/v1/inventory/spaces/{space}/items",
            post(inventory_create_item),
        )
        .route(
            "/api/v1/inventory/spaces/{space}/items/{id}",
            get(inventory_get_item)
                .patch(inventory_update_item)
                .post(inventory_item_action),
        )
        .route(
            "/api/v1/inventory/spaces/{space}/items/{id}/photos",
            post(inventory_add_photos).layer(DefaultBodyLimit::max(MAX_PHOTO_BODY_BYTES)),
        )
        .route(
            "/api/v1/inventory/spaces/{space}/items/{id}/photos/remove",
            post(inventory_remove_photos),
        )
        // 采购（v3.2.24）
        .route("/api/v1/inventory/purchases", get(inventory_purchases))
        .route(
            "/api/v1/inventory/spaces/{space}/purchases",
            post(inventory_add_purchase),
        )
        .route(
            "/api/v1/inventory/spaces/{space}/purchases/{id}",
            patch(inventory_update_purchase).post(inventory_purchase_action),
        )
        // 阅读成长（v3.2.15）；读者 ID 可写 `me` 表示本人
        .route("/api/v1/family/families", get(family_families))
        .route("/api/v1/family/agenda", get(family_agenda))
        .route(
            "/api/v1/family/entries",
            get(family_entries).post(family_create),
        )
        .route(
            "/api/v1/family/entries/{id}",
            patch(family_update).delete(family_delete),
        )
        .route(
            "/api/v1/family/entries/{id}/complete",
            post(family_complete),
        )
        .route("/api/v1/reading/readers", get(reading_readers))
        .route(
            "/api/v1/reading/readers/{reader}/overview",
            get(reading_overview),
        )
        .route("/api/v1/reading/readers/{reader}/stats", get(reading_stats))
        .route(
            "/api/v1/reading/readers/{reader}/books",
            get(reading_books).post(reading_add_book),
        )
        .route(
            "/api/v1/reading/readers/{reader}/books/{book}",
            patch(reading_update_book),
        )
        .route(
            "/api/v1/reading/readers/{reader}/logs",
            get(reading_logs).post(reading_add_log),
        )
        .route(
            "/api/v1/reading/readers/{reader}/logs/{log}",
            patch(reading_update_log).delete(reading_delete_log),
        )
        .route(
            "/api/v1/reading/readers/{reader}/plans",
            get(reading_plans).post(reading_create_plan),
        )
        .route(
            "/api/v1/reading/readers/{reader}/plans/{plan}",
            patch(reading_update_plan),
        )
        .route("/api/v1/labels", get(labels))
        .route(
            "/mcp",
            post(mcp)
                .layer(DefaultBodyLimit::max(MAX_PHOTO_BODY_BYTES))
                .get(mcp_not_allowed)
                .delete(mcp_not_allowed),
        )
        .fallback(not_found);
    api.layer(middleware::from_fn_with_state(ctx.clone(), guard))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(ctx)
}

/// 前置校验：只接受本机地址访问、拒绝浏览器网页（带 Origin）、校验令牌并限流。
async fn guard(State(ctx): State<HttpContext>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host_ok = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| {
            host == format!("127.0.0.1:{}", ctx.port) || host == format!("localhost:{}", ctx.port)
        });
    if !host_ok {
        return error_response(
            StatusCode::FORBIDDEN,
            "forbidden",
            "只接受经 127.0.0.1 访问",
        );
    }
    if headers.contains_key(header::ORIGIN) {
        return error_response(StatusCode::FORBIDDEN, "forbidden", "不接受来自网页的请求");
    }
    if request.uri().path() == HEALTH_PATH && request.method() == Method::GET {
        return next.run(request).await;
    }
    let presented = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or_default();
    if !ctx.token_matches(presented) {
        if ctx.record_failure() {
            let mut response = error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "认证失败次数过多，请一分钟后再试",
            );
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            return response;
        }
        return error_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "缺少或错误的访问令牌（在“设置 → AI 与本地接口”中复制）",
        );
    }
    next.run(request).await
}

async fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "没有这个接口")
}

async fn health(State(ctx): State<HttpContext>, headers: HeaderMap) -> Response {
    let authed = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| ctx.token_matches(token.trim()));
    let mut body = json!({ "ok": true, "app": "task-reminder", "version": ctx.version });
    if authed {
        let config = ctx.config();
        body["allowWrite"] = json!(config.allow_write);
        body["allowDelete"] = json!(config.allow_write && config.allow_delete);
        // v3.2.10：物品管理的访问范围（none / personal / all）。
        body["inventoryScope"] = json!(config.inventory_scope.as_str());
        // v3.2.15：阅读成长的访问范围（none / self / all）。
        body["readingScope"] = json!(config.reading_scope.as_str());
        // v3.2.27：家庭日历的访问范围（none / all）。
        body["familyScope"] = json!(config.family_scope.as_str());
        let mut features = Vec::new();
        if config.inventory_scope != crate::models::InventoryScope::None {
            features.push("inventory");
        }
        if config.reading_scope != crate::models::ReadingScope::None {
            features.push("reading");
        }
        if config.family_scope != crate::models::FamilyScope::None {
            features.push("family");
        }
        if !features.is_empty() {
            body["features"] = json!(features);
        }
    }
    axum::Json(body).into_response()
}

// ---- REST ----

fn parse_body(bytes: &Bytes) -> Result<Map<String, Value>, Response> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid",
            "请求体必须是 JSON 对象",
        )),
        Err(err) => Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid",
            &format!("请求体不是有效的 JSON：{}", err),
        )),
    }
}

fn query_args(query: HashMap<String, String>) -> Map<String, Value> {
    query
        .into_iter()
        .map(|(key, value)| (key, Value::String(value)))
        .collect()
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
}

async fn rest(ctx: &HttpContext, tool: &str, args: Map<String, Value>, created: bool) -> Response {
    match ctx.call_tool("REST", tool, Value::Object(args)).await {
        Ok(value) => {
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, axum::Json(value)).into_response()
        }
        Err(err) => tool_error_response(&err),
    }
}

fn with_id(mut args: Map<String, Value>, id: String) -> Map<String, Value> {
    args.insert("id".into(), Value::String(id));
    args
}

// ---- 物品管理（v3.2.10） ----

fn with_space(mut args: Map<String, Value>, space: String) -> Map<String, Value> {
    args.insert("spaceId".into(), Value::String(space));
    args
}

async fn inventory_spaces(State(ctx): State<HttpContext>) -> Response {
    rest(&ctx, "inventory_list_spaces", Map::new(), false).await
}

async fn inventory_find(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let mut args = query_args(query);
    if let Some(q) = args.remove("q") {
        args.entry("query").or_insert(q);
    }
    rest(&ctx, "inventory_find", args, false).await
}

async fn inventory_reminders(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(&ctx, "inventory_reminders", query_args(query), false).await
}

async fn inventory_locations(
    State(ctx): State<HttpContext>,
    Path(space): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(
        &ctx,
        "inventory_list_locations",
        with_space(query_args(query), space),
        false,
    )
    .await
}

async fn inventory_create_location(
    State(ctx): State<HttpContext>,
    Path(space): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(key) = header_str(&headers, "idempotency-key") {
        args.insert("requestId".into(), Value::String(key));
    }
    rest(
        &ctx,
        "inventory_create_location",
        with_space(args, space),
        true,
    )
    .await
}

async fn inventory_create_item(
    State(ctx): State<HttpContext>,
    Path(space): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(key) = header_str(&headers, "idempotency-key") {
        args.insert("requestId".into(), Value::String(key));
    }
    rest(&ctx, "inventory_create_item", with_space(args, space), true).await
}

async fn inventory_get_item(
    State(ctx): State<HttpContext>,
    Path((space, id)): Path<(String, String)>,
) -> Response {
    rest(
        &ctx,
        "inventory_get_item",
        with_id(with_space(Map::new(), space), id),
        false,
    )
    .await
}

async fn inventory_update_item(
    State(ctx): State<HttpContext>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(expected) = header_str(&headers, "if-match") {
        args.insert("expectedUpdatedAt".into(), Value::String(expected));
    }
    rest(
        &ctx,
        "inventory_update_item",
        with_id(with_space(args, space), id),
        false,
    )
    .await
}

/// 照片（v3.2.12）：`POST …/items/{id}/photos` 添加，`POST …/items/{id}/photos/remove` 删除。
async fn inventory_photo_action(
    ctx: &HttpContext,
    tool: &str,
    space: String,
    id: String,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response {
    let mut args = match parse_body(body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(expected) = header_str(headers, "if-match") {
        args.insert("expectedUpdatedAt".into(), Value::String(expected));
    }
    rest(ctx, tool, with_id(with_space(args, space), id), false).await
}

async fn inventory_add_photos(
    State(ctx): State<HttpContext>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    inventory_photo_action(&ctx, "inventory_add_photos", space, id, &headers, &body).await
}

async fn inventory_remove_photos(
    State(ctx): State<HttpContext>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    inventory_photo_action(&ctx, "inventory_remove_photos", space, id, &headers, &body).await
}

/// `POST …/items/move` 与 `POST …/items/delete`（与 `…/items/{id}` 共用一条路由）。
async fn inventory_item_action(
    State(ctx): State<HttpContext>,
    Path((space, action)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let tool = match action.as_str() {
        "move" => "inventory_move_items",
        "delete" => "inventory_delete_items",
        _ => return not_found().await,
    };
    let args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    rest(&ctx, tool, with_space(args, space), false).await
}

// ---- 采购（v3.2.24） ----

async fn inventory_purchases(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let mut args = query_args(query);
    if let Some(q) = args.remove("q") {
        args.entry("query").or_insert(q);
    }
    rest(&ctx, "inventory_list_purchases", args, false).await
}

async fn inventory_add_purchase(
    State(ctx): State<HttpContext>,
    Path(space): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let args = match body_args(&headers, &body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    rest(
        &ctx,
        "inventory_add_purchase",
        with_space(args, space),
        true,
    )
    .await
}

async fn inventory_update_purchase(
    State(ctx): State<HttpContext>,
    Path((space, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(expected) = header_str(&headers, "if-match") {
        args.insert("expectedUpdatedAt".into(), Value::String(expected));
    }
    rest(
        &ctx,
        "inventory_update_purchase",
        with_id(with_space(args, space), id),
        false,
    )
    .await
}

/// `POST …/purchases/receive`、`…/purchases/delete` 与 `…/purchases/family-todo`（v3.2.28；与 `…/purchases/{id}` 共用一条路由）。
async fn inventory_purchase_action(
    State(ctx): State<HttpContext>,
    Path((space, action)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let tool = match action.as_str() {
        "receive" => "inventory_receive_purchases",
        "delete" => "inventory_delete_purchases",
        "family-todo" => "inventory_send_purchases",
        _ => return not_found().await,
    };
    let args = match body_args(&headers, &body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    rest(&ctx, tool, with_space(args, space), false).await
}

// ---- 阅读成长（v3.2.15） ----

fn with_reader(mut args: Map<String, Value>, reader: String) -> Map<String, Value> {
    args.insert("readerId".into(), Value::String(reader));
    args
}

fn with_key(mut args: Map<String, Value>, key: &str, value: String) -> Map<String, Value> {
    args.insert(key.into(), Value::String(value));
    args
}

/// 请求体 + `Idempotency-Key`（新建时作为 `requestId`）。
fn body_args(headers: &HeaderMap, body: &Bytes) -> Result<Map<String, Value>, Response> {
    let mut args = parse_body(body)?;
    if let Some(key) = header_str(headers, "idempotency-key") {
        args.insert("requestId".into(), Value::String(key));
    }
    Ok(args)
}

async fn reading_readers(State(ctx): State<HttpContext>) -> Response {
    rest(&ctx, "reading_list_readers", Map::new(), false).await
}

async fn reading_get(
    ctx: &HttpContext,
    tool: &str,
    reader: String,
    query: HashMap<String, String>,
) -> Response {
    rest(ctx, tool, with_reader(query_args(query), reader), false).await
}

async fn reading_overview(State(ctx): State<HttpContext>, Path(reader): Path<String>) -> Response {
    reading_get(&ctx, "reading_overview", reader, HashMap::new()).await
}

async fn reading_stats(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    reading_get(&ctx, "reading_stats", reader, query).await
}

async fn reading_books(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    reading_get(&ctx, "reading_list_books", reader, query).await
}

async fn reading_logs(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    reading_get(&ctx, "reading_list_logs", reader, query).await
}

async fn reading_plans(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    reading_get(&ctx, "reading_list_plans", reader, query).await
}

async fn reading_create(
    ctx: &HttpContext,
    tool: &str,
    reader: String,
    headers: &HeaderMap,
    body: &Bytes,
) -> Response {
    match body_args(headers, body) {
        Ok(args) => rest(ctx, tool, with_reader(args, reader), true).await,
        Err(response) => response,
    }
}

async fn reading_add_book(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    reading_create(&ctx, "reading_add_book", reader, &headers, &body).await
}

async fn reading_add_log(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    reading_create(&ctx, "reading_add_log", reader, &headers, &body).await
}

async fn reading_create_plan(
    State(ctx): State<HttpContext>,
    Path(reader): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    reading_create(&ctx, "reading_create_plan", reader, &headers, &body).await
}

async fn reading_patch(
    ctx: &HttpContext,
    tool: &str,
    reader: String,
    key: &str,
    id: String,
    body: &Bytes,
) -> Response {
    match parse_body(body) {
        Ok(args) => {
            rest(
                ctx,
                tool,
                with_key(with_reader(args, reader), key, id),
                false,
            )
            .await
        }
        Err(response) => response,
    }
}

async fn reading_update_book(
    State(ctx): State<HttpContext>,
    Path((reader, book)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    reading_patch(&ctx, "reading_update_book", reader, "bookId", book, &body).await
}

async fn reading_update_log(
    State(ctx): State<HttpContext>,
    Path((reader, log)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    reading_patch(&ctx, "reading_update_log", reader, "logId", log, &body).await
}

async fn reading_update_plan(
    State(ctx): State<HttpContext>,
    Path((reader, plan)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    reading_patch(&ctx, "reading_update_plan", reader, "planId", plan, &body).await
}

async fn reading_delete_log(
    State(ctx): State<HttpContext>,
    Path((reader, log)): Path<(String, String)>,
) -> Response {
    rest(
        &ctx,
        "reading_delete_log",
        with_key(with_reader(Map::new(), reader), "logId", log),
        false,
    )
    .await
}

// ---- 家庭日历（v3.2.27） ----

async fn family_families(State(ctx): State<HttpContext>) -> Response {
    rest(&ctx, "family_list_families", Map::new(), false).await
}

async fn family_agenda(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(&ctx, "family_get_agenda", query_args(query), false).await
}

async fn family_entries(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let mut args = query_args(query);
    if let Some(q) = args.remove("q") {
        args.entry("query").or_insert(q);
    }
    rest(&ctx, "family_find", args, false).await
}

async fn family_create(
    State(ctx): State<HttpContext>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    match body_args(&headers, &body) {
        Ok(args) => rest(&ctx, "family_create_entry", args, true).await,
        Err(response) => response,
    }
}

async fn family_update(
    State(ctx): State<HttpContext>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    match parse_body(&body) {
        Ok(args) => rest(&ctx, "family_update_entry", with_id(args, id), false).await,
        Err(response) => response,
    }
}

async fn family_complete(
    State(ctx): State<HttpContext>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    match parse_body(&body) {
        Ok(args) => rest(&ctx, "family_complete_todo", with_id(args, id), false).await,
        Err(response) => response,
    }
}

/// 范围放在查询参数里：`?scope=one&occurrence=2027-01-05`。
async fn family_delete(
    State(ctx): State<HttpContext>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(
        &ctx,
        "family_delete_entry",
        with_id(query_args(query), id),
        false,
    )
    .await
}

async fn list_tasks(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(&ctx, "list_tasks", query_args(query), false).await
}

async fn create_task(State(ctx): State<HttpContext>, headers: HeaderMap, body: Bytes) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(key) = header_str(&headers, "idempotency-key") {
        args.insert("requestId".into(), Value::String(key));
    }
    rest(&ctx, "create_task", args, true).await
}

async fn get_task(State(ctx): State<HttpContext>, Path(id): Path<String>) -> Response {
    rest(&ctx, "get_task", with_id(Map::new(), id), false).await
}

async fn update_task(
    State(ctx): State<HttpContext>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(expected) = header_str(&headers, "if-match") {
        args.insert("expectedUpdatedAt".into(), Value::String(expected));
    }
    rest(&ctx, "update_task", with_id(args, id), false).await
}

async fn delete_task(State(ctx): State<HttpContext>, Path(id): Path<String>) -> Response {
    rest(&ctx, "delete_task", with_id(Map::new(), id), false).await
}

async fn task_action(
    State(ctx): State<HttpContext>,
    Path((id, action)): Path<(String, String)>,
) -> Response {
    let tool = match action.as_str() {
        "complete" => "complete_task",
        "reopen" => "reopen_task",
        "restore" => "restore_task",
        _ => return not_found().await,
    };
    rest(&ctx, tool, with_id(Map::new(), id), false).await
}

async fn list_recurring(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(&ctx, "list_recurring", query_args(query), false).await
}

async fn create_recurring(
    State(ctx): State<HttpContext>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(key) = header_str(&headers, "idempotency-key") {
        args.insert("requestId".into(), Value::String(key));
    }
    rest(&ctx, "create_recurring", args, true).await
}

async fn get_recurring(State(ctx): State<HttpContext>, Path(id): Path<String>) -> Response {
    rest(&ctx, "get_recurring", with_id(Map::new(), id), false).await
}

async fn update_recurring(
    State(ctx): State<HttpContext>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut args = match parse_body(&body) {
        Ok(args) => args,
        Err(response) => return response,
    };
    if let Some(expected) = header_str(&headers, "if-match") {
        args.insert("expectedUpdatedAt".into(), Value::String(expected));
    }
    rest(&ctx, "update_recurring", with_id(args, id), false).await
}

async fn delete_recurring(State(ctx): State<HttpContext>, Path(id): Path<String>) -> Response {
    rest(&ctx, "delete_recurring", with_id(Map::new(), id), false).await
}

async fn recurring_action(
    State(ctx): State<HttpContext>,
    Path((id, action)): Path<(String, String)>,
) -> Response {
    let tool = match action.as_str() {
        "pause" => "pause_recurring",
        "resume" => "resume_recurring",
        _ => return not_found().await,
    };
    rest(&ctx, tool, with_id(Map::new(), id), false).await
}

async fn agenda(
    State(ctx): State<HttpContext>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    rest(&ctx, "get_agenda", query_args(query), false).await
}

async fn labels(State(ctx): State<HttpContext>) -> Response {
    rest(&ctx, "list_labels", Map::new(), false).await
}

// ---- MCP ----

async fn mcp_not_allowed() -> Response {
    let mut response = error_response(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        "本服务不提供 SSE 流，请用 POST 发送 JSON-RPC 消息",
    );
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    response
}

fn rpc_result(id: &Value, result: Value) -> Response {
    axum::Json(json!({ "jsonrpc": "2.0", "id": id, "result": result })).into_response()
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Response {
    axum::Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
        .into_response()
}

fn negotiate_version(requested: Option<&str>) -> &'static str {
    requested
        .and_then(|version| {
            MCP_PROTOCOL_VERSIONS
                .iter()
                .find(|known| **known == version)
        })
        .copied()
        .unwrap_or(MCP_PROTOCOL_VERSIONS[0])
}

async fn mcp(State(ctx): State<HttpContext>, body: Bytes) -> Response {
    let message: Value = match serde_json::from_slice(&body) {
        Ok(message) => message,
        Err(err) => return rpc_error(&Value::Null, -32700, &format!("JSON 解析失败：{}", err)),
    };
    let Value::Object(message) = message else {
        return rpc_error(&Value::Null, -32600, "只支持单条 JSON-RPC 消息");
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // 客户端发来的响应：无需处理。
        return StatusCode::ACCEPTED.into_response();
    };
    let Some(id) = message.get("id").cloned().filter(|id| !id.is_null()) else {
        // 通知（如 notifications/initialized）：不回复内容。
        return StatusCode::ACCEPTED.into_response();
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => {
            if let Some(name) = params
                .pointer("/clientInfo/name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
            {
                *ctx.client_name.lock().unwrap_or_else(|e| e.into_inner()) =
                    name.chars().take(40).collect();
            }
            rpc_result(
                &id,
                json!({
                    "protocolVersion": negotiate_version(params.get("protocolVersion").and_then(Value::as_str)),
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "task-reminder", "title": "任务提醒", "version": ctx.version },
                    "instructions": MCP_INSTRUCTIONS,
                }),
            )
        }
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, json!({ "tools": tools::definitions(&ctx.config()) })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return rpc_error(&id, -32602, "缺少工具名称 name");
            };
            if tools::access_of(name).is_none() {
                return rpc_error(&id, -32602, &format!("没有这个工具：{}", name));
            }
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let client = ctx
                .client_name
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let result = match ctx.call_tool(&client, name, args).await {
                Ok(value) => json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() }],
                    "structuredContent": value,
                    "isError": false,
                }),
                Err(err) => json!({
                    "content": [{ "type": "text", "text": format!("{}（{}）", err.message(), err.code()) }],
                    "structuredContent": err.to_json(),
                    "isError": true,
                }),
            };
            rpc_result(&id, result)
        }
        _ => rpc_error(&id, -32601, &format!("不支持的方法：{}", method)),
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::*;
    use crate::local_api::tools::tests::dispatcher;

    const TOKEN: &str = "trk_test_token";
    const PORT: u16 = 18630;

    fn app(config: LocalApiConfig) -> (Router, Arc<Mutex<Vec<CallRecord>>>) {
        let (dispatcher, _) = dispatcher();
        let records = Arc::new(Mutex::new(Vec::new()));
        let sink = records.clone();
        let ctx = HttpContext::new(
            dispatcher,
            PORT,
            Arc::new(RwLock::new(TOKEN.to_string())),
            Arc::new(RwLock::new(config)),
            Arc::new(move |record| sink.lock().unwrap().push(record)),
            "3.2.3".to_string(),
        );
        (router(ctx), records)
    }

    fn config() -> LocalApiConfig {
        LocalApiConfig {
            enabled: true,
            ..LocalApiConfig::default()
        }
    }

    async fn send(router: &Router, request: axum::http::Request<Body>) -> (StatusCode, Value) {
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, body)
    }

    fn request(method: &str, uri: &str) -> axum::http::request::Builder {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, format!("127.0.0.1:{}", PORT))
    }

    fn authed(method: &str, uri: &str) -> axum::http::request::Builder {
        request(method, uri).header(header::AUTHORIZATION, format!("Bearer {}", TOKEN))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn inventory_routes_follow_scope() {
        // 默认不开放：健康接口不声明，调用被拒。
        let (router, records) = app(config());
        let (_, health) = send(
            &router,
            authed("GET", "/api/v1/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(health["inventoryScope"], "none");
        assert!(health.get("features").is_none());
        let find = || {
            authed("GET", "/api/v1/inventory/find?q=%E6%8A%A4%E7%85%A7")
                .body(Body::empty())
                .unwrap()
        };
        let (status, body) = send(&router, find()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["code"], "forbidden");
        // 开放后：测试后端没有收纳能力，返回 503 unavailable；路由与参数映射正确。
        let (router, _) = app(LocalApiConfig {
            inventory_scope: crate::models::InventoryScope::All,
            ..config()
        });
        let (_, health) = send(
            &router,
            authed("GET", "/api/v1/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(health["features"], json!(["inventory"]));
        let (status, body) = send(&router, find()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["code"], "unavailable");
        for (method, uri) in [
            ("GET", "/api/v1/inventory/spaces"),
            ("GET", "/api/v1/inventory/spaces/s1/items/i1"),
            ("POST", "/api/v1/inventory/spaces/s1/items/move"),
            ("POST", "/api/v1/inventory/spaces/s1/locations"),
        ] {
            let (status, _) = send(&router, authed(method, uri).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
        }
        let (status, _) = send(
            &router,
            authed("POST", "/api/v1/inventory/spaces/s1/items/other")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // 调用记录不写搜索词。
        let records = records.lock().unwrap();
        assert!(records.iter().all(|r| !r.target.contains("护照")));
    }

    #[tokio::test]
    async fn reading_routes_follow_scope() {
        let (router, _) = app(config());
        let overview = || {
            authed("GET", "/api/v1/reading/readers/me/overview")
                .body(Body::empty())
                .unwrap()
        };
        let (status, _) = send(&router, overview()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (router, _) = app(LocalApiConfig {
            inventory_scope: crate::models::InventoryScope::Personal,
            reading_scope: crate::models::ReadingScope::All,
            family_scope: crate::models::FamilyScope::All,
            ..config()
        });
        let (_, health) = send(
            &router,
            authed("GET", "/api/v1/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(health["readingScope"], "all");
        assert_eq!(
            health["features"],
            json!(["inventory", "reading", "family"])
        );
        assert_eq!(health["familyScope"], "all");
        for (method, uri) in [
            ("GET", "/api/v1/family/families"),
            ("GET", "/api/v1/family/agenda?days=3"),
            ("GET", "/api/v1/family/entries?q=x"),
            ("POST", "/api/v1/family/entries"),
            ("PATCH", "/api/v1/family/entries/e1"),
            ("POST", "/api/v1/family/entries/e1/complete"),
            ("DELETE", "/api/v1/family/entries/e1?scope=all"),
            ("GET", "/api/v1/reading/readers"),
            ("GET", "/api/v1/reading/readers/me/overview"),
            ("GET", "/api/v1/reading/readers/r1/stats?year=2026"),
            ("GET", "/api/v1/reading/readers/r1/books?status=reading"),
            ("POST", "/api/v1/reading/readers/r1/books"),
            ("PATCH", "/api/v1/reading/readers/r1/books/b1"),
            ("GET", "/api/v1/reading/readers/r1/logs"),
            ("POST", "/api/v1/reading/readers/r1/logs"),
            ("PATCH", "/api/v1/reading/readers/r1/logs/l1"),
            ("DELETE", "/api/v1/reading/readers/r1/logs/l1"),
            ("GET", "/api/v1/reading/readers/r1/plans"),
            ("POST", "/api/v1/reading/readers/r1/plans"),
            ("PATCH", "/api/v1/reading/readers/r1/plans/p1"),
        ] {
            let (status, body) =
                send(&router, authed(method, uri).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(body["code"], "unavailable");
        }
    }

    #[tokio::test]
    async fn guard_checks_host_origin_and_token() {
        let (router, _) = app(config());
        let (status, body) = send(
            &router,
            request("GET", "/api/v1/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["app"], "task-reminder");
        assert!(body.get("allowWrite").is_none());

        let wrong_host = axum::http::Request::builder()
            .uri("/api/v1/health")
            .header(header::HOST, "evil.example:18630")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&router, wrong_host).await.0, StatusCode::FORBIDDEN);

        let from_page = authed("GET", "/api/v1/tasks")
            .header(header::ORIGIN, "http://127.0.0.1:18630")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&router, from_page).await.0, StatusCode::FORBIDDEN);

        let (status, body) = send(
            &router,
            request("GET", "/api/v1/tasks").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["code"], "unauthorized");

        let (status, body) = send(
            &router,
            authed("GET", "/api/v1/tasks").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["total"], 1);
    }

    #[tokio::test]
    async fn repeated_auth_failures_are_rate_limited() {
        let (router, _) = app(config());
        for _ in 0..MAX_AUTH_FAILURES_PER_MINUTE {
            let bad = request("GET", "/api/v1/tasks")
                .header(header::AUTHORIZATION, "Bearer wrong")
                .body(Body::empty())
                .unwrap();
            assert_eq!(send(&router, bad).await.0, StatusCode::UNAUTHORIZED);
        }
        let bad = request("GET", "/api/v1/tasks").body(Body::empty()).unwrap();
        assert_eq!(send(&router, bad).await.0, StatusCode::TOO_MANY_REQUESTS);
        // 正确的令牌不受影响。
        let ok = authed("GET", "/api/v1/tasks").body(Body::empty()).unwrap();
        assert_eq!(send(&router, ok).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn rest_routes_map_to_tools() {
        let (router, records) = app(config());
        let create = authed("POST", "/api/v1/tasks")
            .header(header::CONTENT_TYPE, "application/json")
            .header("Idempotency-Key", "k1")
            .body(Body::from(r#"{"description":"买菜","priority":1}"#))
            .unwrap();
        let (status, created) = send(&router, create).await;
        assert_eq!(status, StatusCode::CREATED);
        let id = created["id"].as_str().unwrap().to_string();

        let patch = authed("PATCH", &format!("/api/v1/tasks/{}", id))
            .header("If-Match", "\"2000-01-01T00:00:00\"")
            .body(Body::from(r#"{"description":"买水果"}"#))
            .unwrap();
        let (status, body) = send(&router, patch).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "conflict");

        let complete = authed("POST", &format!("/api/v1/tasks/{}/complete", id))
            .body(Body::empty())
            .unwrap();
        let (status, body) = send(&router, complete).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "completed");

        let bad = authed("POST", "/api/v1/tasks")
            .body(Body::from("[1]"))
            .unwrap();
        assert_eq!(send(&router, bad).await.0, StatusCode::BAD_REQUEST);
        let missing = authed("GET", "/api/v1/tasks/none")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&router, missing).await.0, StatusCode::NOT_FOUND);
        let unknown = authed("GET", "/api/v2/anything")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&router, unknown).await.0, StatusCode::NOT_FOUND);

        let records = records.lock().unwrap();
        assert_eq!(records[0].tool, "create_task");
        assert_eq!(records[0].target, "买菜");
        assert_eq!(records[0].client, "REST");
        assert!(!records[1].ok);
    }

    #[tokio::test]
    async fn body_limit_is_enforced() {
        let (router, _) = app(config());
        let huge = format!(r#"{{"description":"{}"}}"#, "x".repeat(MAX_BODY_BYTES + 10));
        let request = authed("POST", "/api/v1/tasks")
            .body(Body::from(huge))
            .unwrap();
        assert_eq!(
            send(&router, request).await.0,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }

    fn rpc(body: Value) -> axum::http::Request<Body> {
        authed("POST", "/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn mcp_lifecycle_and_tools() {
        let (router, records) = app(LocalApiConfig {
            allow_delete: false,
            ..config()
        });
        let (status, init) = send(
            &router,
            rpc(json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "claude-code", "version": "2" } }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "task-reminder");

        let response = router
            .clone()
            .oneshot(rpc(
                json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);

        let (_, list) = send(
            &router,
            rpc(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })),
        )
        .await;
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"create_task") && !names.contains(&"delete_task"));

        let (_, call) = send(
            &router,
            rpc(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "list_tasks", "arguments": { "query": "周报" } } })),
        )
        .await;
        assert_eq!(call["result"]["isError"], false);
        assert_eq!(call["result"]["structuredContent"]["total"], 1);

        // 工具执行失败：结果里 isError 为 true，而不是 JSON-RPC 错误。
        let (_, failed) = send(
            &router,
            rpc(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "delete_task", "arguments": { "id": "a" } } })),
        )
        .await;
        assert_eq!(failed["result"]["isError"], true);
        assert_eq!(failed["result"]["structuredContent"]["code"], "forbidden");

        let (_, unknown) = send(
            &router,
            rpc(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "nope" } })),
        )
        .await;
        assert_eq!(unknown["error"]["code"], -32602);
        let (_, method) = send(
            &router,
            rpc(json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/list" })),
        )
        .await;
        assert_eq!(method["error"]["code"], -32601);
        let (_, batch) = send(
            &router,
            rpc(json!([{ "jsonrpc": "2.0", "id": 7, "method": "ping" }])),
        )
        .await;
        assert_eq!(batch["error"]["code"], -32600);

        let get = authed("GET", "/mcp").body(Body::empty()).unwrap();
        assert_eq!(send(&router, get).await.0, StatusCode::METHOD_NOT_ALLOWED);

        assert_eq!(records.lock().unwrap()[0].client, "claude-code");
    }
}
