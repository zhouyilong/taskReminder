// 家庭日历（v3.2.27）的数据类型，与 `crates/core/src/family.rs` 一致。
export type EntryKind = "event" | "todo";
export type RuleFreq = "daily" | "weekly" | "monthly" | "yearly" | "lunarYearly";

export interface FamilyRule {
  freq: RuleFreq;
  /** 每隔几周 / 几个月，其余为 1。 */
  interval: number;
  /** 每周的周几（1 = 周一 … 7 = 周日）。 */
  weekdays: number[];
  /** 最后一天（含）；为空表示一直重复。 */
  until: string | null;
}

export interface FamilyPerson {
  id: string;
  /** 对应的账号；没有账号的家人为空。 */
  userId: string | null;
  name: string;
  color: string;
  leftAt: string | null;
  seq: number;
  deletedAt: string | null;
}

export interface FamilyEntry {
  id: string;
  kind: EntryKind;
  title: string;
  location: string;
  note: string;
  noteRev: number;
  startDate: string | null;
  /** 为空表示全天（待办为“当天内”）。 */
  startTime: string | null;
  /** 最后一天（含），与开始同一天时为空。 */
  endDate: string | null;
  endTime: string | null;
  rule: FamilyRule | null;
  skippedDates: string[];
  people: string[];
  peopleChangedAt: string | null;
  peopleChangedBy: string | null;
  /** 相对开始时刻提前多少分钟；全天的相对当天 0 点（当天 9:00 = -540）。 */
  reminders: number[];
  scheduleChangedAt: string;
  seq: number;
  createdBy: string | null;
  updatedBy: string | null;
  createdAt: string;
  updatedAt: string;
  deletedAt: string | null;
}

export interface FamilyCompletion {
  entryId: string;
  /** 哪一次：重复内容为那一次的日期，不重复的为 `once`。 */
  occurrence: string;
  doneBy: string | null;
  /** UTC；取消完成后为空。 */
  doneAt: string | null;
  seq: number;
}

export interface FamilyBoard {
  spaceId: string;
  spaceName: string;
  /** 当前账号对应的家人 ID。 */
  me: string;
  seq: number;
  people: FamilyPerson[];
  entries: FamilyEntry[];
  completions: FamilyCompletion[];
}

export interface FamilyStatus {
  cloud: boolean;
  userId: string;
  userName: string;
  online: boolean;
  /** 服务端是否支持；还没核对过时为空。 */
  supported: boolean | null;
  checked: boolean;
}

/** 还没完成的待办的当前一次。 */
export interface FamilyTodoRow {
  spaceId: string;
  entryId: string;
  occurrence: string;
  date: string | null;
  overdue: boolean;
  /** 提醒对象包含自己。 */
  mine: boolean;
}

export interface FamilyState {
  status: FamilyStatus;
  boards: FamilyBoard[];
  todos: FamilyTodoRow[];
  /** 本机关闭了提醒的家庭。 */
  muted: string[];
}

/** 便签里的一条家庭待办（由后端算好）。 */
export interface FamilyTodoCard {
  spaceId: string;
  spaceName: string;
  entryId: string;
  title: string;
  note: string;
  noteRev: number;
  /** 当前要做的那一次；全部做完时为空。 */
  occurrence: string | null;
  date: string | null;
  time: string | null;
  overdue: boolean;
  repeating: boolean;
  mine: boolean;
  /** 谁来做：“全家”或“我、小明”。 */
  who: string;
  color: string;
  createdAt: string;
  updatedAt: string;
  updatedBy: string;
}

export interface FamilyStickyTodos {
  online: boolean;
  /** 有多个家庭时每行显示家庭名。 */
  multiple: boolean;
  items: FamilyTodoCard[];
}

/** “便签”页的一行。 */
export interface FamilyStickyRow extends FamilyTodoCard {
  isOpen: boolean;
  visible: boolean;
  stickyColor: string;
}

/** 家庭便签窗口的内容。 */
export interface FamilyStickyNote extends FamilyTodoCard {
  online: boolean;
  pinned: boolean;
  stickyColor: string;
  /** 打开时的那一次已经完成。 */
  done: boolean;
}

export interface FamilyOccurrenceRow {
  spaceId: string;
  entryId: string;
  occurrence: string;
  startDate: string;
  endDate: string;
  doneBy: string | null;
  doneAt: string | null;
  /** 重复待办里没做、又已经有更新的一次到期。 */
  missed: boolean;
  remindAt: string[];
  mine: boolean;
}

export interface FamilyMutation {
  seq: number;
  people: FamilyPerson[];
  entries: FamilyEntry[];
  completions: FamilyCompletion[];
}

export interface FamilyActivity {
  id: number;
  actorName: string;
  action: string;
  targetId: string | null;
  targetName: string;
  summary: string;
  createdAt: string;
}

export interface FamilyActivityPage {
  activities: FamilyActivity[];
  hasMore: boolean;
}

export type EntryPatch = Partial<
  Pick<
    FamilyEntry,
    | "kind"
    | "title"
    | "location"
    | "note"
    | "noteRev"
    | "startDate"
    | "startTime"
    | "endDate"
    | "endTime"
    | "rule"
    | "people"
    | "reminders"
  >
>;

export type DeleteScope = "one" | "after" | "all";
