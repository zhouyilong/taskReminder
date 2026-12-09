import type { ApiErrorBody } from "../types";

/** 云端服务接口前缀（构建时 `VITE_API_BASE_URL`，默认同源 `/api/v1`）。 */
export const API_BASE = (import.meta.env.VITE_API_BASE_URL || "/api/v1").replace(/\/+$/, "");

export class ApiError extends Error {
  constructor(
    public readonly status: number,
    public readonly code: string,
    message: string
  ) {
    super(message);
    this.name = "ApiError";
  }
}

export type QueryValue = string | number | boolean | null | undefined;

/** 生成查询字符串：忽略 `undefined` / `null` / 空字符串。 */
export function buildQuery(params: Record<string, QueryValue> = {}): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === null || value === "") continue;
    search.append(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : "";
}

export interface RequestOptions {
  query?: Record<string, QueryValue>;
  body?: unknown;
  /** 不自动附带令牌（登录、续期）。 */
  anonymous?: boolean;
  /** 返回原始 Response（下载文件）。 */
  raw?: boolean;
}

/** 由 useAuth 注入：获取当前访问令牌、遇 401 时尝试续期一次。 */
export interface AuthBridge {
  token(): string | null;
  refresh(): Promise<boolean>;
  onUnauthorized(): void;
}

let bridge: AuthBridge | null = null;

export function installAuthBridge(next: AuthBridge) {
  bridge = next;
}

async function parseError(response: Response): Promise<ApiError> {
  let body: Partial<ApiErrorBody> = {};
  try {
    body = await response.json();
  } catch {
    // 非 JSON 错误（如反向代理返回的 502 页面）
  }
  const fallback =
    response.status === 0 || response.status >= 502
      ? "无法连接云端服务，请检查网络或服务状态"
      : `请求失败（HTTP ${response.status}）`;
  return new ApiError(response.status, body.code || "HTTP_ERROR", body.message || fallback);
}

async function send(method: string, path: string, options: RequestOptions, token: string | null) {
  const headers: Record<string, string> = { Accept: "application/json" };
  let body: BodyInit | undefined;
  if (options.body instanceof FormData) {
    body = options.body;
  } else if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
    body = JSON.stringify(options.body);
  }
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    return await fetch(`${API_BASE}${path}${buildQuery(options.query)}`, { method, headers, body });
  } catch {
    throw new ApiError(0, "NETWORK_ERROR", "无法连接云端服务，请检查网络或服务地址");
  }
}

export async function request<T>(method: string, path: string, options: RequestOptions = {}): Promise<T> {
  const useAuth = !options.anonymous && bridge !== null;
  let response = await send(method, path, options, useAuth ? bridge!.token() : null);
  if (response.status === 401 && useAuth) {
    const refreshed = await bridge!.refresh();
    if (refreshed) {
      response = await send(method, path, options, bridge!.token());
    }
    if (response.status === 401) {
      bridge!.onUnauthorized();
    }
  }
  if (!response.ok) {
    throw await parseError(response);
  }
  if (options.raw) {
    return response as unknown as T;
  }
  if (response.status === 204) {
    return undefined as T;
  }
  const text = await response.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

/**
 * 带令牌的原始请求（用于读取 SSE 事件流，v3.2.5）：遇 401 续期一次后重发；返回原始 Response，
 * 调用方自行读取正文。`EventSource` 不能附带 `Authorization` 头，所以用 fetch 读流。
 */
export async function authorizedFetch(path: string, init: RequestInit = {}): Promise<Response> {
  const run = (token: string | null) => {
    const headers = new Headers(init.headers);
    if (token) headers.set("Authorization", `Bearer ${token}`);
    return fetch(`${API_BASE}${path}`, { ...init, headers });
  };
  let response = await run(bridge?.token() ?? null);
  if (response.status === 401 && bridge) {
    if (await bridge.refresh()) response = await run(bridge.token());
    if (response.status === 401) bridge.onUnauthorized();
  }
  if (!response.ok) throw await parseError(response);
  return response;
}

/** 统一的错误文案。 */
export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}
