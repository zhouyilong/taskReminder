// 阅读成长的“需要关注”数据来源（v3.2.26）：核对全部读者，版本号没变的不请求快照。
// 与应用自己的 `store.ts` 分开：那里只加载当前读者，并带着应用的界面状态。
import type { AttentionSource } from "../../attention";
import { appStorage, reading, ReadingApiError } from "../../sdk";
import { attentionReader, readingAttention, type AttentionReader } from "./attention";
import { ymd } from "./logic";
import type { ReaderSnapshot, ReadingInvite, ReadingReaderList } from "./types";

type Io = Pick<typeof reading, "status" | "request" | "onChanged">;
type Storage = Pick<ReturnType<typeof appStorage>, "get" | "set">;

interface Cached {
  readers: AttentionReader[];
  syncedAt: string;
}

export const createReadingSource = (
  userId: string,
  io: Io = reading,
  storage: Storage = appStorage("reading")
): AttentionSource => {
  const cacheKey = `attention:${userId}`;
  let readers = new Map<string, AttentionReader>();
  let invites: ReadingInvite[] = [];
  let online = true;
  let syncedAt = "";
  let disposed = false;

  const pull = async (id: string) => {
    const snapshot = await io.request<ReaderSnapshot>("GET", `readers/${id}/snapshot`);
    if (!disposed) readers.set(id, attentionReader(snapshot, ymd(new Date())));
  };

  /** 核对全部读者；返回是否连上了服务端。 */
  const refreshAll = async () => {
    const status = await io.status();
    if (disposed) return false;
    if (!status.cloud || status.userId !== userId || (status.online && !status.supported)) {
      readers.clear();
      invites = [];
      return false;
    }
    if (!status.online) return false;
    const list = await io.request<ReadingReaderList>("GET", "readers");
    if (disposed) return false;
    invites = list.invites;
    // 按服务端的顺序（本人在前）排列。
    readers = new Map(
      list.readers.flatMap(reader => {
        const known = readers.get(reader.id);
        return known ? [[reader.id, known] as const] : [];
      })
    );
    for (const reader of list.readers) {
      const known = readers.get(reader.id);
      if (known && known.reader.version === reader.version) readers.set(reader.id, { ...known, reader });
      else await pull(reader.id);
      if (disposed) return false;
    }
    return true;
  };

  const refresh = async (ids?: string[]): Promise<void> => {
    try {
      const partial = ids?.every(id => readers.has(id)) ? ids : null;
      for (const id of partial ?? []) await pull(id);
      const reached = partial ? true : await refreshAll();
      if (disposed) return;
      online = reached;
      if (reached) {
        syncedAt = new Date().toISOString();
        storage.set(cacheKey, { readers: [...readers.values()], syncedAt } satisfies Cached);
      }
    } catch (error) {
      if (disposed) return;
      if (!(error instanceof ReadingApiError)) {
        online = false;
        return;
      }
      // 不再管理这位读者：重新核对列表。
      if (ids && error.status === 404) return refresh();
      throw error;
    }
  };

  return {
    restore: async () => {
      const cached = storage.get<Cached | null>(cacheKey, null);
      if (!cached || disposed || readers.size) return;
      readers = new Map(cached.readers.map(data => [data.reader.id, data]));
      syncedAt = cached.syncedAt;
    },
    refresh,
    listen: handler =>
      io.onChanged(payload => handler(payload && payload.kind === "data" ? payload.readerId : null)),
    items: today => readingAttention([...readers.values()], invites, userId, today),
    state: () => ({ online, syncedAt }),
    dispose: () => {
      disposed = true;
    }
  };
};
