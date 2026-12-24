// 家庭日历的状态（v3.2.27）：内容取自后端的本机镜像（离线也能看），写入直接请求服务端，成功后镜像已经更新。
import { computed, reactive, ref, shallowRef } from "vue";
import { appStorage, family, FamilyApiError, inventory } from "../../sdk";
import type { InventoryInvite, InventorySpace, InventorySpaceList, InventoryUserHit } from "../inventory/types";
import { hm, ymd } from "./logic";
import type {
  DeleteScope,
  EntryPatch,
  FamilyActivityPage,
  FamilyBoard,
  FamilyEntry,
  FamilyMutation,
  FamilyPerson,
  FamilyState
} from "./types";
import type { EntryFields } from "./logic";

export type Phase = "loading" | "local" | "unsupported" | "unreachable" | "empty" | "ready";

const storage = appStorage("family");

const data = shallowRef<FamilyState | null>(null);
export const state = reactive({
  currentId: "",
  spaces: [] as InventorySpace[],
  invites: [] as InventoryInvite[],
  /** 家庭列表与邀请取到过（引导页据此显示）。 */
  spacesLoaded: false
});
/** 内容每变一次加一：日历据此重新展开，动态据此重新拉取。 */
export const version = ref(0);

const clock = ref(Date.now());
export const now = computed(() => new Date(clock.value));
export const today = computed(() => ymd(now.value));
export const nowTime = computed(() => hm(now.value));

export const status = computed(() => data.value?.status ?? null);
export const boards = computed(() => data.value?.boards ?? []);
export const muted = computed(() => data.value?.muted ?? []);
export const board = computed<FamilyBoard | null>(
  () => boards.value.find(item => item.spaceId === state.currentId) ?? boards.value[0] ?? null
);
export const readonly = computed(() => !status.value?.online);

export const phase = computed<Phase>(() => {
  const current = status.value;
  if (!current) return "loading";
  if (!current.cloud) return "local";
  if (boards.value.length) return "ready";
  if (current.supported === false) return "unsupported";
  if (current.checked && current.supported) return "empty";
  return current.online ? "loading" : "unreachable";
});

const entryMap = computed(() => new Map((board.value?.entries ?? []).map(entry => [entry.id, entry])));
export const entryOf = (id: string) => entryMap.value.get(id);
const personMap = computed(() => new Map((board.value?.people ?? []).map(person => [person.id, person])));
export const personOf = (id: string | null | undefined): FamilyPerson | undefined => (id ? personMap.value.get(id) : undefined);
export const peopleOf = (entry: Pick<FamilyEntry, "people">) => entry.people.flatMap(id => personOf(id) ?? []);
/** 当前家庭的未完成待办。 */
export const todos = computed(() => (data.value?.todos ?? []).filter(row => row.spaceId === board.value?.spaceId));
export const space = computed(() => state.spaces.find(item => item.id === board.value?.spaceId) ?? null);
export const isOwner = computed(() => space.value?.myRole === "owner");

export const errorText = (error: unknown) =>
  error instanceof Error ? error.message : typeof error === "string" ? error : ((error as { message?: string } | null)?.message ?? "操作失败");

// ---------- 加载 ----------

let loading: Promise<void> | null = null;
let again = false;

/** 从镜像重新读取；同时来的多次请求合并。 */
export const reload = (): Promise<void> => {
  if (loading) {
    again = true;
    return loading;
  }
  loading = (async () => {
    do {
      again = false;
      data.value = await family.state();
      if (!boards.value.some(item => item.spaceId === state.currentId)) {
        const saved = storage.get<string>(`space:${status.value?.userId ?? ""}`, "");
        state.currentId = boards.value.find(item => item.spaceId === saved)?.spaceId ?? boards.value[0]?.spaceId ?? "";
      }
      version.value += 1;
    } while (again);
  })().finally(() => (loading = null));
  return loading;
};

/** 家庭列表、我的角色与收到的邀请（属于物品管理的接口，离线时保留上次的）。 */
export const loadSpaces = async () => {
  if (!status.value?.cloud || !status.value.online || status.value.supported === false) return;
  try {
    const list = await inventory.request<InventorySpaceList>("GET", "spaces");
    state.spaces = list.spaces.filter(item => item.kind === "family");
    state.invites = list.invites;
    state.spacesLoaded = true;
  } catch (error) {
    console.warn("[family] 加载家庭列表失败", error);
  }
};

export const openSpace = (id: string) => {
  state.currentId = id;
  storage.set(`space:${status.value?.userId ?? ""}`, id);
};

let stops: Array<() => void> = [];
let mounted = false;

export const init = async () => {
  mounted = true;
  const keep = async (listening: Promise<() => void>) => {
    try {
      const stop = await listening;
      if (mounted) stops.push(stop);
      else stop();
    } catch (error) {
      console.warn("[family] 监听变化失败", error);
    }
  };
  await keep(
    family.onChanged(spaceId => {
      void reload().then(() => {
        // 连接恢复或家庭列表变化时，邀请与角色也可能变了。
        if (!spaceId) void loadSpaces();
      });
    })
  );
  await keep(family.onMembersChanged(() => void loadSpaces()));
  const timer = setInterval(() => (clock.value = Date.now()), 20_000);
  if (mounted) stops.push(() => clearInterval(timer));
  else clearInterval(timer);
  await reload();
  await loadSpaces();
};

export const dispose = () => {
  mounted = false;
  stops.forEach(stop => stop());
  stops = [];
};

/** 立即重新核对（离线提示与说明页的“重试”）。 */
export const retry = async () => {
  await family.refresh();
  await loadSpaces();
};

/** 日期变了：待办的“今天 / 逾期”与日历要重新算。 */
export const onDayChanged = () => void reload();

export const occurrences = async (from: string, to: string) => {
  const id = board.value?.spaceId;
  return (await family.occurrences(from, to)).filter(row => row.spaceId === id);
};

// ---------- 写入 ----------

const spacePath = (path: string) => `spaces/${board.value?.spaceId ?? ""}/${path}`;

const write = async <T = FamilyMutation>(method: "POST" | "PATCH" | "DELETE", path: string, body?: unknown) => {
  try {
    const result = await family.request<T>(method, spacePath(path), body);
    await reload();
    return result;
  } catch (error) {
    // 内容已被别人删除或改动：后端会补拉，这里先读一遍镜像。
    if (error instanceof FamilyApiError) void reload();
    throw error;
  }
};

export const newId = () => crypto.randomUUID();

export const createEntry = (id: string, fields: EntryFields) => write("POST", "entries", { id, ...fields });
export const updateEntry = (id: string, patch: EntryPatch) => write("PATCH", `entries/${id}`, patch);
/** 只改这一次：拿出来成为一条新的内容。`newEntryId` 由调用方生成，重试时不会重复拿出来。 */
export const splitEntry = (id: string, occurrence: string, newEntryId: string, patch: EntryPatch) =>
  write("POST", `entries/${id}/split`, { occurrence, id: newEntryId, patch });
export const deleteEntry = (id: string, scope: DeleteScope, occurrence: string | null = null) =>
  write("POST", `entries/${id}/delete`, { scope, occurrence });
export const restoreEntry = (id: string, occurrence: string | null = null) => write("POST", `entries/${id}/restore`, { occurrence });
export const completeEntry = (id: string, occurrence: string, done: boolean) =>
  write("POST", `entries/${id}/complete`, { occurrence, done });
export const loadTrash = async () =>
  (await family.request<{ entries: FamilyEntry[] }>("GET", spacePath("trash"))).entries;
export const loadActivities = (before?: number) =>
  family.request<FamilyActivityPage>("GET", spacePath(`activities${before ? `?before=${before}` : ""}`));

export const addPerson = (name: string, color: string) => write("POST", "people", { id: newId(), name, color });
export const updatePerson = (id: string, patch: { name?: string; color?: string }) => write("PATCH", `people/${id}`, patch);
export const removePerson = (id: string) => write("DELETE", `people/${id}`);

// ---------- 家庭与邀请（物品管理的接口） ----------

const waitBoard = async (id: string) => {
  openSpace(id);
  await family.refresh();
  await loadSpaces();
};

export const createFamily = async (name: string) => {
  const created = await inventory.request<InventorySpace>("POST", "spaces", { id: newId(), name, rooms: [], importPersonal: false });
  await waitBoard(created.id);
};
export const acceptInvite = async (id: string) => {
  const joined = await inventory.request<InventorySpace>("POST", `invites/${id}/accept`);
  await waitBoard(joined.id);
};
export const declineInvite = async (id: string) => {
  await inventory.request<null>("POST", `invites/${id}/decline`);
  await loadSpaces();
};
export const searchUsers = (q: string) =>
  inventory.request<InventoryUserHit[]>("GET", `users?q=${encodeURIComponent(q)}&spaceId=${board.value?.spaceId ?? ""}`);
export const sentInvites = () => inventory.request<InventoryInvite[]>("GET", `spaces/${board.value?.spaceId ?? ""}/invites`);
export const inviteUser = (userId: string) =>
  inventory.request<InventoryInvite[]>("POST", `spaces/${board.value?.spaceId ?? ""}/invites`, { userIds: [userId] });
export const cancelInvite = (id: string) => inventory.request<null>("DELETE", `invites/${id}`);
