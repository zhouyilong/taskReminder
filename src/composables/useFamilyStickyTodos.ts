// 便签集合里的家庭待办（v3.2.27）：内容由后端按“与我有关、没完成、重复的到了当天”算好，这里只负责读取与勾选。
import { onBeforeUnmount, ref, shallowRef } from "vue";
import { api } from "../api";
import { familyTodoKey } from "../familySticky";
import { errorMessage } from "../format";
import { family } from "../workbench/sdk";
import type { FamilyTodoCard } from "../workbench/apps/family/types";

/** 与自己的待办相同：先显示勾与划线，过这么久再提交，期间再点一次撤销。 */
const COMPLETE_DELAY_MS = 900;
const LEAVE_MS = 360;

export const useFamilyStickyTodos = (onError: (message: string) => void) => {
  const items = shallowRef<FamilyTodoCard[]>([]);
  const online = ref(false);
  const multiple = ref(false);
  const checked = ref(new Set<string>());
  const timers = new Map<string, number>();
  const submitting = new Set<string>();
  let seq = 0;

  const load = async () => {
    const current = (seq += 1);
    try {
      const next = await api.familyStickyTodos();
      if (current !== seq) return;
      items.value = next.items;
      online.value = next.online;
      multiple.value = next.multiple;
    } catch (error) {
      console.warn("[todo-sticky] 读取家庭待办失败", error);
    }
  };

  const setChecked = (key: string, value: boolean) => {
    const next = new Set(checked.value);
    if (value) next.add(key);
    else next.delete(key);
    checked.value = next;
  };

  const finish = async (item: FamilyTodoCard) => {
    const key = familyTodoKey(item);
    timers.delete(key);
    submitting.add(key);
    try {
      await family.request("POST", `spaces/${item.spaceId}/entries/${item.entryId}/complete`, {
        occurrence: item.occurrence,
        done: true
      });
      await load();
      // 划线保持到淡出动画结束。
      window.setTimeout(() => setChecked(key, false), LEAVE_MS);
    } catch (error) {
      setChecked(key, false);
      onError(`标记完成失败：${errorMessage(error)}`);
    } finally {
      submitting.delete(key);
    }
  };

  const toggle = (item: FamilyTodoCard) => {
    const key = familyTodoKey(item);
    if (submitting.has(key)) return;
    const timer = timers.get(key);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timers.delete(key);
      setChecked(key, false);
      return;
    }
    setChecked(key, true);
    timers.set(key, window.setTimeout(() => void finish(item), COMPLETE_DELAY_MS));
  };

  onBeforeUnmount(() => timers.forEach(timer => window.clearTimeout(timer)));

  return { items, online, multiple, checked, load, toggle };
};
