// 阅读成长在“今天”页的“需要关注”（v3.2.26），纯函数。
import { ATTENTION_RANK, type AttentionItem } from "../../attention";
import { minutesBetween, paceText, planProgress } from "./logic";
import type { ReaderSnapshot, ReadingBook, ReadingInvite, ReadingLog, ReadingPlan, ReadingReader } from "./types";

/** 一位读者里可能需要关注的数据：没结束的计划，以及算进度要用的书与记录。 */
export interface AttentionReader {
  reader: ReadingReader;
  plans: ReadingPlan[];
  books: Array<Pick<ReadingBook, "id" | "status">>;
  logs: Array<Pick<ReadingLog, "readOn" | "minutes">>;
}

export const attentionReader = (snapshot: ReaderSnapshot, today: string): AttentionReader => {
  const plans = snapshot.plans.filter(plan => plan.endDate >= today);
  const bookIds = new Set(plans.flatMap(plan => plan.books.map(item => item.bookId)));
  const from = plans.reduce((min, plan) => (plan.startDate < min ? plan.startDate : min), today);
  return {
    reader: snapshot.reader,
    plans,
    books: snapshot.books.filter(book => bookIds.has(book.id)).map(({ id, status }) => ({ id, status })),
    logs: snapshot.logs.filter(log => log.readOn >= from).map(({ readOn, minutes }) => ({ readOn, minutes }))
  };
};

/** 一位读者最多一行：先看落后的计划，再看今天没读够的（同类取先结束的）。 */
const readerItem = (data: AttentionReader, userId: string, today: string): AttentionItem | null => {
  const logs = data.logs as ReadingLog[];
  const books = data.books as ReadingBook[];
  const todayMinutes = minutesBetween(logs, today, today);
  const candidates = data.plans
    .filter(plan => plan.startDate <= today && plan.endDate >= today)
    .map(plan => {
      const progress = planProgress(plan, logs, books, today);
      const behind = progress.behindDays > 0 || progress.behindBooks > 0;
      // 设了每周天数的不要求每天都读，只看是否落后。
      const daily = plan.dailyMinutes && !plan.weeklyDays ? plan.dailyMinutes : 0;
      return { plan, behind, short: daily > todayMinutes, daily, pace: behind ? paceText(progress) : "" };
    })
    .filter(item => item.behind || item.short)
    .sort((a, b) => Number(b.behind) - Number(a.behind) || a.plan.endDate.localeCompare(b.plan.endDate));
  const first = candidates[0];
  if (!first) return null;
  const { reader } = data;
  const name = reader.selfUserId && reader.selfUserId === userId ? "我" : reader.name;
  return {
    key: `reading:plan:${reader.id}`,
    app: "reading",
    title: `${name} · ${first.plan.title}`,
    note: "",
    status: [first.short ? `今日 ${todayMinutes} / ${first.daily} 分钟` : "", first.pace].filter(Boolean).join(" · "),
    tone: first.behind ? "warning" : "info",
    rank: ATTENTION_RANK.reading,
    // 按天：今天忽略了，明天照常显示。
    date: today,
    todo: null,
    target: { app: "reading", readerId: reader.id, tab: "overview" }
  };
};

export const readingAttention = (
  readers: readonly AttentionReader[],
  invites: readonly ReadingInvite[],
  userId: string,
  today: string
): AttentionItem[] => [
  ...invites.map(
    (invite): AttentionItem => ({
      key: `reading:invite:${invite.id}`,
      app: "reading",
      title: invite.kind === "plan_for" ? `${invite.fromName} 想为你制定读书计划` : `${invite.fromName} 邀请你一起管理“${invite.readerName}”的阅读`,
      note: "",
      status: "待处理",
      tone: "info",
      rank: ATTENTION_RANK.invite,
      date: null,
      todo: null,
      target: null
    })
  ),
  ...readers.map(data => readerItem(data, userId, today)).filter((item): item is AttentionItem => item !== null)
];
