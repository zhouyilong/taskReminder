// 主窗口共享的弹窗状态（模块级单例）：确认框、详情、编辑待办、新建与编辑循环提醒、循环提醒的临时提醒。
// 弹窗组件统一挂在 App.vue，各视图只调用这里的打开方法。
import { reactive } from "vue";
import { isSupportedRecurringMode } from "../recurring";
import type { RecurringTask, Task } from "../types";

export type DetailItem = { label: string; value: string };

/** 确认框里的可选勾选项，每次打开都默认不勾选；勾选后说明文字换成 `message`。 */
export type ConfirmOption = { label: string; message: string };

const confirmState = reactive({
  open: false,
  title: "确认删除",
  message: "",
  option: null as ConfirmOption | null,
  checked: false,
  action: null as null | ((checked: boolean) => Promise<void>),
});

const detailState = reactive({
  open: false,
  title: "",
  items: [] as DetailItem[],
});

/** 尚未保存的新待办（如由聊天消息转来），在编辑弹窗中补充后创建。 */
export type TaskDraft = { description: string; stickyContent: string };

const taskEditor = reactive({
  open: false,
  task: null as Task | null,
  draft: null as TaskDraft | null,
});

/** 循环提醒的新建与编辑共用一个弹窗；`task` 为空时是新建。 */
const recurringEditor = reactive({
  open: false,
  task: null as RecurringTask | null,
});

const tempReminderEditor = reactive({
  open: false,
  task: null as RecurringTask | null,
});

/** `action` 的参数是勾选项是否勾上；没有 `option` 时恒为 `false`。 */
const confirmAction = (options: {
  title?: string;
  message: string;
  option?: ConfirmOption;
  action: (checked: boolean) => Promise<void>;
}) => {
  confirmState.title = options.title ?? "确认删除";
  confirmState.message = options.message;
  confirmState.option = options.option ?? null;
  confirmState.checked = false;
  confirmState.action = options.action;
  confirmState.open = true;
};

const closeConfirm = () => {
  confirmState.open = false;
  confirmState.action = null;
};

const runConfirm = async () => {
  const action = confirmState.action;
  try {
    if (action) {
      await action(confirmState.checked);
    }
  } finally {
    closeConfirm();
  }
};

const openDetail = (title: string, items: DetailItem[]) => {
  detailState.title = title;
  detailState.items = items;
  detailState.open = true;
};

const openTaskEditor = (task: Task) => {
  taskEditor.draft = null;
  taskEditor.task = task;
  taskEditor.open = true;
};

const openTaskDraft = (draft: TaskDraft) => {
  taskEditor.task = null;
  taskEditor.draft = draft;
  taskEditor.open = true;
};

const openRecurringEditor = (task: RecurringTask) => {
  if (!isSupportedRecurringMode(task.repeatMode)) {
    alert(`这条循环提醒使用了本版本不支持的模式（${task.repeatMode}），请升级应用后再编辑。`);
    return;
  }
  recurringEditor.task = task;
  recurringEditor.open = true;
};

const openRecurringCreator = () => {
  recurringEditor.task = null;
  recurringEditor.open = true;
};

/** 循环提醒的临时提醒（v2.2.4）只能在列表右键设置，不在新建、编辑表单中。 */
const openTempReminderEditor = (task: RecurringTask) => {
  if (!isSupportedRecurringMode(task.repeatMode)) {
    alert(`这条循环提醒使用了本版本不支持的模式（${task.repeatMode}），请升级应用后再设置。`);
    return;
  }
  tempReminderEditor.task = task;
  tempReminderEditor.open = true;
};

export const useDialogs = () => ({
  confirmState,
  detailState,
  taskEditor,
  recurringEditor,
  tempReminderEditor,
  confirmAction,
  closeConfirm,
  runConfirm,
  openDetail,
  openTaskEditor,
  openTaskDraft,
  openRecurringEditor,
  openRecurringCreator,
  openTempReminderEditor,
});
