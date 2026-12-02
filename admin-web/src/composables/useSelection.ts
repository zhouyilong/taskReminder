import { computed, ref, watch, type Ref } from "vue";

/** 列表多选：列表刷新后自动丢弃已不在当前页的选中项。 */
export function useSelection<T extends { id: string }>(items: Ref<T[]>) {
  const selected = ref(new Set<string>());

  watch(items, (list) => {
    const ids = new Set(list.map((item) => item.id));
    selected.value = new Set([...selected.value].filter((id) => ids.has(id)));
  });

  const allSelected = computed(() => items.value.length > 0 && items.value.every((item) => selected.value.has(item.id)));
  const ids = computed(() => [...selected.value]);

  function toggle(id: string) {
    const next = new Set(selected.value);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selected.value = next;
  }

  function toggleAll() {
    selected.value = allSelected.value ? new Set() : new Set(items.value.map((item) => item.id));
  }

  function clear() {
    selected.value = new Set();
  }

  return { selected, ids, allSelected, toggle, toggleAll, clear };
}
