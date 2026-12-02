import { ref } from "vue";

export interface ConfirmOptions {
  title: string;
  message: string;
  confirmText?: string;
  danger?: boolean;
  /** 需要输入该文本才能确认（如删除账号时输入用户名）。 */
  requireText?: string;
}

interface PendingConfirm extends ConfirmOptions {
  resolve: (ok: boolean) => void;
}

const pending = ref<PendingConfirm | null>(null);

export function useConfirm() {
  function confirm(options: ConfirmOptions): Promise<boolean> {
    pending.value?.resolve(false);
    return new Promise((resolve) => {
      pending.value = { ...options, resolve };
    });
  }

  function settle(ok: boolean) {
    const current = pending.value;
    pending.value = null;
    current?.resolve(ok);
  }

  return { pending, confirm, settle };
}
