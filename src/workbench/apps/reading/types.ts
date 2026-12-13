// 阅读成长（v3.2.14）协议类型：与 `task_reminder_core::reading` 的 DTO 一一对应（camelCase）。

export type ReaderKind = "self" | "managed";
export type ManagerRole = "owner" | "manager";
export type BookStatus = "want" | "reading" | "finished" | "abandoned";
export type BookCategory =
  | "picture"
  | "children"
  | "literature"
  | "science"
  | "history"
  | "social"
  | "growth"
  | "language"
  | "study"
  | "other";
export type PlanPeriod = "week" | "month" | "custom";
export type InviteKind = "manage" | "plan_for";

export interface ReadingReader {
  id: string;
  kind: ReaderKind;
  name: string;
  color: string;
  birthYear: number | null;
  selfUserId: string | null;
  ownerId: string;
  myRole: ManagerRole;
  version: number;
  lastReadOn: string | null;
  createdAt: string;
}

export interface ReadingManager {
  userId: string;
  username: string;
  nickname: string;
  role: ManagerRole;
  joinedAt: string;
}

export interface ReadingInvite {
  id: string;
  kind: InviteKind;
  readerId: string;
  readerName: string;
  fromUserId: string;
  fromName: string;
  toUserId: string;
  toName: string;
  toUsername: string;
  status: string;
  createdAt: string;
  expiresAt: string;
}

export interface ReadingReaderList {
  readers: ReadingReader[];
  invites: ReadingInvite[];
  sent: ReadingInvite[];
}

export interface ReadingUser {
  id: string;
  username: string;
  nickname: string;
  manager: boolean;
  invited: boolean;
}

export interface ReadingCover {
  sha256: string;
  thumb: string;
}

export interface ReadingBook {
  id: string;
  title: string;
  author: string;
  totalPages: number | null;
  category: BookCategory;
  status: BookStatus;
  startedOn: string | null;
  finishedOn: string | null;
  rating: number | null;
  review: string;
  cover: ReadingCover | null;
  createdBy: string;
  createdAt: string;
  updatedAt: string;
}

export interface ReadingPlanBook {
  bookId: string;
  due?: string | null;
}

export interface ReadingPlan {
  id: string;
  title: string;
  period: PlanPeriod;
  startDate: string;
  endDate: string;
  dailyMinutes: number | null;
  weeklyDays: number | null;
  books: ReadingPlanBook[];
  note: string;
  createdBy: string;
  createdByName: string;
  createdAt: string;
  updatedAt: string;
}

export interface ReadingLog {
  id: string;
  bookId: string | null;
  bookTitle: string;
  readOn: string;
  minutes: number;
  pageTo: number | null;
  note: string;
  together: boolean;
  recordedBy: string;
  recordedByName: string;
  createdAt: string;
}

export interface ReadingActivity {
  id: number;
  actorId: string;
  actorName: string;
  summary: string;
  createdAt: string;
}

export interface ReaderSnapshot {
  reader: ReadingReader;
  managers: ReadingManager[];
  invites: ReadingInvite[];
  books: ReadingBook[];
  plans: ReadingPlan[];
  logs: ReadingLog[];
  logsSince: string;
  activities: ReadingActivity[];
}

export interface ReadingLogPage {
  year: number;
  logs: ReadingLog[];
}

export interface ReadingMutation {
  version: number;
}

export interface ReadingStatus {
  cloud: boolean;
  userId: string;
  userName: string;
  online: boolean;
  supported: boolean;
}

export interface ReadingEventPayload {
  readerId: string | null;
  version: number;
  kind: "data" | "managers" | "invite" | "removed";
}
