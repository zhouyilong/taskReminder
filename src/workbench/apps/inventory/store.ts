// 物品管理的状态（v3.2.9）：空间列表、当前空间的快照与按序号增量合并、离线只读缓存、写操作；
// v3.2.24 起快照与增量里多了采购项。
// 数据只在云端；本机只缓存最近一次加载的结果（经后端存到数据目录，按账号分开）。
import { computed, reactive, ref, shallowRef } from "vue";
import { appStorage, inventory, InventoryApiError } from "../../sdk";
import { clearPhotoUrls } from "./photos";
import type {
  InventoryActivityPage,
  InventoryCategory,
  InventoryEventPayload,
  InventoryInvite,
  InventoryItem,
  InventoryLocation,
  InventoryMember,
  InventoryMutation,
  InventoryPurchase,
  InventorySnapshot,
  InventorySpace,
  InventorySpaceList,
  InventoryStatus,
  InventoryTrash,
  InventoryUserHit,
  ItemDraft,
  PurchaseDraft,
  PurchaseFamilyTodo,
  ReceiveEntry
} from "./types";

/** 服务端支持采购（v3.2.24）。 */
export const PURCHASE_FEATURE = "inventory.purchase";
/** 服务端支持把采购发到家庭待办（v3.2.28）。 */
export const PURCHASE_FAMILY_FEATURE = "inventory.purchase_family";

export type Phase = "loading" | "local" | "unsupported" | "ready" | "error";

const storage = appStorage("inventory");

interface SpaceData {
  space: InventorySpace;
  members: InventoryMember[];
  seq: number;
  locations: Map<string, InventoryLocation>;
  categories: Map<string, InventoryCategory>;
  items: Map<string, InventoryItem>;
  purchases: Map<string, InventoryPurchase>;
}

/** 把一批行合并进表：有墓碑的删除，其余按序号新者为准。 */
export const mergeRows = <T extends { id: string; seq: number; deletedAt: string | null }>(
  table: Map<string, T>,
  rows: T[] | undefined
) => {
  for (const row of rows ?? []) {
    const current = table.get(row.id);
    if (current && current.seq > row.seq) continue;
    if (row.deletedAt) table.delete(row.id);
    else table.set(row.id, row);
  }
};

const toData = (snapshot: InventorySnapshot): SpaceData => {
  const data: SpaceData = {
    space: snapshot.space,
    members: snapshot.members,
    seq: snapshot.seq,
    locations: new Map(),
    categories: new Map(),
    items: new Map(),
    purchases: new Map()
  };
  mergeRows(data.locations, snapshot.locations);
  mergeRows(data.categories, snapshot.categories);
  mergeRows(data.items, snapshot.items);
  mergeRows(data.purchases, snapshot.purchases);
  return data;
};

const toSnapshot = (data: SpaceData): InventorySnapshot => ({
  space: data.space,
  members: data.members,
  seq: data.seq,
  locations: [...data.locations.values()],
  categories: [...data.categories.values()],
  items: [...data.items.values()],
  purchases: [...data.purchases.values()]
});

const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error ?? "操作失败"));

const state = reactive({
  phase: "loading" as Phase,
  status: null as InventoryStatus | null,
  online: true,
  error: "",
  spaces: [] as InventorySpace[],
  invites: [] as InventoryInvite[],
  currentId: "",
  /** 正在从服务端加载当前空间。 */
  syncing: false,
  /** 最后一次成功同步的时间（离线时显示）。 */
  syncedAt: "",
  /** 服务端支持采购（v3.2.24）；离线时用上次的结果。 */
  purchase: false,
  /** 服务端支持把采购发到家庭待办（v3.2.28）；离线时用上次的结果。 */
  purchaseFamily: false
});

/** 当前空间的数据；`version` 每次合并都加一，驱动计算属性重新计算。 */
const current = shallowRef<SpaceData | null>(null);
const version = ref(0);
const touch = () => (version.value += 1);

let saveTimer: ReturnType<typeof setTimeout> | null = null;
const scheduleSave = () => {
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    saveTimer = null;
    const data = current.value;
    if (!data) return;
    const payload = JSON.stringify({ snapshot: toSnapshot(data), syncedAt: state.syncedAt });
    void inventory.cacheSave(`space-${data.space.id}`, payload).catch(() => undefined);
  }, 800);
};

const userKey = () => state.status?.userId ?? "";

const rememberSpace = (id: string) => storage.set(`space:${userKey()}`, id);

const pickSpace = () => {
  const saved = storage.get<string>(`space:${userKey()}`, "");
  if (state.spaces.some(space => space.id === saved)) return saved;
  return state.spaces.find(space => space.kind === "family")?.id ?? state.spaces[0]?.id ?? "";
};

const request = <T>(method: "GET" | "POST" | "PATCH" | "PUT" | "DELETE", path: string, body?: unknown) =>
  inventory.request<T>(method, path, body);

const markOffline = (error: unknown) => {
  if (error instanceof InventoryApiError) return false;
  state.online = false;
  return true;
};

// ---------- 加载 ----------

const loadSpaces = async () => {
  try {
    const list = await request<InventorySpaceList>("GET", "spaces");
    state.spaces = list.spaces;
    state.invites = list.invites;
    state.online = true;
    void inventory.cacheSave("spaces", JSON.stringify(list)).catch(() => undefined);
    return true;
  } catch (error) {
    if (!markOffline(error)) throw error;
    const cached = await inventory.cacheLoad("spaces").catch(() => null);
    if (cached) {
      const list = JSON.parse(cached) as InventorySpaceList;
      state.spaces = list.spaces;
      state.invites = [];
    }
    return false;
  }
};

const loadCachedSpace = async (id: string) => {
  const cached = await inventory.cacheLoad(`space-${id}`).catch(() => null);
  if (!cached) return false;
  try {
    const parsed = JSON.parse(cached) as { snapshot: InventorySnapshot; syncedAt?: string };
    if (state.currentId !== id) return false;
    current.value = toData(parsed.snapshot);
    state.syncedAt = parsed.syncedAt ?? "";
    touch();
    return true;
  } catch {
    return false;
  }
};

const loadSnapshot = async (id: string) => {
  const snapshot = await request<InventorySnapshot>("GET", `spaces/${id}/snapshot`);
  if (state.currentId !== id) return;
  current.value = toData(snapshot);
  state.syncedAt = new Date().toISOString();
  state.online = true;
  updateSpaceSummary(snapshot.space);
  touch();
  scheduleSave();
};

const updateSpaceSummary = (space: InventorySpace) => {
  const index = state.spaces.findIndex(s => s.id === space.id);
  if (index >= 0) state.spaces.splice(index, 1, space);
};

/** 打开一个空间：先显示本机缓存，再从服务端加载最新数据。 */
const openSpace = async (id: string) => {
  if (!id) return;
  state.currentId = id;
  rememberSpace(id);
  state.error = "";
  if (current.value?.space.id !== id) {
    current.value = null;
    touch();
    await loadCachedSpace(id);
  }
  state.syncing = true;
  try {
    await loadSnapshot(id);
  } catch (error) {
    if (!markOffline(error)) state.error = errorText(error);
  } finally {
    state.syncing = false;
  }
};

/** 按序号补拉当前空间；游标过期（410）时重新加载快照。 */
const refresh = async () => {
  const data = current.value;
  if (!data) return;
  const id = data.space.id;
  try {
    const changes = await request<InventorySnapshot>("GET", `spaces/${id}/changes?after=${data.seq}`);
    if (current.value?.space.id !== id) return;
    applyChanges(changes);
    state.online = true;
    state.syncedAt = new Date().toISOString();
  } catch (error) {
    if (error instanceof InventoryApiError && error.status === 410) {
      await loadSnapshot(id);
    } else if (error instanceof InventoryApiError && error.status === 404) {
      // 已被移出或家庭已解散。
      await loadSpaces();
      await openSpace(pickSpace());
    } else {
      markOffline(error);
    }
  }
};

const applyChanges = (changes: InventorySnapshot) => {
  const data = current.value;
  if (!data) return;
  mergeRows(data.locations, changes.locations);
  mergeRows(data.categories, changes.categories);
  mergeRows(data.items, changes.items);
  mergeRows(data.purchases, changes.purchases);
  data.members = changes.members;
  data.space = changes.space;
  data.seq = Math.max(data.seq, changes.seq);
  updateSpaceSummary(changes.space);
  touch();
  scheduleSave();
};

const applyMutation = (mutation: InventoryMutation) => {
  const data = current.value;
  if (!data) return;
  mergeRows(data.locations, mutation.locations);
  mergeRows(data.categories, mutation.categories);
  mergeRows(data.items, mutation.items);
  mergeRows(data.purchases, mutation.purchases);
  // 只有本次写入紧接着本机序号时才前移游标，否则留给 SSE 通知后的补拉（不漏别人的改动）。
  if (mutation.seq === data.seq + 1) data.seq = mutation.seq;
  touch();
  scheduleSave();
};

let unlisten: (() => void) | null = null;

/** 初始化：判断模式与服务端能力，加载空间列表并打开上次的空间。 */
const init = async () => {
  state.phase = "loading";
  state.error = "";
  try {
    const status = await inventory.status();
    if (state.status && state.status.userId !== status.userId) {
      clearPhotoUrls();
      current.value = null;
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
    const purchaseKey = `purchase:${status.userId}`;
    const purchaseFamilyKey = `purchaseFamily:${status.userId}`;
    if (status.online) {
      state.purchase = (status.features ?? []).includes(PURCHASE_FEATURE);
      state.purchaseFamily = (status.features ?? []).includes(PURCHASE_FAMILY_FEATURE);
      storage.set(purchaseKey, state.purchase);
      storage.set(purchaseFamilyKey, state.purchaseFamily);
    } else {
      state.purchase = storage.get(purchaseKey, false);
      state.purchaseFamily = storage.get(purchaseFamilyKey, false);
    }
    if (status.online) await loadSpaces();
    else {
      const cached = await inventory.cacheLoad("spaces").catch(() => null);
      if (cached) state.spaces = (JSON.parse(cached) as InventorySpaceList).spaces;
    }
    if (!state.spaces.length) {
      state.phase = status.online ? "error" : "error";
      state.error = status.online ? "加载空间失败" : "离线，且本机没有缓存的数据";
      return;
    }
    state.phase = "ready";
    await openSpace(pickSpace());
    if (!unlisten) unlisten = await inventory.onChanged(onEvent);
  } catch (error) {
    state.phase = "error";
    state.error = errorText(error);
  }
};

const onEvent = (payload: InventoryEventPayload | null) => {
  if (state.phase !== "ready") return;
  if (!payload) {
    void loadSpaces().then(() => refresh());
    return;
  }
  if (payload.kind === "invite" || payload.kind === "members" || payload.kind === "removed") {
    void loadSpaces().then(async () => {
      if (payload.kind === "removed" && payload.spaceId === state.currentId) {
        await openSpace(pickSpace());
      } else if (payload.spaceId === state.currentId) {
        await refresh();
      }
    });
    return;
  }
  if (payload.spaceId === state.currentId && (!current.value || payload.seq > current.value.seq)) {
    void refresh();
  }
};

const dispose = () => {
  unlisten?.();
  unlisten = null;
};

// ---------- 写操作 ----------

const spacePath = (path: string) => `spaces/${state.currentId}/${path}`;

const mutate = async (method: "POST" | "PATCH" | "DELETE", path: string, body?: unknown) => {
  const mutation = await request<InventoryMutation>(method, spacePath(path), body);
  applyMutation(mutation);
  return mutation;
};

const actions = {
  createItem: (draft: ItemDraft) => mutate("POST", "items", draft),
  updateItem: (id: string, patch: ItemDraft) => mutate("PATCH", `items/${id}`, patch),
  batchItems: (body: Record<string, unknown>) => mutate("POST", "items/batch", body),
  deleteItems: (ids: string[]) => mutate("POST", "items/delete", { ids }),
  restoreItems: (ids: string[]) => mutate("POST", "items/restore", { ids }),
  // ---- 采购（v3.2.24） ----
  createPurchase: (draft: PurchaseDraft & { id: string; name: string }) => mutate("POST", "purchases", draft),
  updatePurchase: (id: string, patch: PurchaseDraft) => mutate("PATCH", `purchases/${id}`, patch),
  deletePurchases: (ids: string[]) => mutate("POST", "purchases/delete", { ids }),
  receivePurchases: (entries: ReceiveEntry[], purchaseDate: string) =>
    mutate("POST", "purchases/receive", { purchaseDate, entries }),
  /** 发到家庭待办、没买到（v3.2.28）。 */
  sendPurchasesToFamily: (body: PurchaseFamilyTodo) => mutate("POST", "purchases/family-todo", body),
  markNotBought: (ids: string[]) => mutate("POST", "purchases/not-bought", { ids }),
  transferItems: async (ids: string[], targetSpaceId: string, targetLocationId: string | null) => {
    const result = await mutate("POST", "items/transfer", { ids, targetSpaceId, targetLocationId });
    void loadSpaces();
    return result;
  },
  createLocation: (body: { id: string; parentId: string | null; name: string; kind: string; note?: string }) =>
    mutate("POST", "locations", body),
  updateLocation: (id: string, patch: Record<string, unknown>) => mutate("PATCH", `locations/${id}`, patch),
  deleteLocation: (id: string, mode: "lift" | "cascade") => mutate("DELETE", `locations/${id}?mode=${mode}`),
  restoreLocations: (ids: string[]) => mutate("POST", "locations/restore", { ids }),
  createCategory: (body: { id: string; name: string; icon: string }) => mutate("POST", "categories", body),
  updateCategory: (id: string, patch: Record<string, unknown>) => mutate("PATCH", `categories/${id}`, patch),
  deleteCategory: (id: string) => mutate("DELETE", `categories/${id}`),
  trash: () => request<InventoryTrash>("GET", spacePath("trash")),
  purgeTrash: (body: { itemIds?: string[]; locationIds?: string[]; all?: boolean }) =>
    request<null>("POST", spacePath("trash/purge"), body),
  activities: (params: { before?: number; targetId?: string; actorId?: string } = {}) => {
    const query = new URLSearchParams();
    if (params.before) query.set("before", String(params.before));
    if (params.targetId) query.set("targetId", params.targetId);
    if (params.actorId) query.set("actorId", params.actorId);
    const text = query.toString();
    return request<InventoryActivityPage>("GET", spacePath(`activities${text ? `?${text}` : ""}`));
  },
  // ---- 家庭 ----
  async createFamily(body: { id: string; name: string; rooms: string[]; importPersonal: boolean }) {
    const space = await request<InventorySpace>("POST", "spaces", body);
    await loadSpaces();
    await openSpace(space.id);
    return space;
  },
  async renameSpace(name: string) {
    const space = await request<InventorySpace>("PATCH", `spaces/${state.currentId}`, { name });
    updateSpaceSummary(space);
    if (current.value) current.value.space = space;
    touch();
  },
  async dissolveSpace(confirmName: string) {
    await request<null>("DELETE", `spaces/${state.currentId}`, { confirmName });
    await inventory.cacheRemove(`space-${state.currentId}`).catch(() => undefined);
    await loadSpaces();
    await openSpace(pickSpace());
  },
  async transferOwner(userId: string) {
    await request<InventoryMember[]>("POST", `spaces/${state.currentId}/owner`, { userId });
    await loadSpaces();
    await refresh();
  },
  async removeMember(userId: string, takeItems = false) {
    await request<null>("DELETE", `spaces/${state.currentId}/members/${userId}?takeItems=${takeItems}`);
    if (userId === state.status?.userId) {
      await inventory.cacheRemove(`space-${state.currentId}`).catch(() => undefined);
      await loadSpaces();
      await openSpace(pickSpace());
    } else {
      await refresh();
    }
  },
  searchUsers: (q: string) =>
    request<InventoryUserHit[]>("GET", `users?q=${encodeURIComponent(q)}&spaceId=${state.currentId}`),
  spaceInvites: () => request<InventoryInvite[]>("GET", `spaces/${state.currentId}/invites`),
  invite: (userIds: string[]) => request<InventoryInvite[]>("POST", `spaces/${state.currentId}/invites`, { userIds }),
  cancelInvite: (id: string) => request<null>("DELETE", `invites/${id}`),
  async acceptInvite(id: string) {
    const space = await request<InventorySpace>("POST", `invites/${id}/accept`);
    await loadSpaces();
    await openSpace(space.id);
  },
  async declineInvite(id: string) {
    await request<null>("POST", `invites/${id}/decline`);
    await loadSpaces();
  }
};

// ---------- 对外 ----------

const space = computed(() => (version.value, current.value?.space ?? null));
const members = computed(() => (version.value, current.value?.members ?? []));
const locations = computed(() => (version.value, current.value ? [...current.value.locations.values()] : []));
const categories = computed(() =>
  (version.value, current.value ? [...current.value.categories.values()].sort((a, b) => a.sortOrder - b.sortOrder) : [])
);
const items = computed(() => (version.value, current.value ? [...current.value.items.values()] : []));
const purchases = computed(() => (version.value, current.value ? [...current.value.purchases.values()] : []));
const readonly = computed(() => !state.online);

export const useInventoryStore = () => ({
  state,
  space,
  members,
  locations,
  categories,
  items,
  purchases,
  readonly,
  init,
  dispose,
  openSpace,
  refresh,
  loadSpaces,
  ...actions
});

export { errorText };
