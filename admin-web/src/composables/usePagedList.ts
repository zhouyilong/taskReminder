import { reactive, ref, watch, type Ref } from "vue";
import type { PagedResponse } from "../types";
import type { QueryValue } from "../api/client";
import { useToast } from "./useToast";

/**
 * 服务端分页列表：筛选条件变化时回到第 1 页并重新加载；
 * 返回的 `reload` 可在增删改后刷新当前页。
 */
export function usePagedList<T, F extends Record<string, QueryValue>>(
  fetcher: (query: Record<string, QueryValue>) => Promise<PagedResponse<T>>,
  initialFilters: F,
  options: { pageSize?: number; enabled?: Ref<boolean> } = {}
) {
  const toast = useToast();
  const filters = reactive({ ...initialFilters }) as F;
  const items = ref<T[]>([]) as Ref<T[]>;
  const total = ref(0);
  const page = ref(1);
  const pageSize = ref(options.pageSize ?? 20);
  const loading = ref(false);
  let requestSeq = 0;

  async function reload() {
    if (options.enabled && !options.enabled.value) return;
    const seq = ++requestSeq;
    loading.value = true;
    try {
      const result = await fetcher({ ...filters, page: page.value, pageSize: pageSize.value });
      if (seq !== requestSeq) return;
      // 删除最后一页的全部条目后回退一页
      if (result.items.length === 0 && result.total > 0 && page.value > 1) {
        page.value = Math.max(1, Math.ceil(result.total / pageSize.value));
        return reload();
      }
      items.value = result.items;
      total.value = result.total;
    } catch (error) {
      if (seq === requestSeq) toast.error(error);
    } finally {
      if (seq === requestSeq) loading.value = false;
    }
  }

  let debounce: ReturnType<typeof setTimeout> | null = null;
  watch(
    () => ({ ...filters }),
    () => {
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(() => {
        page.value = 1;
        void reload();
      }, 250);
    },
    { deep: true }
  );
  watch([page, pageSize], () => void reload());

  return { filters, items, total, page, pageSize, loading, reload };
}
