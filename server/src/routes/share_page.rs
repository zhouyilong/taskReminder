//! 浏览器打开的微盘分享页（v3.2.23）：`/s/{code}` 返回静态页面，内容经 `/api/v1/shares/{code}` 读取。
//!
//! 页面与脚本打包进二进制；只允许本站脚本与样式、禁止被嵌入、不发 Referer（链接里可能带提取码）。

use axum::{
    extract::{Path, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};

use crate::state::AppState;

const PAGE: &str = include_str!("../../assets/share/index.html");
const SCRIPT: &str = include_str!("../../assets/share/share.js");
const STYLE: &str = include_str!("../../assets/share/share.css");

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; \
                   connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(
    status: StatusCode,
    content_type: &'static str,
    body: &'static str,
    cache: &'static str,
) -> Response {
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    response
}

fn disabled(state: &AppState) -> bool {
    let config = &state.config;
    !(config.chat_enabled && config.drive_enabled && config.drive_share_enabled)
}

pub async fn page(State(state): State<AppState>, Path(_code): Path<String>) -> Response {
    if disabled(&state) {
        return (StatusCode::NOT_FOUND, "分享功能已关闭").into_response();
    }
    respond(StatusCode::OK, "text/html; charset=utf-8", PAGE, "no-cache")
}

pub async fn asset(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    if disabled(&state) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // 资源随服务端版本变化，短时间缓存即可。
    match name.as_str() {
        "share.js" => respond(
            StatusCode::OK,
            "text/javascript; charset=utf-8",
            SCRIPT,
            "public, max-age=600",
        ),
        "share.css" => respond(
            StatusCode::OK,
            "text/css; charset=utf-8",
            STYLE,
            "public, max-age=600",
        ),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
