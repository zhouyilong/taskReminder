// 家庭日历的“需要关注”数据来源（v3.2.27）：读后端的本机镜像，不发网络请求。
import type { AttentionSource } from "../../attention";
import { family } from "../../sdk";
import { familyAttention } from "./attention";
import type { FamilyState } from "./types";

type Io = Pick<typeof family, "state" | "onChanged">;

export const createFamilySource = (userId: string, io: Io = family): AttentionSource => {
  let data: FamilyState | null = null;
  let disposed = false;

  const load = async () => {
    const next = await io.state();
    if (!disposed) data = next.status.userId === userId ? next : null;
  };

  return {
    restore: load,
    refresh: load,
    listen: handler => io.onChanged(spaceId => handler(spaceId)),
    items: today => (data ? familyAttention(data, today) : []),
    // 镜像随时与服务端同步，不显示“上次同步”的时间；离线时不清理忽略记录。
    state: () => ({ online: Boolean(data?.status.online && data.status.checked), syncedAt: "" }),
    dispose: () => {
      disposed = true;
    }
  };
};
