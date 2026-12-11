// 工作台应用管理（v3.2.8）的纯函数：筛选、编辑表单与提交差异、校验（与服务端规则一致）。
import type { AdminWorkbenchApp, AdminWorkbenchAppPatch, AdminWorkbenchCategory } from "../types";

export const MAX_APP_NAME = 20;
export const MAX_APP_DESCRIPTION = 60;
export const MAX_KEYWORDS = 10;
export const MAX_CATEGORY_NAME = 10;

export const COLOR_LABELS: Record<string, string> = {
  blue: "蓝",
  violet: "紫",
  green: "绿",
  amber: "琥珀",
  rose: "玫红",
  cyan: "青",
  orange: "橙",
  slate: "石板"
};

export type StatusFilter = "" | "published" | "unlisted";

/** 本地筛选：状态、分类、关键字（名称、key、关键词）。 */
export function filterApps(apps: AdminWorkbenchApp[], status: StatusFilter, category: string, keyword: string) {
  const term = keyword.trim().toLowerCase();
  return apps.filter((app) => {
    if (status === "published" && !app.published) return false;
    if (status === "unlisted" && app.published) return false;
    if (category && app.category !== category) return false;
    if (!term) return true;
    return [app.name, app.key, ...app.keywords].some((value) => value.toLowerCase().includes(term));
  });
}

export interface AppForm {
  name: string;
  description: string;
  keywords: string[];
  category: string;
  icon: string;
  color: string;
  sortOrder: number;
  featured: boolean;
  published: boolean;
  minClientVersion: string;
}

export function formFromApp(app: AdminWorkbenchApp): AppForm {
  return {
    name: app.name,
    description: app.description,
    keywords: [...app.keywords],
    category: app.category,
    icon: app.icon,
    color: app.color,
    sortOrder: app.sortOrder,
    featured: app.featured,
    published: app.published,
    minClientVersion: app.minClientVersion ?? ""
  };
}

/** 加一个关键词：去空白、不区分大小写去重，最多 {@link MAX_KEYWORDS} 个。 */
export function addKeyword(keywords: string[], value: string): string[] {
  const keyword = value.trim();
  if (!keyword || keywords.some((item) => item.toLowerCase() === keyword.toLowerCase())) return keywords;
  return keywords.length >= MAX_KEYWORDS ? keywords : [...keywords, keyword];
}

/** 校验表单；通过时返回 null。 */
export function validateForm(form: AppForm): string | null {
  const name = form.name.trim();
  if (!name || [...name].length > MAX_APP_NAME) return `应用名称需为 1 到 ${MAX_APP_NAME} 个字`;
  if ([...form.description.trim()].length > MAX_APP_DESCRIPTION) return `应用说明最多 ${MAX_APP_DESCRIPTION} 个字`;
  if (form.keywords.some((keyword) => [...keyword].length > 20)) return "每个关键词最多 20 个字";
  if (!Number.isInteger(form.sortOrder) || Math.abs(form.sortOrder) > 9999) return "排序需为 -9999 到 9999 的整数";
  const version = form.minClientVersion.trim();
  if (version && !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) return "最低客户端版本需为合法的版本号，如 3.2.8";
  return null;
}

/** 只提交改过的字段，并带上 `expectedUpdatedAt` 做乐观并发。 */
export function diffPatch(app: AdminWorkbenchApp, form: AppForm): AdminWorkbenchAppPatch {
  const patch: AdminWorkbenchAppPatch = { expectedUpdatedAt: app.updatedAt };
  const before = formFromApp(app);
  if (form.name.trim() !== before.name) patch.name = form.name.trim();
  if (form.description.trim() !== before.description) patch.description = form.description.trim();
  if (form.keywords.join("\n") !== before.keywords.join("\n")) patch.keywords = [...form.keywords];
  if (form.category !== before.category) patch.category = form.category;
  if (form.icon !== before.icon) patch.icon = form.icon;
  if (form.color !== before.color) patch.color = form.color;
  if (form.sortOrder !== before.sortOrder) patch.sortOrder = form.sortOrder;
  if (form.featured !== before.featured) patch.featured = form.featured;
  if (form.published !== before.published) patch.published = form.published;
  if (form.minClientVersion.trim() !== before.minClientVersion) patch.minClientVersion = form.minClientVersion.trim();
  return patch;
}

export const patchIsEmpty = (patch: AdminWorkbenchAppPatch) => Object.keys(patch).every((key) => key === "expectedUpdatedAt");

/** 分类标识：2–32 位小写字母、数字或连字符，以字母开头。 */
export const isValidCategoryKey = (key: string) => /^[a-z][a-z0-9-]{1,31}$/.test(key.trim());

export function categoryName(categories: AdminWorkbenchCategory[], key: string) {
  return categories.find((item) => item.key === key)?.name ?? `${key}（已删除）`;
}

/** 批量操作说明：选中的里面有几个会真的变化。 */
export function batchSummary(apps: AdminWorkbenchApp[], keys: string[], published: boolean) {
  const selected = apps.filter((app) => keys.includes(app.key));
  const changing = selected.filter((app) => app.published !== published);
  return { total: selected.length, changing: changing.length, names: changing.map((app) => app.name) };
}
