// 主窗口共享的数据仓库（模块级单例）：各视图读取同一份列表，写操作后统一刷新。
import { computed, ref } from "vue";
import { api } from "../api";
import { isTodo } from "../tasks";
import type { RecurringTask, ReminderRecord, Task, TimeSession } from "../types";

/** 全部未完成的待办与记事便签（v3.2.5）。 */
const activeTasks = ref<Task[]>([]);
/** 未完成的待办（不含记事便签）：待办、今天、四象限、日历、统计等视图都用它。 */
const tasks = computed(() => activeTasks.value.filter(isTodo));
/** 未完成的记事便签。 */
const noteTasks = computed(() => activeTasks.value.filter(task => !isTodo(task)));
const completedTasks = ref<Task[]>([]);
const recurringTasks = ref<RecurringTask[]>([]);
const reminderRecords = ref<ReminderRecord[]>([]);
/** 计时记录（v3.2.2），按开始时间倒序。 */
const timeSessions = ref<TimeSession[]>([]);
const holidayYears = ref<number[]>([]);
/** 每次刷新后递增，供需要额外加载数据的视图（今天、回收站）监听。 */
const dataVersion = ref(0);

const activeRecurringCount = computed(() => recurringTasks.value.filter(task => !task.isPaused).length);

const refreshAll = async () => {
  const [active, completed, recurring, records, sessions] = await Promise.all([
    api.listActiveTasks(),
    api.listCompletedTasks(),
    api.listRecurringTasks(),
    api.listReminderRecords(),
    // 计时记录读不到（例如浏览器预览没有后端）时不影响其他数据。
    api.listTimeSessions().catch(() => [] as TimeSession[]),
  ]);
  activeTasks.value = active;
  completedTasks.value = completed;
  recurringTasks.value = recurring;
  reminderRecords.value = records;
  timeSessions.value = sessions;
  dataVersion.value += 1;
};

const loadHolidayYears = async () => {
  holidayYears.value = await api.getHolidayYears();
};

export const useAppData = () => ({
  tasks,
  activeTasks,
  noteTasks,
  completedTasks,
  recurringTasks,
  reminderRecords,
  timeSessions,
  holidayYears,
  dataVersion,
  activeRecurringCount,
  refreshAll,
  loadHolidayYears,
});
