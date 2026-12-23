// 打开应用后要到达的位置（v3.2.26，模块级单例）：写入后等应用加载完由 `sdk.useOpenTarget` 取走。
// 工作台内的标签直接写入；独立窗口由 `StandaloneTool.vue` 从初始化脚本或 `workbench-open-target` 事件写入。
import { shallowReactive } from "vue";
import type { WorkbenchTarget } from "./attention";

const pending = shallowReactive<Record<string, WorkbenchTarget>>({});

export const requestTarget = (target: WorkbenchTarget) => {
  pending[target.app] = target;
};

export const pendingTarget = <K extends WorkbenchTarget["app"]>(app: K) =>
  (pending[app] ?? null) as Extract<WorkbenchTarget, { app: K }> | null;

export const clearTarget = (app: string) => {
  delete pending[app];
};
