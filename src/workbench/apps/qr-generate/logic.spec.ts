import { describe, expect, it } from "vitest";
import { QR_MAX_BYTES, checkQrText, qrSvgMarkup } from "./logic";

describe("二维码生成", () => {
  it("容量检查", () => {
    expect(checkQrText("https://example.com")).toEqual({ ok: true, bytes: 19 });
    expect(checkQrText("  ").ok).toBe(false);
    expect(checkQrText("中".repeat(QR_MAX_BYTES)).ok).toBe(false);
  });

  it("SVG 文本", () => {
    expect(qrSvgMarkup(25, "M0 0h1v1h-1z", 512)).toContain('width="512"');
    expect(qrSvgMarkup(25, "M0 0h1v1h-1z", 512)).toContain('viewBox="0 0 25 25"');
  });
});
