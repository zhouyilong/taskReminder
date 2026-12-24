// 主窗口用的家庭日历数据（v3.2.27，模块级单例）：日历与“今天”页只读叠加，待办可以勾掉。
// 内容取自后端的本机镜像，不发请求；镜像变化时收到 `family-changed`。
import { listen } from "@tauri-apps/api/event";
import { computed, ref, shallowRef, watch, type Ref } from "vue";
import { api } from "../api";
import { copyText } from "../clipboard";
import { familyDayItems, type FamilyDayItem } from "../family";
import { errorMessage, toLocalDateTimeString } from "../format";
import { safeStorage } from "../safeStorage";
import type { WorkbenchTarget } from "../workbench/attention";
import { family } from "../workbench/sdk";
import type { FamilyOccurrenceRow, FamilyState } from "../workbench/apps/family/types";
import { useContextMenu } from "./useContextMenu";
import { useNavigation } from "./useNavigation";
import { useWorkbench } from "./useWorkbench";

const VISIBLE_KEY = "calendarFamily";

const state = shallowRef<FamilyState | null>(null);
/** 每次重新读取后加一，日历据此重新展开。 */
const version = ref(0);
const visible = ref(safeStorage.getItem(VISIBLE_KEY) !== "0");
let started = false;
let seq = 0;

const load = async () => {
  const current = (seq += 1);
  try {
    const next = await api.familyState();
    if (current !== seq) return;
    state.value = next;
    version.value += 1;
  } catch (error) {
    console.warn("[family] 读取家庭日历失败", error);
  }
};

const start = () => {
  if (started) return;
  started = true;
  void load();
  listen("family-changed", () => void load()).catch(error => {
    console.warn("[family] 监听变化失败", error);
  });
};

const boards = computed(() => state.value?.boards ?? []);
const online = computed(() => Boolean(state.value?.status.online));

/** 一段日期内的条目；`enabled` 为假时不读取。 */
const useFamilyDays = (from: Ref<string>, to: Ref<string>, now: Ref<Date>, enabled: Ref<boolean> = ref(true)) => {
  const rows = shallowRef<FamilyOccurrenceRow[]>([]);
  let request = 0;
  watch(
    [version, from, to, enabled],
    async () => {
      const current = (request += 1);
      if (!enabled.value || !boards.value.length) {
        rows.value = [];
        return;
      }
      try {
        const next = await api.familyOccurrences(from.value, to.value);
        if (current === request) rows.value = next;
      } catch (error) {
        console.warn("[family] 展开家庭日历失败", error);
      }
    },
    { immediate: true }
  );
  return computed(() => familyDayItems(rows.value, boards.value, from.value, to.value, toLocalDateTimeString(now.value)));
};

const setVisible = (value: boolean) => {
  visible.value = value;
  safeStorage.setItem(VISIBLE_KEY, value ? "1" : "0");
};

const toggleItem = async (item: FamilyDayItem) => {
  try {
    await family.request("POST", `spaces/${item.spaceId}/entries/${item.entry.id}/complete`, {
      occurrence: item.occurrence,
      done: item.state !== "done"
    });
  } catch (error) {
    alert(`${item.state === "done" ? "取消完成" : "完成"}失败：${errorMessage(error)}`);
  }
  // 失败时也重新读取，让勾选框回到实际状态。
  await load();
};

const targetOf = (item: FamilyDayItem): WorkbenchTarget => ({
  app: "family",
  spaceId: item.spaceId,
  page: "calendar",
  date: item.day,
  entryId: item.entry.id,
  occurrence: item.occurrence
});

/** 按打开方式打开家庭日历并到达指定位置；返回实际的打开方式。 */
export const openFamilyApp = async (target: WorkbenchTarget) => {
  const { load: loadCatalog, openApp } = useWorkbench();
  await loadCatalog();
  const mode = await openApp("family", target);
  if (mode === "tab") useNavigation().navigateTo("workbench");
  else if (!mode) alert("工作台里没有“家庭日历”，可能已被管理员下架");
  return mode;
};

export const useFamily = () => {
  start();
  const { showContextMenu } = useContextMenu();

  const openItem = (item: FamilyDayItem) => openFamilyApp(targetOf(item));
  const openItemMenu = (event: MouseEvent, item: FamilyDayItem) =>
    showContextMenu(event, [
      { label: "在家庭日历中查看", action: () => void openItem(item) },
      ...(item.entry.kind === "todo" && online.value
        ? [{ label: item.state === "done" ? "取消完成" : "标记完成", action: () => void toggleItem(item) }]
        : []),
      { label: "复制标题", action: () => void copyText(item.entry.title) }
    ]);

  return {
    state,
    boards,
    online,
    visible,
    setVisible,
    useFamilyDays,
    toggleItem,
    openItem,
    openItemMenu,
    openFamilyApp
  };
};
