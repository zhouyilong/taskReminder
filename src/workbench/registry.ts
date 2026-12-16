// 工作台内置子应用注册表（v3.2.8）：key → 按需加载的组件。
// 与服务端 `task_reminder_core::workbench::BUILTIN_APPS` 一一对应（单测校验）；
// 服务端目录里有、本机注册表里没有的应用（更新版本客户端才有代码）不显示。
import type { Component } from "vue";

export type AppLoader = () => Promise<{ default: Component }>;

export const WORKBENCH_APP_LOADERS: Record<string, AppLoader> = {
  "workday-calc": () => import("./apps/workday-calc/WorkdayCalcApp.vue"),
  timestamp: () => import("./apps/timestamp/TimestampApp.vue"),
  "json-format": () => import("./apps/json-format/JsonFormatApp.vue"),
  "qr-generate": () => import("./apps/qr-generate/QrGenerateApp.vue"),
  "random-pick": () => import("./apps/random-pick/RandomPickApp.vue"),
  "password-gen": () => import("./apps/password-gen/PasswordGenApp.vue"),
  inventory: () => import("./apps/inventory/InventoryApp.vue"),
  reading: () => import("./apps/reading/ReadingApp.vue"),
  drive: () => import("./apps/drive/DriveApp.vue"),
};

export const REGISTERED_APP_KEYS = Object.keys(WORKBENCH_APP_LOADERS);

/**
 * 子应用自己的设置项（v3.2.15，可选）：显示在“工作台设置”里该应用那一行的下方。
 * 组件只经 `sdk.ts` 读写本机数据（如 `appStorage`），改动立即生效，不需要“保存”。
 */
export const WORKBENCH_APP_SETTINGS: Partial<Record<string, AppLoader>> = {};
