// 阅读成长的状态（v3.2.14）：读者列表、当前读者的快照、离线只读缓存与写操作。
// 数据只在云端；每次写入或收到 `reading-changed` 后按读者整体重新拉取快照（数据量小，不做增量）。
// 本机只缓存最近一次加载的结果（子应用本机存储，键带账号）。
import { computed, reactive, shallowRef } from "vue";
import { appStorage, reading, ReadingApiError } from "../../sdk";
import { ymd } from "./logic";
import type {
  ReaderSnapshot,
  ReadingEventPayload,
  ReadingInvite,
  ReadingLog,
  ReadingLogPage,
  ReadingMutation,
  ReadingReader,
  ReadingReaderList,
  ReadingStatus,
  ReadingUser
} from "./types";

export type Phase = "loading" | "local" | "unsupported" | "ready" | "error";

const storage = appStorage("reading");

export const errorText = (error: unknown) =>
  error instanceof Error ? error.message : String(error ?? "操作失败");

export const state = reactive({
  phase: "loading" as Phase,
  status: null as ReadingStatus | null,
  online: true,
  error: "",
  readers: [] as ReadingReader[],
  invites: [] as ReadingInvite[],
  sent: [] as ReadingInvite[],
  currentId: "",
  syncing: false,
  syncedAt: "",
  /** 当前读者按年份另取的记录（年度统计）。 */
  yearLogs: {} as Record<number, ReadingLog[]>
});

/** 当前读者的快照。 */
export const snapshot = shallowRef<ReaderSnapshot | null>(null);

export const today = () => ymd(new Date());

const userKey = () => state.status?.userId ?? "";

const markOffline = (error: unknown) => {
  if (error instanceof ReadingApiError) return false;
  state.online = false;
  return true;
};

const request = <T>(method: "GET" | "POST" | "PATCH" | "DELETE", path: string, body?: unknown) =>
  reading.request<T>(method, path, body);

const saveCache = () => {
  const user = userKey();
  if (!user) return;
  storage.set(`list:${user}`, { readers: state.readers, invites: [], sent: [] });
  if (snapshot.value) storage.set(`snap:${user}:${snapshot.value.reader.id}`, { snapshot: snapshot.value, syncedAt: state.syncedAt });
};

const loadReaders = async () => {
  try {
    const list = await request<ReadingReaderList>("GET", "readers");
    state.readers = list.readers;
    state.invites = list.invites;
    state.sent = list.sent;
    state.online = true;
    saveCache();
  } catch (error) {
    if (!markOffline(error)) throw error;
    const cached = storage.get<ReadingReaderList | null>(`list:${userKey()}`, null);
    if (cached) state.readers = cached.readers;
  }
};

const pickReader = () => {
  const saved = storage.get<string>(`reader:${userKey()}`, "");
  if (state.readers.some(reader => reader.id === saved)) return saved;
  return state.readers[0]?.id ?? "";
};

const loadSnapshot = async (id: string) => {
  const data = await request<ReaderSnapshot>("GET", `readers/${id}/snapshot`);
  if (state.currentId !== id) return;
  snapshot.value = data;
  state.syncedAt = new Date().toISOString();
  state.online = true;
  const index = state.readers.findIndex(reader => reader.id === id);
  if (index >= 0) state.readers.splice(index, 1, data.reader);
  saveCache();
};

/** 打开一个读者：先显示本机缓存，再从服务端加载最新数据。 */
export const openReader = async (id: string) => {
  if (!id) return;
  state.currentId = id;
  state.yearLogs = {};
  storage.set(`reader:${userKey()}`, id);
  state.error = "";
  if (snapshot.value?.reader.id !== id) {
    const cached = storage.get<{ snapshot: ReaderSnapshot; syncedAt: string } | null>(`snap:${userKey()}:${id}`, null);
    snapshot.value = cached?.snapshot ?? null;
    state.syncedAt = cached?.syncedAt ?? "";
  }
  state.syncing = true;
  try {
    await loadSnapshot(id);
  } catch (error) {
    if (error instanceof ReadingApiError && error.status === 404) {
      await reloadAll();
    } else if (!markOffline(error)) {
      state.error = errorText(error);
    }
  } finally {
    state.syncing = false;
  }
};

/** 重新拉取读者列表并打开（仍然存在的）当前读者。 */
const reloadAll = async () => {
  await loadReaders();
  const id = state.readers.some(reader => reader.id === state.currentId) ? state.currentId : pickReader();
  if (id !== state.currentId || !snapshot.value) {
    snapshot.value = null;
    await openReader(id);
  } else {
    await loadSnapshot(id).catch(error => markOffline(error));
  }
};

const onChanged = async (payload: ReadingEventPayload | null) => {
  if (state.phase !== "ready") return;
  if (!payload) {
    await reloadAll().catch(() => undefined);
    return;
  }
  if (payload.kind === "invite" || payload.kind === "removed" || payload.kind === "managers") {
    await loadReaders().catch(() => undefined);
    if (payload.kind === "removed" && payload.readerId === state.currentId) {
      snapshot.value = null;
      await openReader(pickReader());
      return;
    }
  }
  if (payload.readerId && payload.readerId === state.currentId) {
    if (payload.kind === "data" && snapshot.value && snapshot.value.reader.version >= payload.version) return;
    await loadSnapshot(payload.readerId).catch(error => markOffline(error));
  }
};

let unlisten: (() => void) | null = null;

/** 初始化：判断模式与服务端能力，加载读者列表并打开上次的读者。 */
export const init = async () => {
  state.phase = "loading";
  state.error = "";
  try {
    const status = await reading.status();
    if (state.status && state.status.userId !== status.userId) {
      snapshot.value = null;
      state.currentId = "";
    }
    state.status = status;
    if (!status.cloud) {
      state.phase = "local";
      return;
    }
    if (status.online && !status.supported) {
      state.phase = "unsupported";
      return;
    }
    state.online = status.online;
    await loadReaders();
    if (!unlisten) unlisten = await reading.onChanged(payload => void onChanged(payload));
    state.phase = "ready";
    await openReader(state.readers.some(r => r.id === state.currentId) ? state.currentId : pickReader());
  } catch (error) {
    state.error = errorText(error);
    state.phase = "error";
  }
};

export const dispose = () => {
  unlisten?.();
  unlisten = null;
};

// ---------- 派生 ----------

export const readonly = computed(() => !state.online);
export const current = computed(() => snapshot.value?.reader ?? state.readers.find(r => r.id === state.currentId) ?? null);
export const isOwner = computed(() => current.value?.myRole === "owner");
export const myId = computed(() => state.status?.userId ?? "");
/** 读者显示名：本人读者在自己这里叫“我”。 */
export const readerLabel = (reader: ReadingReader) => (reader.selfUserId && reader.selfUserId === myId.value ? "我" : reader.name);

// ---------- 写操作（成功后重新拉取当前读者） ----------

const afterWrite = async (readerId: string, mutation?: ReadingMutation) => {
  if (readerId !== state.currentId) return;
  if (mutation && snapshot.value && snapshot.value.reader.version >= mutation.version) return;
  await loadSnapshot(readerId);
};

export const write = async (method: "POST" | "PATCH" | "DELETE", path: string, body?: unknown) => {
  const readerId = state.currentId;
  const mutation = await request<ReadingMutation>(method, `readers/${readerId}/${path}`, body);
  await afterWrite(readerId, mutation);
  return mutation;
};

export const createReader = async (body: { id: string; name: string; color: string; birthYear: number | null }) => {
  const reader = await request<ReadingReader>("POST", "readers", body);
  await loadReaders();
  await openReader(reader.id);
  return reader;
};

export const updateReader = async (id: string, body: Record<string, unknown>) => {
  await request<ReadingReader>("PATCH", `readers/${id}`, body);
  await loadReaders();
  if (id === state.currentId) await loadSnapshot(id);
};

export const deleteReader = async (id: string) => {
  await request<null>("DELETE", `readers/${id}`);
  storage.remove(`snap:${userKey()}:${id}`);
  snapshot.value = null;
  await loadReaders();
  await openReader(pickReader());
};

export const searchUsers = (q: string, readerId?: string) =>
  request<ReadingUser[]>("GET", `users?q=${encodeURIComponent(q)}${readerId ? `&readerId=${readerId}` : ""}`);

export const inviteManagers = async (readerId: string, userIds: string[]) => {
  await request<ReadingInvite[]>("POST", `readers/${readerId}/invites`, { userIds });
  await loadSnapshot(readerId);
};

export const requestPlanFor = async (userId: string) => {
  const invite = await request<ReadingInvite>("POST", "plan-requests", { userId });
  await loadReaders();
  return invite;
};

export const acceptInvite = async (id: string) => {
  const reader = await request<ReadingReader>("POST", `invites/${id}/accept`);
  await loadReaders();
  await openReader(reader.id);
};

export const declineInvite = async (id: string) => {
  await request<null>("POST", `invites/${id}/decline`);
  await loadReaders();
};

export const cancelInvite = async (id: string) => {
  await request<null>("DELETE", `invites/${id}`);
  await loadReaders();
  if (state.currentId) await loadSnapshot(state.currentId).catch(() => undefined);
};

export const removeManager = async (readerId: string, userId: string) => {
  await request<null>("DELETE", `readers/${readerId}/managers/${userId}`);
  if (userId === myId.value) {
    snapshot.value = null;
    await loadReaders();
    await openReader(pickReader());
  } else {
    await loadSnapshot(readerId);
  }
};

/** 某一年的全部记录（快照只带最近 400 天，更早的年份另取）。 */
export const loadYear = async (year: number) => {
  const readerId = state.currentId;
  const since = snapshot.value?.logsSince ?? "";
  if (since && `${year}-01-01` >= since) {
    state.yearLogs = { ...state.yearLogs, [year]: snapshot.value!.logs.filter(log => log.readOn.startsWith(`${year}-`)) };
    return;
  }
  const page = await request<ReadingLogPage>("GET", `readers/${readerId}/logs?year=${year}`);
  if (state.currentId === readerId) state.yearLogs = { ...state.yearLogs, [year]: page.logs };
};
