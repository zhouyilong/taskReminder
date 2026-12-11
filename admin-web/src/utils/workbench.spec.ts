import { describe, expect, it } from "vitest";
import type { AdminWorkbenchApp } from "../types";
import {
  addKeyword,
  batchSummary,
  categoryName,
  diffPatch,
  filterApps,
  formFromApp,
  isValidCategoryKey,
  patchIsEmpty,
  validateForm
} from "./workbench";
import { WORKBENCH_COLORS, WORKBENCH_ICON_KEYS } from "./workbenchIcons";

const app = (key: string, extra: Partial<AdminWorkbenchApp> = {}): AdminWorkbenchApp => ({
  key,
  kind: "builtin",
  name: key,
  description: "",
  keywords: [],
  category: "dev",
  icon: "braces",
  color: "violet",
  sortOrder: 0,
  featured: false,
  minClientVersion: "3.2.8",
  published: true,
  builtin: true,
  updatedAt: "2026-12-10T00:00:00+00:00",
  updatedBy: null,
  ...extra
});

describe("工作台应用管理", () => {
  it("与桌面端共用图标库与色板", () => {
    expect(WORKBENCH_ICON_KEYS).toContain("braces");
    expect(WORKBENCH_COLORS).toHaveLength(8);
  });

  it("筛选", () => {
    const apps = [app("json-format", { name: "JSON 格式化", keywords: ["gsh"] }), app("random-pick", { published: false, category: "life" })];
    expect(filterApps(apps, "unlisted", "", "")).toHaveLength(1);
    expect(filterApps(apps, "", "life", "")[0].key).toBe("random-pick");
    expect(filterApps(apps, "", "", "GSH")[0].key).toBe("json-format");
    expect(filterApps(apps, "published", "", "random")).toHaveLength(0);
  });

  it("表单校验与差异", () => {
    const original = app("json-format", { name: "JSON 格式化", keywords: ["json"] });
    const form = formFromApp(original);
    expect(patchIsEmpty(diffPatch(original, form))).toBe(true);
    expect(validateForm({ ...form, name: " " })).not.toBeNull();
    expect(validateForm({ ...form, minClientVersion: "3.2" })).not.toBeNull();
    expect(validateForm({ ...form, sortOrder: 1.5 })).not.toBeNull();
    expect(validateForm(form)).toBeNull();
    const patch = diffPatch(original, { ...form, name: " JSON 工具 ", color: "slate", minClientVersion: "" });
    expect(patch).toEqual({ expectedUpdatedAt: original.updatedAt, name: "JSON 工具", color: "slate", minClientVersion: "" });
    expect(addKeyword(["json"], " JSON ")).toEqual(["json"]);
    expect(addKeyword(["json"], "格式化")).toEqual(["json", "格式化"]);
  });

  it("分类与批量", () => {
    expect(isValidCategoryKey("office")).toBe(true);
    expect(isValidCategoryKey("Office")).toBe(false);
    expect(categoryName([{ key: "dev", name: "开发工具", sortOrder: 1, appCount: 1 }], "gone")).toBe("gone（已删除）");
    const apps = [app("a"), app("b", { published: false }), app("c")];
    expect(batchSummary(apps, ["a", "b"], false)).toEqual({ total: 2, changing: 1, names: ["a"] });
  });
});
