// 物品管理的“需要关注”数据来源（v3.2.26）：核对全部空间，序号没变的不请求明细，变了按序号补拉。
// 与应用自己的 `store.ts` 分开：那里只加载当前空间，并带着应用的界面状态。
import type { AttentionSource } from "../../attention";
import { inventory, InventoryApiError } from "../../sdk";
import { attentionSpace, inventoryAttention, mergeAttentionSpace, type AttentionSpace } from "./attention";
import type { InventoryInvite, InventorySnapshot, InventorySpaceList } from "./types";

type Io = Pick<typeof inventory, "status" | "request" | "cacheLoad" | "cacheSave" | "onChanged">;

interface CachedIndex {
  spaceIds: string[];
  syncedAt: string;
}

const INDEX_KEY = "attention-index";
const spaceKey = (id: string) => `attention-${id}`;

const parse = <T>(raw: string | null): T | null => {
  if (!raw) return null;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
};

export const createInventorySource = (userId: string, io: Io = inventory): AttentionSource => {
  const spaces = new Map<string, AttentionSpace>();
  let invites: InventoryInvite[] = [];
  let online = true;
  let syncedAt = "";
  let disposed = false;

  const load = async (key: string) => io.cacheLoad(key).catch(() => null);
  const save = async (key: string, value: unknown) => {
    // 缓存目录按当前账号区分，账号切换后不能再写。
    if (!disposed) await io.cacheSave(key, JSON.stringify(value)).catch(() => undefined);
  };
  const saveIndex = () => save(INDEX_KEY, { spaceIds: [...spaces.keys()], syncedAt } satisfies CachedIndex);

  const cachedSpace = async (id: string): Promise<AttentionSpace | null> => {
    const own = parse<AttentionSpace>(await load(spaceKey(id)));
    if (own) return own;
    // 第一次：用应用自己的离线快照作起点，只补拉之后的改动。
    const snapshot = parse<{ snapshot?: InventorySnapshot }>(await load(`space-${id}`))?.snapshot;
    return snapshot ? attentionSpace(snapshot) : null;
  };

  const fetchSnapshot = async (id: string) => attentionSpace(await io.request<InventorySnapshot>("GET", `spaces/${id}/snapshot`));

  /** 补拉一个空间；游标过期（410）时改取快照。 */
  const pull = async (id: string) => {
    const known = spaces.get(id) ?? (await cachedSpace(id));
    let next: AttentionSpace;
    if (!known) next = await fetchSnapshot(id);
    else {
      try {
        next = mergeAttentionSpace(known, await io.request<InventorySnapshot>("GET", `spaces/${id}/changes?after=${known.seq}`));
      } catch (error) {
        if (!(error instanceof InventoryApiError) || error.status !== 410) throw error;
        next = await fetchSnapshot(id);
      }
    }
    if (disposed) return;
    spaces.set(id, next);
    await save(spaceKey(id), next);
  };

  /** 核对全部空间；返回是否连上了服务端。 */
  const refreshAll = async () => {
    const status = await io.status();
    if (disposed) return false;
    if (!status.cloud || status.userId !== userId || (status.online && !status.supported)) {
      spaces.clear();
      invites = [];
      return false;
    }
    if (!status.online) return false;
    const list = await io.request<InventorySpaceList>("GET", "spaces");
    if (disposed) return false;
    invites = list.invites;
    const ids = new Set(list.spaces.map(space => space.id));
    for (const id of [...spaces.keys()]) if (!ids.has(id)) spaces.delete(id);
    for (const space of list.spaces) {
      const known = spaces.get(space.id);
      if (known && known.seq === space.seq) spaces.set(space.id, { ...known, space });
      else await pull(space.id);
      if (disposed) return false;
    }
    return true;
  };

  const refresh = async (ids?: string[]): Promise<void> => {
    try {
      // 不认识的空间（刚加入的家庭）要连列表一起核对。
      const partial = ids?.every(id => spaces.has(id)) ? ids : null;
      for (const id of partial ?? []) await pull(id);
      const reached = partial ? true : await refreshAll();
      if (disposed) return;
      online = reached;
      if (reached) {
        syncedAt = new Date().toISOString();
        await saveIndex();
      }
    } catch (error) {
      if (disposed) return;
      if (!(error instanceof InventoryApiError)) {
        online = false;
        return;
      }
      // 已被移出或家庭已解散：重新核对列表。
      if (ids && error.status === 404) return refresh();
      throw error;
    }
  };

  return {
    restore: async () => {
      const index = parse<CachedIndex>(await load(INDEX_KEY));
      for (const id of index?.spaceIds ?? []) {
        const data = parse<AttentionSpace>(await load(spaceKey(id)));
        if (data && !disposed && !spaces.has(id)) spaces.set(id, data);
      }
      if (index && !syncedAt) syncedAt = index.syncedAt;
    },
    refresh,
    listen: handler =>
      io.onChanged(payload => handler(payload && payload.kind === "data" ? payload.spaceId : null)),
    items: today => inventoryAttention([...spaces.values()], invites, userId, today),
    state: () => ({ online, syncedAt }),
    dispose: () => {
      disposed = true;
    }
  };
};
