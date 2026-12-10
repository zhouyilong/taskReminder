import { describe, expect, it } from "vitest";
import { isFinalQrStatus, qrClockSkew, qrSecondsLeft, qrStatusView, qrSvg, supportsQrLogin } from "./qrLogin";

describe("qrLogin", () => {
  it("把二维码矩阵合并成一条路径", () => {
    const svg = qrSvg("taskreminder://qr-login?v=1&code=Ab3dEf6hIj9kLmN0pQrStUvWxYz12345");
    // 版本 ≥ 3（29 模块）+ 两侧各 2 个留白
    expect(svg.size).toBeGreaterThanOrEqual(25);
    expect(svg.path.startsWith("M")).toBe(true);
    // 左上角定位图案从留白之后开始，第一段是 7 个模块宽
    expect(svg.path.startsWith("M2 2h7v1h-7z")).toBe(true);
    expect(svg.path).not.toContain("h0");
  });

  it("计算剩余秒数（按服务端与本机的时钟差换算）", () => {
    const now = Date.parse("2026-12-09T10:00:00Z");
    expect(qrSecondsLeft("2026-12-09T10:01:59.200Z", now)).toBe(119);
    // 服务端快 3 秒：创建时收到“120 秒后过期”
    const skew = qrClockSkew("2026-12-09T10:02:03Z", 120, now);
    expect(skew).toBe(3000);
    expect(qrSecondsLeft("2026-12-09T10:02:03Z", now, skew)).toBe(120);
    expect(qrSecondsLeft("2026-12-09T10:02:03Z", now + 30_000, skew)).toBe(90);
    expect(qrClockSkew("bad", 120, now)).toBe(0);
    expect(qrSecondsLeft("2026-12-09T09:59:00Z", now)).toBe(0);
    expect(qrSecondsLeft(null, now)).toBeNull();
    expect(qrSecondsLeft("bad", now)).toBeNull();
  });

  it("状态文案与遮罩", () => {
    expect(qrStatusView("pending").overlay).toBe("none");
    expect(qrStatusView("scanned", "张三")).toMatchObject({ overlay: "scanned", detail: "扫码账号：张三" });
    expect(qrStatusView("cancelled").overlay).toBe("refresh");
    expect(qrStatusView("expired").title).toBe("二维码已过期");
    expect(isFinalQrStatus("scanned")).toBe(false);
    expect(isFinalQrStatus("expired")).toBe(true);
  });

  it("按健康接口判断是否支持", () => {
    expect(supportsQrLogin({ authFeatures: ["auth.qr"] })).toBe(true);
    expect(supportsQrLogin({})).toBe(false);
    expect(supportsQrLogin(null)).toBe(false);
  });
});
