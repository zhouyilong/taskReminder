// 家庭日历在“今天”页的“需要关注”（v3.2.27），纯函数：与自己有关的逾期待办，以及别人新安排给自己的。
import { ATTENTION_RANK, type AttentionItem } from "../../attention";
import { addDays, daysBetween, whenText, ymd } from "./logic";
import type { FamilyBoard, FamilyEntry, FamilyState, FamilyTodoRow } from "./types";

/** 新安排给自己的最多提示几天。 */
export const ASSIGNED_DAYS = 7;

const localDay = (iso: string) => ymd(new Date(iso));

/** 今天到期的已经列在时间线里，这里只放更早的。 */
const overdueItem = (board: FamilyBoard, entry: FamilyEntry, row: FamilyTodoRow, today: string): AttentionItem | null => {
  if (!row.mine || !row.date || row.date >= today) return null;
  return {
    key: `family:overdue:${entry.id}`,
    app: "family",
    title: entry.title,
    note: board.spaceName,
    status: `逾期 ${daysBetween(row.date, today)} 天`,
    tone: "danger",
    rank: ATTENTION_RANK.overdue,
    date: row.date,
    todo: null,
    target: { app: "family", spaceId: board.spaceId, page: "todos", entryId: entry.id, occurrence: row.occurrence }
  };
};

/** 还没过去：待办看有没有要做的那一次，日程看最后一天。 */
const isCurrent = (entry: FamilyEntry, row: FamilyTodoRow | undefined, today: string) => {
  if (entry.kind === "todo") return Boolean(row);
  if (entry.rule) return !entry.rule.until || entry.rule.until >= today;
  return (entry.endDate ?? entry.startDate ?? "") >= today;
};

const assignedItem = (board: FamilyBoard, entry: FamilyEntry, row: FamilyTodoRow | undefined, today: string): AttentionItem | null => {
  const { peopleChangedAt: at, peopleChangedBy: by } = entry;
  if (!at || !by || by === board.me || !entry.people.includes(board.me) || !isCurrent(entry, row, today)) return null;
  const day = localDay(at);
  if (day < addDays(today, -ASSIGNED_DAYS)) return null;
  const who = board.people.find(person => person.id === by)?.name ?? "家人";
  const start = row ? row.date : entry.startDate;
  return {
    key: `family:assigned:${entry.id}`,
    app: "family",
    title: entry.title,
    note: [whenText(entry, start, entry.rule ? null : entry.endDate, today), board.spaceName].filter(Boolean).join(" · "),
    status: `${who}安排给你`,
    tone: "info",
    rank: ATTENTION_RANK.assigned,
    // 之后又有人改了相关的人，再提示一次。
    date: day,
    todo: null,
    dismissOnOpen: true,
    target: {
      app: "family",
      spaceId: board.spaceId,
      page: entry.kind === "todo" ? "todos" : "calendar",
      ...(start ? { date: start } : {}),
      entryId: entry.id,
      ...(row ? { occurrence: row.occurrence } : {})
    }
  };
};

export const familyAttention = (state: Pick<FamilyState, "boards" | "todos">, today: string): AttentionItem[] =>
  state.boards.flatMap(board => {
    const rows = new Map(state.todos.filter(row => row.spaceId === board.spaceId).map(row => [row.entryId, row]));
    return board.entries.flatMap(entry => {
      const row = rows.get(entry.id);
      // 同一条只占一行，逾期优先。
      const item = (row && overdueItem(board, entry, row, today)) ?? assignedItem(board, entry, row, today);
      return item ? [item] : [];
    });
  });
