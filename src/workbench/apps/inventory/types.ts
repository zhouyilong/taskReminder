// 物品管理（v3.2.9）的数据类型，与 `task_reminder_core::inventory` 的 DTO 一一对应（camelCase）。

export type SpaceKind = "personal" | "family";
export type MemberRole = "owner" | "member";
export type LocationKind = "room" | "furniture" | "container" | "area";
export type ItemStatus = "stored" | "in_use" | "lent" | "used_up" | "disposed";

export interface InventorySpace {
  id: string;
  kind: SpaceKind;
  name: string;
  ownerId: string;
  myRole: MemberRole;
  memberCount: number;
  itemCount: number;
  seq: number;
  createdAt: string;
}

export interface InventoryInvite {
  id: string;
  spaceId: string;
  spaceName: string;
  memberCount: number;
  inviterId: string;
  inviterName: string;
  inviteeId: string;
  inviteeName: string;
  inviteeUsername: string;
  status: string;
  createdAt: string;
  expiresAt: string;
}

export interface InventorySpaceList {
  spaces: InventorySpace[];
  invites: InventoryInvite[];
}

export interface InventoryMember {
  userId: string;
  username: string;
  nickname: string;
  role: MemberRole;
  joinedAt: string;
}

export interface InventoryUserHit {
  id: string;
  username: string;
  nickname: string;
  member: boolean;
  invited: boolean;
}

export interface InventoryPhoto {
  sha256: string;
  thumb: string;
  width: number;
  height: number;
}

export interface InventoryLocation {
  id: string;
  parentId: string | null;
  name: string;
  kind: LocationKind;
  note: string;
  sortOrder: number;
  seq: number;
  createdBy: string | null;
  updatedBy: string | null;
  createdAt: string;
  updatedAt: string;
  deletedAt: string | null;
}

export interface InventoryCategory {
  id: string;
  name: string;
  icon: string;
  sortOrder: number;
  seq: number;
  deletedAt: string | null;
}

export interface InventoryItem {
  id: string;
  locationId: string | null;
  categoryId: string | null;
  name: string;
  quantity: number;
  unit: string;
  minQuantity: number | null;
  ownerUserId: string | null;
  status: ItemStatus;
  tags: string[];
  purchaseDate: string | null;
  price: number | null;
  expireDate: string | null;
  warrantyUntil: string | null;
  lentTo: string | null;
  lentDue: string | null;
  note: string;
  photos: InventoryPhoto[];
  seq: number;
  createdBy: string | null;
  updatedBy: string | null;
  createdAt: string;
  updatedAt: string;
  deletedAt: string | null;
}

export type PurchaseStatus = "pending" | "received";
export type PurchaseSource = "manual" | "lowstock";

/** 采购项（v3.2.24）：待购买 → 已入库。 */
export interface InventoryPurchase {
  id: string;
  /** 补货：入库时数量加到这件物品上。 */
  itemId: string | null;
  name: string;
  categoryId: string | null;
  quantity: number;
  unit: string;
  /** 预计单价。 */
  estPrice: number | null;
  channel: string;
  link: string;
  /** 计划放到的位置。 */
  locationId: string | null;
  assigneeUserId: string | null;
  needBy: string | null;
  note: string;
  source: PurchaseSource;
  status: PurchaseStatus;
  receivedQuantity: number | null;
  /** 实付合计。 */
  paidAmount: number | null;
  purchaseDate: string | null;
  receivedAt: string | null;
  receivedBy: string | null;
  receivedItemId: string | null;
  /** 所在的家庭待办（v3.2.28）；待办删除后为空。旧服务端没有这三个字段。 */
  familyEntryId?: string | null;
  /** 家庭待办勾完成的时间与账号：已买到、待入库（状态仍是待购买）。 */
  boughtAt?: string | null;
  boughtBy?: string | null;
  seq: number;
  createdBy: string | null;
  updatedBy: string | null;
  createdAt: string;
  updatedAt: string;
  deletedAt: string | null;
}

/** 新建 / 修改采购项时提交的字段。 */
export type PurchaseDraft = Partial<
  Pick<
    InventoryPurchase,
    | "id"
    | "itemId"
    | "name"
    | "categoryId"
    | "quantity"
    | "unit"
    | "estPrice"
    | "channel"
    | "link"
    | "locationId"
    | "assigneeUserId"
    | "needBy"
    | "note"
    | "paidAmount"
    | "purchaseDate"
  >
>;

/** 发到家庭待办（v3.2.28）：`id` 为新待办的 ID，重复提交返回已有结果。 */
export interface PurchaseFamilyTodo {
  id: string;
  ids: string[];
  startDate: string | null;
  startTime: string | null;
  /** 谁去买（账号 ID），空为谁都可以。 */
  userIds: string[];
}

/** 入库的一项：`locationId` 省略为默认位置，`null` 为未放置。 */
export interface ReceiveEntry {
  id: string;
  quantity?: number;
  paidAmount?: number;
  expireDate?: string;
  locationId?: string | null;
}

export interface InventorySnapshot {
  space: InventorySpace;
  members: InventoryMember[];
  locations: InventoryLocation[];
  categories: InventoryCategory[];
  items: InventoryItem[];
  /** v3.2.24 起；旧服务端没有。 */
  purchases?: InventoryPurchase[];
  seq: number;
}

export type InventoryChanges = InventorySnapshot;

export interface InventoryMutation {
  seq: number;
  locations?: InventoryLocation[];
  categories?: InventoryCategory[];
  items?: InventoryItem[];
  purchases?: InventoryPurchase[];
}

export interface InventoryTrash {
  locations: InventoryLocation[];
  items: InventoryItem[];
}

export interface InventoryActivity {
  id: number;
  actorId: string | null;
  actorName: string;
  action: string;
  targetType: string;
  targetId: string | null;
  targetName: string;
  summary: string;
  createdAt: string;
}

export interface InventoryActivityPage {
  items: InventoryActivity[];
  hasMore: boolean;
}

export interface InventoryUploadedFile {
  sha256: string;
  size: number;
  mime: string;
  deduplicated: boolean;
}

export interface InventoryStatus {
  cloud: boolean;
  userId: string;
  userName: string;
  online: boolean;
  supported: boolean;
  photoMaxBytes: number | null;
  /** 服务端能力（v3.2.24）；离线时为空，旧客户端后端没有。 */
  features?: string[];
}

export interface InventoryApiResponse {
  status: number;
  ok: boolean;
  body: unknown;
}

export interface InventoryEventPayload {
  spaceId: string | null;
  seq: number;
  kind: "data" | "members" | "invite" | "removed";
}

export interface InventoryTodoResult {
  taskId: string;
  created: boolean;
  dueAt: string;
}

/** 新建 / 编辑物品时提交的字段（新建时 `id` 必填）。 */
export type ItemDraft = Partial<Omit<InventoryItem, "seq" | "createdBy" | "updatedBy" | "createdAt" | "updatedAt" | "deletedAt">>;

/** 生成待办的类型（与后端 `TODO_KINDS` 一致）。 */
export type TodoKind = "expire" | "warranty" | "lent" | "lowstock";
