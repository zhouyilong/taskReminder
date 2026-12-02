import { describe, expect, it } from "vitest";
import type { PermissionInfo } from "../types";
import { dependentsOf, expandPermissions, groupPermissions, isSubset, validateRoleKey } from "./permissions";

const def = (key: string, group: string, implies: string[] = []): PermissionInfo => ({
  key,
  name: key,
  group,
  description: "",
  implies
});

const DEFS = [
  def("console.access", "系统"),
  def("users.view", "账号", ["console.access"]),
  def("data.view", "数据", ["console.access", "users.view"]),
  def("data.edit", "数据", ["console.access", "users.view", "data.view"])
];

describe("permissions", () => {
  it("expands implications in definition order and drops unknown keys", () => {
    expect(expandPermissions(["data.edit", "bogus"], DEFS)).toEqual([
      "console.access",
      "users.view",
      "data.view",
      "data.edit"
    ]);
  });

  it("finds dependents that block unchecking", () => {
    expect(dependentsOf("data.view", ["data.view", "data.edit"], DEFS)).toEqual(["data.edit"]);
    expect(dependentsOf("data.edit", ["data.view", "data.edit"], DEFS)).toEqual([]);
  });

  it("groups and compares", () => {
    expect(groupPermissions(DEFS).map((g) => g.group)).toEqual(["系统", "账号", "数据"]);
    expect(isSubset(["a"], ["a", "b"])).toBe(true);
    expect(isSubset(["c"], ["a", "b"])).toBe(false);
  });

  it("validates role keys", () => {
    expect(validateRoleKey("operator")).toBeNull();
    expect(validateRoleKey("Ops")).not.toBeNull();
    expect(validateRoleKey("1ops")).not.toBeNull();
  });
});
