import { describe, expect, it } from "vitest";
import { DEFAULT_PASSWORD_OPTIONS, charsets, clampLength, generatePassword, passwordStrength } from "./logic";

let seed = 7;
const pseudo = (max: number) => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % max;
};

describe("密码生成", () => {
  it("每种字符至少一个、长度正确", () => {
    for (let i = 0; i < 50; i += 1) {
      const password = generatePassword({ ...DEFAULT_PASSWORD_OPTIONS, length: 8 }, pseudo)!;
      expect(password).toHaveLength(8);
      expect(password).toMatch(/[a-z]/);
      expect(password).toMatch(/[A-Z]/);
      expect(password).toMatch(/[0-9]/);
      expect(password).toMatch(/[^a-zA-Z0-9]/);
      expect(password).not.toMatch(/[Il1O0o]/);
    }
    expect(generatePassword({ ...DEFAULT_PASSWORD_OPTIONS, lower: false, upper: false, digits: false, symbols: false }, pseudo)).toBeNull();
    expect(generatePassword({ ...DEFAULT_PASSWORD_OPTIONS, length: 200, symbols: false }, pseudo)).toHaveLength(64);
  });

  it("字符集与强度", () => {
    expect(charsets({ ...DEFAULT_PASSWORD_OPTIONS, excludeAmbiguous: false }).join("")).toContain("0");
    expect(clampLength(2)).toBe(6);
    expect(passwordStrength({ ...DEFAULT_PASSWORD_OPTIONS, length: 8, upper: false, symbols: false }).label).toBe("弱");
    expect(passwordStrength({ ...DEFAULT_PASSWORD_OPTIONS, length: 12 }).label).toBe("强");
    expect(passwordStrength({ ...DEFAULT_PASSWORD_OPTIONS, length: 32 }).label).toBe("很强");
  });
});
