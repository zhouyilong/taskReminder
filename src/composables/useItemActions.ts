// 待办、循环提醒、提醒记录的通用操作与右键菜单，供多个视图复用。
import { api } from "../api";
import { copyText } from "../clipboard";
import { markdownToPlainText } from "../markdown";
import { errorMessage, formatAction, formatDateTime, recordDescription } from "../format";
import { canSetTempReminder, canSkipRecurring, describeTempReminder, recurringStatus } from "../recurring";
import { recordTypeLabel } from "../records";
import { priorityLabel, priorityOf } from "../tasks";
import type { FocusMode, RecurringTask, ReminderRecord, Task } from "../types";
import { useAppData } from "./useAppData";
import { useContextMenu } from "./useContextMenu";
import { useDialogs } from "./useDialogs";
import { useFocus } from "./useFocus";
import { useNavigation } from "./useNavigation";

export const useItemActions = () => {
  const { refreshAll } = useAppData();
  const { showContextMenu } = useContextMenu();
  const { confirmAction, openDetail, openTaskEditor, openRecurringEditor, openTempReminderEditor } = useDialogs();

  const toggleTask = async (task: Task) => {
    if (task.status === "COMPLETED") {
      await api.uncompleteTask(task.id);
    } else {
      await api.completeTask(task.id);
    }
    await refreshAll();
  };

  const openTaskStickyNote = async (task: Task) => {
    try {
      await api.openStickyNote({ taskId: task.id });
    } catch (error) {
      console.error("[main] 打开便签卡片失败", error);
      alert(`打开便签卡片失败：${errorMessage(error)}`);
    }
  };

  const confirmDeleteTask = (task: Task, afterDelete?: () => void) => {
    confirmAction({
      message: "确定要删除此任务吗？删除后可在回收站中恢复。",
      action: async () => {
        await api.deleteTask(task.id);
        afterDelete?.();
        await refreshAll();
      },
    });
  };

  const openTaskDetail = (task: Task) => {
    openDetail("任务详情", [
      { label: "标题", value: task.description },
      { label: "描述", value: markdownToPlainText(task.stickyContent) || "-" },
      { label: "状态", value: task.status === "COMPLETED" ? "已完成" : "待办" },
      { label: "创建时间", value: formatDateTime(task.createdAt) },
      { label: "完成时间", value: formatDateTime(task.completedAt) },
      { label: "提醒时间", value: formatDateTime(task.reminderTime) },
      { label: "优先级", value: priorityLabel(priorityOf(task)) },
      { label: "标签", value: task.tags?.length ? task.tags.map(tag => `#${tag}`).join(" ") : "-" },
      { label: "项目", value: task.project || "-" },
      { label: "加急", value: task.urgent ? "是" : "否" },
    ]);
  };

  /** 加急 / 取消加急（v2.2.5）。 */
  const toggleTaskUrgent = async (task: Task) => {
    try {
      await api.setTaskUrgent(task.id, !task.urgent);
    } catch (error) {
      alert(`${task.urgent ? "取消加急" : "加急"}失败：${errorMessage(error)}`);
    }
    await refreshAll();
  };

  const { start: startFocusTimer } = useFocus();
  const { navigateTo } = useNavigation();

  /** 为待办开始番茄钟或正计时（v3.2.2）；正在进行的计时会先结束并记录。 */
  const startFocus = async (task: Task, mode: FocusMode) => {
    await startFocusTimer(mode, task.id);
    navigateTo("focus");
  };

  /** 复制待办标题（v2.2.8）。 */
  const copyTaskTitle = async (task: Task) => {
    if (!(await copyText(task.description))) {
      alert("复制失败");
    }
  };

  const openTaskMenu = (event: MouseEvent, task: Task) => {
    showContextMenu(event, [
      { label: "编辑", action: () => openTaskEditor(task) },
      { label: "复制标题", action: () => copyTaskTitle(task) },
      { label: "打开便签卡片", action: () => openTaskStickyNote(task) },
      { label: task.urgent ? "取消加急" : "加急", action: () => toggleTaskUrgent(task) },
      // 专注计时（v3.2.2）：开始后跳到专注页。
      ...(task.status === "COMPLETED"
        ? []
        : [
            { label: "开始专注（番茄钟）", action: () => startFocus(task, "pomodoro") },
            { label: "开始计时", action: () => startFocus(task, "stopwatch") },
          ]),
      {
        label: task.status === "COMPLETED" ? "取消完成" : "标记完成",
        action: () => toggleTask(task),
      },
      { label: "删除", action: () => confirmDeleteTask(task), danger: true },
    ]);
  };

  const openCompletedMenu = (event: MouseEvent, task: Task) => {
    showContextMenu(event, [
      { label: "查看详情", action: () => openTaskDetail(task) },
      { label: "复制标题", action: () => copyTaskTitle(task) },
      { label: "取消完成", action: () => toggleTask(task) },
      { label: "删除", action: () => confirmDeleteTask(task), danger: true },
    ]);
  };

  const toggleRecurring = async (task: RecurringTask) => {
    try {
      if (task.isPaused) {
        await api.resumeRecurringTask(task.id);
      } else {
        await api.pauseRecurringTask(task.id);
      }
    } catch (error) {
      alert(errorMessage(error));
    }
    await refreshAll();
  };

  const skipRecurring = async (task: RecurringTask) => {
    try {
      await api.skipRecurringOccurrence(task.id);
    } catch (error) {
      console.error("[recurring] 跳过本次失败", error);
    }
    await refreshAll();
  };

  const clearTempReminder = async (task: RecurringTask) => {
    try {
      await api.setRecurringTempReminder(task.id, null, false);
    } catch (error) {
      alert(errorMessage(error));
    }
    await refreshAll();
  };

  const confirmDeleteRecurring = (task: RecurringTask, afterDelete?: () => void) => {
    confirmAction({
      message: "确定要删除此循环提醒吗？删除后可在回收站中恢复。",
      action: async () => {
        await api.deleteRecurringTask(task.id);
        afterDelete?.();
        await refreshAll();
      },
    });
  };

  const openRecurringMenu = (event: MouseEvent, task: RecurringTask) => {
    const temp = describeTempReminder(task);
    showContextMenu(event, [
      { label: "编辑", action: () => openRecurringEditor(task) },
      // 临时提醒（v2.2.4）：固定时间点提醒一次，可替代离它最近的那一次常规提醒。
      ...(canSetTempReminder(task)
        ? [
            { label: temp ? `修改临时提醒（${temp.label.replace(/^临时 /, "")}）` : "临时提醒…", action: () => openTempReminderEditor(task) },
            ...(temp ? [{ label: "取消临时提醒", action: () => clearTempReminder(task) }] : []),
          ]
        : []),
      ...(canSkipRecurring(task)
        ? [{ label: `跳过本次（${formatDateTime(task.nextTrigger)}）`, action: () => skipRecurring(task) }]
        : []),
      // 已结束的提醒（v2.2）不能直接恢复，改结束条件后自动恢复。
      recurringStatus(task) === "ended"
        ? { label: "修改结束条件", action: () => openRecurringEditor(task) }
        : { label: task.isPaused ? "恢复" : "暂停", action: () => toggleRecurring(task) },
      { label: "删除", action: () => confirmDeleteRecurring(task), danger: true },
    ]);
  };

  const openRecordDetail = (record: ReminderRecord) => {
    openDetail("提醒记录详情", [
      { label: "描述", value: recordDescription(record.description) },
      { label: "类型", value: recordTypeLabel(record.type) },
      { label: "触发时间", value: formatDateTime(record.triggerTime) },
      { label: "关闭时间", value: formatDateTime(record.closeTime) },
      { label: "操作", value: formatAction(record.action) },
    ]);
  };

  const confirmDeleteRecords = (ids: string[], afterDelete?: () => void) => {
    if (!ids.length) {
      return;
    }
    confirmAction({
      message: ids.length === 1 ? "确定要删除该记录吗？" : `确定要删除 ${ids.length} 条记录吗？`,
      action: async () => {
        if (ids.length === 1) {
          await api.deleteReminderRecord(ids[0]);
        } else {
          await api.deleteReminderRecords(ids);
        }
        afterDelete?.();
        await refreshAll();
      },
    });
  };

  const openRecordMenu = (event: MouseEvent, record: ReminderRecord) => {
    showContextMenu(event, [
      { label: "查看详情", action: () => openRecordDetail(record) },
      { label: "删除", action: () => confirmDeleteRecords([record.id]), danger: true },
    ]);
  };

  return {
    toggleTask,
    openTaskStickyNote,
    confirmDeleteTask,
    openTaskDetail,
    openTaskMenu,
    openCompletedMenu,
    toggleRecurring,
    confirmDeleteRecurring,
    clearTempReminder,
    openRecurringMenu,
    openRecordDetail,
    confirmDeleteRecords,
    openRecordMenu,
    openTaskEditor,
    openRecurringEditor,
    startFocus,
  };
};
