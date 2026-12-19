// 物品管理的线性图标（24 网格、描边绘制）。分类图标键名与 `task_reminder_core::inventory::CATEGORY_ICONS` 一致（单测校验）。

export const CATEGORY_ICON_PATHS: Record<string, string> = {
  shirt: "M8 3 3 6l2 5 3-1v11h8V10l3 1 2-5-5-3c0 2-2 3-4 3S8 5 8 3z",
  cup: "M5 8h12v6a6 6 0 0 1-12 0zM17 10h2a2 2 0 0 1 0 4h-2M8 2v3M12 2v3",
  pill: "M10.5 3.5a5 5 0 0 1 7 7l-7 7a5 5 0 0 1-7-7zM7 7l10 10",
  file: "M6 3h9l4 4v14H6zM14 3v5h5M9 13h7M9 17h5",
  device: "M5 4h14v11H5zM9 19h6M12 15v4",
  tool: "M14 6a4 4 0 0 0 5 5l-9 9-3-3 9-9a4 4 0 0 1-2-2z",
  home: "M3 11l9-7 9 7M5 10v10h14V10",
  sparkle: "M12 3v4M12 17v4M3 12h4M17 12h4M6.5 6.5l2.5 2.5M15 15l2.5 2.5M6.5 17.5 9 15M15 9l2.5-2.5",
  book: "M4 19.5A2.5 2.5 0 0 1 6.5 17H20V3H6.5A2.5 2.5 0 0 0 4 5.5zM4 19.5A2.5 2.5 0 0 0 6.5 22H20v-5",
  toy: "M12 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM7 21v-6a5 5 0 0 1 10 0v6M5 11l2 2M19 11l-2 2",
  gift: "M4 8h16v4H4zM5 12h14v9H5zM12 8v13M12 8S10.5 3 8 4.5 9.5 8 12 8zM12 8s1.5-5 4-3.5S14.5 8 12 8z",
  box: "M21 8l-9-5-9 5v8l9 5 9-5V8zM3 8l9 5 9-5M12 13v8"
};

export const CATEGORY_ICON_KEYS = Object.keys(CATEGORY_ICON_PATHS);

/** 分类图标的色调（按图标固定，界面上一眼区分）。 */
export const CATEGORY_TONES: Record<string, string> = {
  shirt: "rose",
  cup: "amber",
  pill: "rose",
  file: "blue",
  device: "violet",
  tool: "slate",
  home: "green",
  sparkle: "violet",
  book: "cyan",
  toy: "amber",
  gift: "orange",
  box: "slate"
};

export const LOCATION_ICON_PATHS: Record<string, string> = {
  room: "M5 21V4h11v17M3 21h18M13 12h.01",
  furniture: "M4 3h16v18H4zM12 3v18M9 12h.01M15 12h.01",
  container: "M3 4h18v4H3zM5 8v12h14V8M10 12h4",
  area: "M12 3l9 5-9 5-9-5zM3 13l9 5 9-5"
};

export const UI_ICONS = {
  home: "M3 11l9-7 9 7M5 10v10h14V10",
  grid: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
  list: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  bell: "M6 16v-5a6 6 0 0 1 12 0v5l2 2H4zM10 21h4",
  activity: "M3 12h4l3 7 4-14 3 7h4",
  trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
  users: "M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM2 21a7 7 0 0 1 14 0M16 3.5a4 4 0 0 1 0 7.5M22 21a7 7 0 0 0-4-6.3",
  user: "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0",
  search: "M11 18a7 7 0 1 1 0-14 7 7 0 0 1 0 14zM20 20l-4-4",
  zoom: "M11 18a7 7 0 1 1 0-14 7 7 0 0 1 0 14zM20 20l-4-4M11 8v6M8 11h6",
  plus: "M12 5v14M5 12h14",
  minus: "M5 12h14",
  close: "M6 6l12 12M18 6 6 18",
  chevronRight: "M9 6l6 6-6 6",
  chevronDown: "M6 9l6 6 6-6",
  pin: "M12 21s-7-6.2-7-11.5a7 7 0 0 1 14 0C19 14.8 12 21 12 21zM12 12a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z",
  help: "M12 21a9 9 0 1 1 0-18 9 9 0 0 1 0 18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6M12 17h.01",
  edit: "M4 20h4L19 9l-4-4L4 16z",
  todo: "M4 4h16v16H4zM8 12l3 3 5-6",
  move: "M4 12h16M14 6l6 6-6 6",
  check: "M5 12l5 5 9-10",
  image: "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM21 15l-5-5L5 21M8.5 10a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3z",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  export: "M12 3v12M7 10l5 5 5-5M4 21h16",
  offline: "M2 8a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0M12 19h.01M3 3l18 18",
  restore: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  tag: "M3 12V3h9l9 9-9 9zM7.5 7.5h.01",
  cart: "M3 4h2l2.4 11h10.2L20 8H7M9.5 20a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM17 20a1 1 0 1 0 0-2 1 1 0 0 0 0 2z",
  link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
  inbox: "M3 13h5l1.5 3h5L16 13h5M5 5h14l2 8v6H3v-6z"
} as const;

export const categoryIcon = (icon: string | undefined) => CATEGORY_ICON_PATHS[icon ?? ""] ?? CATEGORY_ICON_PATHS.box;
export const categoryTone = (icon: string | undefined) => CATEGORY_TONES[icon ?? ""] ?? "slate";
export const locationIcon = (kind: string) => LOCATION_ICON_PATHS[kind] ?? LOCATION_ICON_PATHS.area;
