import { ref } from "vue";
import { errorMessage } from "../api/client";

export interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  text: string;
}

const toasts = ref<Toast[]>([]);
let seq = 0;

function push(kind: Toast["kind"], text: string, timeout = kind === "error" ? 6000 : 3000) {
  const id = ++seq;
  toasts.value.push({ id, kind, text });
  setTimeout(() => dismiss(id), timeout);
}

function dismiss(id: number) {
  toasts.value = toasts.value.filter((toast) => toast.id !== id);
}

export function useToast() {
  return {
    toasts,
    dismiss,
    success: (text: string) => push("success", text),
    info: (text: string) => push("info", text),
    error: (error: unknown) => push("error", errorMessage(error))
  };
}
