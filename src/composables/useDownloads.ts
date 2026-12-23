// 保存文件（v3.2.26，模块级单例）：聊天、收藏、图片查看器与微盘的“保存”“打开文件夹”都经这里，
// 统一显示下载进度、取消与完成提示。进度不跟随消息组件，切换会话后仍在。
import { listen } from "@tauri-apps/api/event";
import { computed, reactive, ref } from "vue";
import { api } from "../api";
import { activeDownloads, findDownload, latestDownload, type DownloadEntry } from "../chatDownloads";
import type { ChatFileSource } from "../types";

export interface DownloadFile {
  sha256: string;
  size: number;
}

export interface DownloadMessage {
  text: string;
  /** 已保存的位置，可以从提示里打开文件夹。 */
  path: string | null;
}

const entries = ref<DownloadEntry[]>([]);
const message = ref<DownloadMessage | null>(null);
/** 本次运行里保存过的位置（按哈希），文件消息据此显示“打开文件夹”。 */
const savedPaths = reactive<Record<string, string>>({});
/** 切换账号后加一，旧账号的下载结果不再提示。 */
let generation = 0;
let listening: Promise<unknown> | null = null;
let messageTimer: ReturnType<typeof setTimeout> | undefined;

const show = (text: string, path: string | null = null) => {
  message.value = { text, path };
  clearTimeout(messageTimer);
  messageTimer = setTimeout(() => (message.value = null), path ? 4000 : 2200);
};

const installListener = () => {
  listening ??= listen<[string, number]>("chat-download-progress", ({ payload: [id, received] }) => {
    const entry = entries.value.find(item => item.id === id);
    if (!entry) return;
    entry.received = received;
    message.value = null;
  }).catch(error => {
    // 监听失败只是没有进度，不影响保存。
    listening = null;
    console.warn("[download] 监听下载进度失败", error);
  });
  return listening;
};

const track = async (
  file: DownloadFile,
  name: string,
  task: (downloadId: string) => Promise<string | null>
): Promise<{ path: string | null; cancelled: boolean }> => {
  if (findDownload(entries.value, file.sha256)) {
    show("这个文件正在保存");
    return { path: null, cancelled: false };
  }
  const id = crypto.randomUUID();
  const started = generation;
  entries.value.push({ id, sha256: file.sha256, name, total: file.size, received: null, cancelling: false });
  try {
    await installListener();
    const path = await task(id);
    const cancelled = !path && Boolean(entries.value.find(entry => entry.id === id)?.cancelling);
    return started === generation ? { path, cancelled } : { path: null, cancelled: false };
  } catch (error) {
    if (started !== generation) return { path: null, cancelled: false };
    throw error;
  } finally {
    entries.value = entries.value.filter(entry => entry.id !== id);
  }
};

/** 另存为：返回保存的位置；没有选位置、已取消或正在下载时为 null，失败时抛出原因。 */
const saveFile = async (source: ChatFileSource, file: DownloadFile, name: string) => {
  const { path, cancelled } = await track(file, name, id => api.chatSaveFile(source, file.sha256, name, id));
  if (path) {
    savedPaths[file.sha256] = path;
    show("已保存", path);
  } else if (cancelled) show("已取消");
  return path;
};

/** 打开文件夹：本机没有时先存到下载目录。 */
const openFolder = async (source: ChatFileSource, file: DownloadFile, name: string) => {
  const { path, cancelled } = await track(file, name, id => api.chatOpenFolder(source, file.sha256, name, id));
  if (cancelled) show("已取消");
  return path;
};

const cancel = async (id: string) => {
  const entry = entries.value.find(item => item.id === id);
  if (!entry || entry.cancelling) return;
  entry.cancelling = true;
  // 已经收完、正在写入时后端返回 false：照常完成。
  const stopped = await api.chatCancelDownload(id).catch(() => false);
  if (!stopped) entry.cancelling = false;
};

/** 切换账号：停掉旧账号的下载并清空进度。 */
const reset = () => {
  generation += 1;
  entries.value.forEach(entry => void api.chatCancelDownload(entry.id).catch(() => undefined));
  entries.value = [];
  message.value = null;
  Object.keys(savedPaths).forEach(key => delete savedPaths[key]);
};

export const useDownloads = () => ({
  entries,
  message,
  savedPaths,
  current: computed(() => latestDownload(entries.value)),
  activeCount: computed(() => activeDownloads(entries.value).length),
  entryOf: (sha256: string | undefined) => (sha256 ? findDownload(entries.value, sha256) : null),
  saveFile,
  openFolder,
  cancel,
  reset
});
