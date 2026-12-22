import { describe, expect, it } from "vitest";
import { DEFAULT_SKIN, parseSkin, SKINS } from "./skin";
import skins from "./skins.css?raw";
import styles from "./styles.css?raw";

const tokensAt = (css: string, start: string) => {
  const from = css.indexOf(start);
  expect(from, start).toBeGreaterThanOrEqual(0);
  const body = css.slice(css.indexOf("{", from) + 1, css.indexOf("\n}", from));
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map(match => [match[1], match[2]]));
};

const root = tokensAt(styles, ":root {");
const light = tokensAt(styles, "\n.light-theme {");
const skinTokens = (key: string, mode: "dark" | "light") =>
  mode === "dark"
    ? tokensAt(skins, `:root[data-skin="${key}"] {`)
    : tokensAt(skins, `:root[data-skin="${key}"].light-theme,`);
/** 某风格某模式下最终生效的令牌。 */
const resolved = (key: string, mode: "dark" | "light") => ({
  ...root,
  ...(mode === "light" ? light : {}),
  ...(key === DEFAULT_SKIN ? {} : skinTokens(key, "dark")),
  ...(mode === "light" && key !== DEFAULT_SKIN ? { ...light, ...skinTokens(key, "light") } : {}),
});

const luminance = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map(i => {
    const value = parseInt(hex.slice(i, i + 2), 16) / 255;
    return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const contrast = (a: string, b: string) => {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
};

describe("配色风格", () => {
  it("默认晴空，不认识的值按默认处理", () => {
    expect(DEFAULT_SKIN).toBe("sky");
    expect([null, "", "future", 3].map(parseSkin)).toEqual(["sky", "sky", "sky", "sky"]);
    expect(SKINS.map(item => parseSkin(item.key))).toEqual(["sky", "teal", "graphite"]);
  });

  const others = SKINS.filter(item => item.key !== DEFAULT_SKIN).map(item => item.key);
  it.each(others)("%s 只覆盖已有令牌，且浅色补齐深色里的全部颜色", key => {
    const dark = skinTokens(key, "dark");
    const lightKeys = Object.keys(skinTokens(key, "light"));
    expect(Object.keys(dark).filter(name => !(name in root))).toEqual([]);
    expect(lightKeys.filter(name => !(name in light))).toEqual([]);
    // 浅色主题本来就会重新定义的令牌，风格改了深色就必须同时改浅色，否则会退回晴空。
    const missing = Object.keys(dark).filter(name => name in light && !lightKeys.includes(name) && !name.startsWith("--sticky-paper"));
    expect(missing).toEqual([]);
  });

  const cases = SKINS.flatMap(item => (["dark", "light"] as const).map(mode => [item.key, mode] as const));
  it.each(cases)("%s %s 的文字对比度不低于 4.5", (key, mode) => {
    const tokens = resolved(key, mode);
    const low: string[] = [];
    const check = (text: string, background: string) => {
      const ratio = contrast(tokens[text], tokens[background]);
      if (!(ratio >= 4.5)) low.push(`${text} / ${background} ${ratio.toFixed(2)}`);
    };
    for (const text of ["--text-title", "--text-base", "--text-muted", "--text-faint", "--primary-text", "--danger-text", "--success-text", "--warning-text", "--violet-text"]) {
      for (const background of ["--bg-surface", "--bg-content", "--bg-muted", "--bg-subtle", "--chrome-bg"]) check(text, background);
    }
    check("--text-on-primary", "--primary");
    check("--nav-active-text", "--nav-active-bg");
    expect(low).toEqual([]);
  });
});
