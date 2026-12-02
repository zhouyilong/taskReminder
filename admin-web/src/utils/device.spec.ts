import { describe, expect, it } from "vitest";
import { consoleDeviceId, consoleDeviceName, generatePassword } from "./device";

const memoryStorage = () => {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => void map.set(key, value)
  };
};

describe("device", () => {
  it("creates a stable console device id", () => {
    const storage = memoryStorage();
    const first = consoleDeviceId(storage);
    expect(first).toMatch(/^web-console-[0-9a-f]{32}$/);
    expect(first.length).toBeLessThanOrEqual(64);
    expect(consoleDeviceId(storage)).toBe(first);
  });

  it("describes the browser", () => {
    expect(
      consoleDeviceName("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0 Safari/537.36 Edg/131.0")
    ).toBe("Web 管理后台 · Edge / Windows");
    expect(consoleDeviceName("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15 Safari/605.1.15")).toBe(
      "Web 管理后台 · Safari / macOS"
    );
  });

  it("generates passwords of the requested length", () => {
    const password = generatePassword(16);
    expect(password).toHaveLength(16);
    expect(password).not.toMatch(/[0O1lI]/);
  });
});
