import { describe, expect, it } from "vitest";
import { attentionReader, readingAttention } from "./attention";
import { createReadingSource } from "./attentionSource";
import type { ReaderSnapshot, ReadingPlan, ReadingReader } from "./types";

const TODAY = "2026-12-22";
const reader = (id: string, patch: Partial<ReadingReader> = {}) => ({ id, kind: "managed", name: id, selfUserId: null, version: 1, ...patch }) as ReadingReader;
const plan = (id: string, patch: Partial<ReadingPlan> = {}) =>
  ({ id, title: id, period: "custom", startDate: "2026-12-21", endDate: "2026-12-27", dailyMinutes: null, weeklyDays: null, books: [], ...patch }) as ReadingPlan;
const snap = (who: ReadingReader, plans: ReadingPlan[], logs: Array<[string, number]> = []) =>
  ({ reader: who, plans, books: [], managers: [], invites: [], logs: logs.map(([readOn, minutes], i) => ({ id: String(i), readOn, minutes })) }) as unknown as ReaderSnapshot;
const items = (plans: ReadingPlan[], logs: Array<[string, number]> = [], who = reader("小宝")) =>
  readingAttention([attentionReader(snap(who, plans, logs), TODAY)], [], "me", TODAY);

describe("阅读：需要关注的条目", () => {
  it("每日时长：今天没读够才显示", () => {
    const daily = plan("本周", { dailyMinutes: 30 });
    expect(items([daily], [["2026-12-21", 30], [TODAY, 10]])[0]).toMatchObject({ title: "小宝 · 本周", status: "今日 10 / 30 分钟", tone: "info", date: TODAY });
    expect(items([daily], [["2026-12-21", 30], [TODAY, 30]])).toEqual([]);
  });

  it("落后时带上落后天数", () => {
    expect(items([plan("本周", { dailyMinutes: 30 })])[0]).toMatchObject({ status: "今日 0 / 30 分钟 · 落后 1 天", tone: "warning" });
  });

  it("设了每周天数的只在落后时显示", () => {
    const weekly = plan("月计划", { startDate: "2026-12-22", dailyMinutes: 30, weeklyDays: 5 });
    expect(items([weekly])).toEqual([]);
    expect(items([{ ...weekly, startDate: "2026-12-15", endDate: "2026-12-28" }])[0].status).toMatch(/^落后/);
  });

  it("未开始、已结束的计划不算；一位读者只有一行，先看落后的", () => {
    expect(items([plan("以后", { startDate: "2026-12-23", dailyMinutes: 30 }), plan("过去", { startDate: "2026-12-01", endDate: "2026-12-10", dailyMinutes: 30 })])).toEqual([]);
    const result = items([plan("今天开始", { startDate: TODAY, endDate: "2026-12-23", dailyMinutes: 10 }), plan("落后的", { dailyMinutes: 30 })]);
    expect(result.map(i => i.title)).toEqual(["小宝 · 落后的"]);
  });

  it("本人显示为“我”，邀请单独一行", () => {
    expect(items([plan("本周", { dailyMinutes: 30 })], [], reader("张三", { selfUserId: "me" }))[0].title).toBe("我 · 本周");
    const [invite] = readingAttention([], [{ id: "v", kind: "manage", fromName: "小雨", readerName: "小宝" } as never], "me", TODAY);
    expect(invite.title).toBe("小雨 邀请你一起管理“小宝”的阅读");
  });
});

describe("阅读：数据来源", () => {
  it("版本没变不请求快照，缓存按账号保存", async () => {
    const paths: string[] = [];
    const store = new Map<string, unknown>();
    const versions: Record<string, number> = { a: 1, b: 1 };
    const io = {
      status: async () => ({ cloud: true, online: true, supported: true, userId: "me", userName: "" }),
      request: (async (_method: string, path: string) => {
        paths.push(path);
        if (path === "readers") return { readers: Object.entries(versions).map(([id, version]) => reader(id, { version })), invites: [], sent: [] };
        const id = path.split("/")[1];
        return snap(reader(id, { version: versions[id] }), []);
      }) as never,
      onChanged: async () => () => undefined
    };
    const storage = { get: ((key: string, fallback: unknown) => store.get(key) ?? fallback) as never, set: (key: string, value: unknown) => void store.set(key, value) };
    const source = createReadingSource("me", io, storage);
    await source.refresh();
    expect(paths).toEqual(["readers", "readers/a/snapshot", "readers/b/snapshot"]);
    paths.length = 0;
    versions.b = 2;
    await source.refresh();
    expect(paths).toEqual(["readers", "readers/b/snapshot"]);
    paths.length = 0;
    const next = createReadingSource("me", io, storage);
    await next.restore();
    await next.refresh();
    expect(paths).toEqual(["readers"]);
    expect([...store.keys()]).toEqual(["attention:me"]);
  });
});
