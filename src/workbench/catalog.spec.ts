import { describe, expect, it } from "vitest";
import type { WorkbenchAppInfo } from "../types";
import {
  MAX_FAVORITES,
  appsInCategory,
  categoryTabs,
  clientSupports,
  moveFavorite,
  nextActiveAfterClose,
  normalizeOpenModes,
  resolveOpenMode,
  normalizeFavorites,
  openAppTab,
  pushRecent,
  resolveFavorites,
  searchApps,
  toggleFavorite,
  visibleApps,
} from "./catalog";
import { WORKBENCH_COLORS, WORKBENCH_ICON_KEYS, iconColor, iconPath } from "./icons";
import { REGISTERED_APP_KEYS } from "./registry";
import coreSource from "../../crates/core/src/workbench.rs?raw";

const app = (key: string, extra: Partial<WorkbenchAppInfo> = {}): WorkbenchAppInfo => ({
  key,
  kind: "builtin",
  name: key,
  description: "",
  keywords: [],
  category: "dev",
  icon: "star",
  color: "blue",
  sortOrder: 0,
  featured: false,
  minClientVersion: null,
  ...extra,
});

const rustList = (name: string) => {
  const block = new RegExp(`pub const ${name}: &\\[&str\\] = &\\[([\\s\\S]*?)\\];`).exec(coreSource)?.[1] ?? "";
  return [...block.matchAll(/"([^"]+)"/g)].map(match => match[1]);
};

describe("工作台目录（v3.2.8）", () => {
  it("图标、颜色、注册表与服务端内置清单一致", () => {
    expect(WORKBENCH_ICON_KEYS).toEqual(rustList("WORKBENCH_ICONS"));
    expect([...WORKBENCH_COLORS]).toEqual(rustList("WORKBENCH_COLORS"));
    const builtinKeys = [...coreSource.matchAll(/BuiltinApp \{\s*key: "([^"]+)"/g)].map(match => match[1]);
    expect(builtinKeys.length).toBeGreaterThan(0);
    expect([...REGISTERED_APP_KEYS].sort()).toEqual([...builtinKeys].sort());
    expect(iconPath("unknown")).toBe(iconPath("star"));
    expect(iconColor("red")).toBe("slate");
  });

  it("版本门槛", () => {
    expect(clientSupports(null, "3.2.7")).toBe(true);
    expect(clientSupports("3.2.8", "3.2.8")).toBe(true);
    expect(clientSupports("3.2.8", "3.10.0")).toBe(true);
    expect(clientSupports("3.2.8", "3.2.7")).toBe(false);
    expect(clientSupports("bad", "3.2.7")).toBe(true);
  });

  it("可见应用、分类标签与搜索", () => {
    const apps = visibleApps(
      [
        app("b", { sortOrder: 2, category: "time" }),
        app("a", { sortOrder: 2, keywords: ["gsh"], description: "格式化 JSON" }),
        app("new", { minClientVersion: "9.0.0" }),
        app("missing"),
        app("link", { kind: "link" }),
        app("orphan", { category: "gone", sortOrder: 9 }),
      ],
      ["a", "b", "new", "link", "orphan"],
      "3.2.8"
    );
    expect(apps.map(item => item.key)).toEqual(["a", "b", "orphan"]);
    const categories = [
      { key: "time", name: "时间", sortOrder: 20 },
      { key: "dev", name: "开发", sortOrder: 10 },
      { key: "life", name: "生活", sortOrder: 30 },
    ];
    expect(categoryTabs(categories, apps)).toEqual([
      { key: "all", name: "全部", count: 3 },
      { key: "dev", name: "开发", count: 1 },
      { key: "time", name: "时间", count: 1 },
      { key: "other", name: "其他", count: 1 },
    ]);
    expect(appsInCategory(apps, categories, "other").map(item => item.key)).toEqual(["orphan"]);
    expect(appsInCategory(apps, categories, "all")).toHaveLength(3);
    expect(searchApps(apps, "GSH").map(item => item.key)).toEqual(["a"]);
    expect(searchApps(apps, "格式 json").map(item => item.key)).toEqual(["a"]);
    expect(searchApps(apps, "  ")).toHaveLength(3);
  });

  it("常用、最近使用与标签", () => {
    const apps = [app("a"), app("b"), app("c")];
    expect(resolveFavorites(["c", "gone", "a"], apps).map(item => item.key)).toEqual(["c", "a"]);
    expect(normalizeFavorites(["a", " a ", "", 3, "b"])).toEqual(["a", "b"]);
    expect(normalizeFavorites(Array.from({ length: 30 }, (_, i) => `k${i}`))).toHaveLength(MAX_FAVORITES);
    expect(toggleFavorite(["a"], "a")).toEqual([]);
    expect(toggleFavorite(["a"], "b")).toEqual(["a", "b"]);
    const full = Array.from({ length: MAX_FAVORITES }, (_, i) => `k${i}`);
    expect(toggleFavorite(full, "x")).toBe(full);
    expect(moveFavorite(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
    expect(moveFavorite(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
    expect(pushRecent(["a", "b", "c", "d", "e", "f"], "c")).toEqual(["c", "a", "b", "d", "e", "f"]);
    expect(pushRecent(["a", "b", "c", "d", "e", "f"], "g")).toEqual(["g", "a", "b", "c", "d", "e"]);
    expect(openAppTab(["a"], "a")).toEqual(["a"]);
    expect(openAppTab(["a", "b", "c", "d", "e", "f"], "g")).toEqual(["b", "c", "d", "e", "f", "g"]);
    expect(nextActiveAfterClose(["a", "b", "c"], "b", "b")).toBe("c");
    expect(nextActiveAfterClose(["a", "b", "c"], "c", "c")).toBe("b");
    expect(nextActiveAfterClose(["a"], "a", "a")).toBeNull();
    expect(nextActiveAfterClose(["a", "b"], "a", "b")).toBe("b");
  });
});

describe("子应用打开方式（v3.2.12）", () => {
  it("物品收纳默认独立窗口，其他应用默认在工作台内", () => {
    expect(resolveOpenMode("inventory", {})).toBe("window");
    expect(resolveOpenMode("json", {})).toBe("tab");
    expect(resolveOpenMode("inventory", { inventory: "tab" })).toBe("tab");
  });

  it("只保留可配置应用的合法值", () => {
    expect(normalizeOpenModes({ inventory: "tab", json: "window", other: 1 })).toEqual({ inventory: "tab" });
    expect(normalizeOpenModes({ inventory: "popup" })).toEqual({});
    expect(normalizeOpenModes(null)).toEqual({});
    expect(normalizeOpenModes(["tab"])).toEqual({});
  });
});
