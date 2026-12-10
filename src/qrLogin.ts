// 扫码登录（v3.2.7）的纯函数：二维码矩阵转 SVG 路径、状态文案与倒计时。
// Web 后台经 `admin-web/src/utils/qrLogin.ts` 复用同一份实现。
import { encode } from "uqr";

/** 服务端在健康接口 `authFeatures` 中声明支持扫码登录的标识。 */
export const AUTH_FEATURE_QR_LOGIN = "auth.qr";

export type QrLoginStatus = "pending" | "scanned" | "confirmed" | "cancelled" | "expired";

/** 终态：停止轮询。 */
export const isFinalQrStatus = (status: QrLoginStatus) =>
  status === "confirmed" || status === "cancelled" || status === "expired";

/** 服务端是否支持扫码登录（旧服务端不返回 `authFeatures`）。 */
export const supportsQrLogin = (health: { authFeatures?: string[] } | null | undefined) =>
  Boolean(health?.authFeatures?.includes(AUTH_FEATURE_QR_LOGIN));

export interface QrSvg {
  /** 含留白的边长（模块数），用作 `viewBox`。 */
  size: number;
  /** 所有深色模块合成的一条路径（按行合并连续模块）。 */
  path: string;
}

/** 生成二维码 SVG 路径；纠错等级 M，四周留 `border` 个模块的白边。 */
export function qrSvg(text: string, border = 2): QrSvg {
  const { data, size } = encode(text, { ecc: "M", border });
  const parts: string[] = [];
  data.forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      if (!row[x]) {
        x += 1;
        continue;
      }
      const start = x;
      while (x < row.length && row[x]) x += 1;
      parts.push(`M${start} ${y}h${x - start}v1h-${x - start}z`);
    }
  });
  return { size, path: parts.join("") };
}

/**
 * 服务端时钟比本机快多少毫秒：创建时服务端同时给出过期时间与有效秒数，
 * 用本机收到响应的时刻推算（之后的过期时间都按这个差值换算成本机时间）。
 */
export function qrClockSkew(expiresAt: string, expiresInSeconds: number, receivedAt: number): number {
  const at = Date.parse(expiresAt);
  return Number.isNaN(at) ? 0 : at - (receivedAt + expiresInSeconds * 1000);
}

/** 距过期还有多少秒（不小于 0）；`skew` 为 [`qrClockSkew`] 的结果。没有过期时间时返回 null。 */
export function qrSecondsLeft(expiresAt: string | null | undefined, now: number, skew = 0): number | null {
  if (!expiresAt) return null;
  const at = Date.parse(expiresAt);
  if (Number.isNaN(at)) return null;
  return Math.max(0, Math.floor((at - skew - now) / 1000));
}

export interface QrStatusView {
  /** 主提示。 */
  title: string;
  /** 次要说明。 */
  detail: string;
  /** 二维码上是否盖遮罩（已扫码、已失效）。 */
  overlay: "none" | "scanned" | "refresh";
}

/** 各状态的提示文案。`appName` 为手机端名称。 */
export function qrStatusView(status: QrLoginStatus, scannerName?: string | null, appName = "任务提醒手机 App"): QrStatusView {
  switch (status) {
    case "pending":
      return { title: `用${appName} 扫码登录`, detail: "在手机上打开“扫一扫”，扫描后确认登录", overlay: "none" };
    case "scanned":
      return {
        title: "已扫码，请在手机上确认",
        detail: scannerName ? `扫码账号：${scannerName}` : "在手机上点“确认登录”即可完成",
        overlay: "scanned"
      };
    case "confirmed":
      return { title: "已确认，正在登录…", detail: scannerName ? `登录账号：${scannerName}` : "", overlay: "scanned" };
    case "cancelled":
      return { title: "已在手机上取消登录", detail: "点击二维码重新获取", overlay: "refresh" };
    default:
      return { title: "二维码已过期", detail: "点击二维码重新获取", overlay: "refresh" };
  }
}
