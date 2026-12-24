// 单测共用的家庭数据。
import type { FamilyBoard, FamilyEntry, FamilyOccurrenceRow, FamilyPerson } from "./types";

export const testPerson = (id: string, name: string, extra: Partial<FamilyPerson> = {}): FamilyPerson => ({
  id, userId: `u-${id}`, name, color: "blue", leftAt: null, seq: 1, deletedAt: null, ...extra
});

export const testEntry = (id: string, extra: Partial<FamilyEntry> = {}): FamilyEntry => ({
  id, kind: "event", title: id, location: "", note: "", noteRev: 0, startDate: null, startTime: null, endDate: null, endTime: null,
  rule: null, skippedDates: [], people: [], peopleChangedAt: null, peopleChangedBy: null, reminders: [],
  scheduleChangedAt: "2026-12-01T00:00:00Z", seq: 1, createdBy: "dad", updatedBy: "dad", createdAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z", deletedAt: null, ...extra
});

export const testBoard = (entries: FamilyEntry[], extra: Partial<FamilyBoard> = {}): FamilyBoard => ({
  spaceId: "home", spaceName: "我家", me: "dad", seq: 1,
  people: [testPerson("dad", "爸爸"), testPerson("mom", "妈妈", { color: "rose" }), testPerson("kid", "小明", { userId: null, color: "green" })],
  entries, completions: [], ...extra
});

export const testRow = (entryId: string, startDate: string, extra: Partial<FamilyOccurrenceRow> = {}): FamilyOccurrenceRow => ({
  spaceId: "home", entryId, occurrence: "once", startDate, endDate: startDate, doneBy: null, doneAt: null, missed: false, remindAt: [], mine: true, ...extra
});
