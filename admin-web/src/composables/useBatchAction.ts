import { ref } from "vue";
import type { DataBatchAction, DataBatchResponse } from "../types";
import { BATCH_ACTION_LABELS } from "../utils/labels";
import { useConfirm } from "./useConfirm";
import { useToast } from "./useToast";

/** 批量操作：二次确认（显示影响条数）→ 调用接口 → 提示结果。 */
export function useBatchAction(run: (ids: string[], action: DataBatchAction) => Promise<DataBatchResponse>) {
  const { confirm } = useConfirm();
  const toast = useToast();
  const busy = ref(false);

  async function execute(ids: string[], action: DataBatchAction, noun: string): Promise<boolean> {
    if (!ids.length) return false;
    const actionLabel = BATCH_ACTION_LABELS[action];
    const danger = action === "delete" || action === "purge";
    const ok = await confirm({
      title: `${actionLabel}`,
      message:
        action === "purge"
          ? `将永久删除选中的 ${ids.length} 条${noun}，之后无法从回收站恢复。`
          : `确定对选中的 ${ids.length} 条${noun}执行「${actionLabel}」？修改会实时同步到该账号的桌面端。`,
      confirmText: actionLabel,
      danger
    });
    if (!ok) return false;
    busy.value = true;
    try {
      const { affected } = await run(ids, action);
      toast.success(`${actionLabel}：${affected} 条${affected < ids.length ? `（${ids.length - affected} 条无需处理）` : ""}`);
      return true;
    } catch (error) {
      toast.error(error);
      return false;
    } finally {
      busy.value = false;
    }
  }

  return { busy, execute };
}
