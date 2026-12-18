// 聊天里点击分享链接（v3.2.23）：记下要打开的链接，由 ChatView 弹出应用内的“打开分享链接”。
import { ref } from "vue";

export const shareRequest = ref<string | null>(null);

export const requestOpenShare = (url: string) => {
  shareRequest.value = url;
};
