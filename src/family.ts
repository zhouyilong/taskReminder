// 家庭日历在主窗口日历与“今天”页的条目（v3.2.27），纯函数。重复规则由后端展开，这里只归类与判断状态。
import { bucketByDay, clockRange, personLabel } from "./workbench/apps/family/logic";
import type { FamilyBoard, FamilyEntry, FamilyOccurrenceRow } from "./workbench/apps/family/types";

/** `past`：已经结束的日程，或重复待办里错过的那一次。 */
export type FamilyDayState = "upcoming" | "overdue" | "done" | "past";

export interface FamilyDayItem {
  key: string;
  spaceId: string;
  /** 有多个家庭时才需要显示。 */
  spaceName: string;
  entry: FamilyEntry;
  occurrence: string;
  /** 显示在哪天（跨多天的每天一条）。 */
  day: string;
  /** 本地时间 `YYYY-MM-DDTHH:mm:ss`；全天的为当天 0 点。 */
  time: string;
  allDay: boolean;
  state: FamilyDayState;
  /** 第一位相关的人的颜色。 */
  color: string;
  /** 相关的人，没选时为“全家”。 */
  who: string;
  /** 会提醒到自己。 */
  mine: boolean;
}

const stateOf = (entry: FamilyEntry, row: FamilyOccurrenceRow, now: string): FamilyDayState => {
  if (row.doneAt) return "done";
  if (row.missed) return "past";
  const clock = entry.endTime ?? entry.startTime;
  if (now <= `${row.endDate}T${clock ? `${clock}:00` : "23:59:59"}`) return "upcoming";
  return entry.kind === "todo" ? "overdue" : "past";
};

/** 展开结果换成按天的条目；`now` 为本地时间文本。 */
export const familyDayItems = (
  rows: readonly FamilyOccurrenceRow[],
  boards: readonly FamilyBoard[],
  from: string,
  to: string,
  now: string
): FamilyDayItem[] =>
  boards.flatMap(board => {
    const entries = new Map(board.entries.map(entry => [entry.id, entry]));
    const people = new Map(board.people.map(person => [person.id, person]));
    const own = rows.filter(row => row.spaceId === board.spaceId);
    return [...bucketByDay(own, id => entries.get(id), from, to)].flatMap(([day, items]) =>
      items.map<FamilyDayItem>(({ key, row, entry, allDay, time }) => {
        const chosen = entry.people.flatMap(id => people.get(id) ?? []);
        return {
          key: `family-${key}`,
          spaceId: board.spaceId,
          spaceName: board.spaceName,
          entry,
          occurrence: row.occurrence,
          day,
          time: `${day}T${time ? `${time}:00` : "00:00:00"}`,
          allDay,
          state: stateOf(entry, row, now),
          color: chosen[0]?.color ?? "slate",
          who: chosen.length ? chosen.map(person => (person.id === board.me ? "我" : personLabel(person))).join("、") : "全家",
          mine: row.mine
        };
      })
    );
  });

const STATE_TEXT: Record<FamilyDayState, string> = { upcoming: "", overdue: "逾期未完成", done: "已完成", past: "" };

export const familyStateText = (item: Pick<FamilyDayItem, "state" | "entry">) =>
  item.state === "past" ? (item.entry.kind === "todo" ? "没有完成" : "已结束") : STATE_TEXT[item.state];

/** 一行说明：“15:00–16:30 · 口腔医院 · 妈妈、小明 · 已结束”。 */
export const familyMeta = (item: FamilyDayItem, showSpace: boolean) =>
  [
    item.allDay ? "全天" : clockRange(item.entry),
    item.entry.location,
    item.who,
    showSpace ? item.spaceName : "",
    familyStateText(item)
  ]
    .filter(Boolean)
    .join(" · ");
