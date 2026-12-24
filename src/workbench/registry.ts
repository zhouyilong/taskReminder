// 工作台内置子应用注册表（v3.2.8）：key → 按需加载的组件。
// 与服务端 `task_reminder_core::workbench::BUILTIN_APPS` 一一对应（单测校验）；
// 服务端目录里有、本机注册表里没有的应用（更新版本客户端才有代码）不显示。
import type { Component } from "vue";
import type { AttentionSource } from "./attention";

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
  family: () => import("./apps/family/FamilyApp.vue"),
};

export const REGISTERED_APP_KEYS = Object.keys(WORKBENCH_APP_LOADERS);

/**
 * 子应用自己的设置项（v3.2.15，可选）：显示在“工作台设置”里该应用那一行的下方。
 * 组件收到 `appKey`，只经 `sdk.ts` 读写本机数据（如 `appStorage`），改动立即生效，不需要“保存”。
 */
export const WORKBENCH_APP_SETTINGS: Partial<Record<string, AppLoader>> = {
  inventory: () => import("../components/workbench/AttentionSetting.vue"),
  reading: () => import("../components/workbench/AttentionSetting.vue"),
  family: () => import("./apps/family/FamilySettings.vue"),
};

/**
 * “今天”页“需要关注”的数据来源（v3.2.26，可选）：只在主窗口、云端模式下由 `useAttention` 创建，
 * 每个账号一个实例；工作台图标的角标也由它的条目数得出。
 */
export const WORKBENCH_ATTENTION: Record<string, (userId: string) => Promise<AttentionSource>> = {
  inventory: async userId => (await import("./apps/inventory/attentionSource")).createInventorySource(userId),
  reading: async userId => (await import("./apps/reading/attentionSource")).createReadingSource(userId),
  family: async userId => (await import("./apps/family/attentionSource")).createFamilySource(userId),
};
