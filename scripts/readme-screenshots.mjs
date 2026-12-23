// 生成 README 用的界面截图：真实前端页面 + e2e/tauri-mock.js 模拟运行时 + 下面的虚构示例数据。
// 用法：pnpm exec playwright install chromium（仅首次），然后 node scripts/readme-screenshots.mjs [场景名…]
// 产物写入 docs/images/*.webp。时间固定在 BASE，改界面后重跑即可得到可比对的图。
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.env.TZ = "Asia/Shanghai";
const { chromium } = await import("@playwright/test");
const { createServer } = await import("vite");

const root = fileURLToPath(new URL("..", import.meta.url));
const outDir = `${root}docs/images/`;
const BASE = new Date(2026, 11, 16, 10, 20, 0);
const QUALITY = 0.86;

// ---- 示例数据（全部虚构） ----
const pad = value => String(value).padStart(2, "0");
const day = offset => {
  const date = new Date(BASE);
  date.setDate(date.getDate() + offset);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
};
const at = (offset, hour, minute = 0) => `${day(offset)}T${pad(hour)}:${pad(minute)}:00`;
const utc = minutesAgo => new Date(BASE.getTime() - minutesAgo * 60_000).toISOString();

const task = (id, description, extra = {}) => ({
  id, description, type: "ONE_TIME", status: "PENDING", createdAt: at(-4, 9), completedAt: null, reminderTime: null,
  updatedAt: at(-1, 9), deletedAt: null, stickyContent: "", tags: [], priority: 0, dueAt: null, stickyColor: "",
  sortOrder: null, project: "", urgent: false, ...extra
});
const done = (id, description, offset, hour, extra = {}) =>
  task(id, description, { status: "COMPLETED", createdAt: at(offset - 2, 9), completedAt: at(offset, hour), ...extra });
const recurring = (id, description, extra = {}) => ({
  id, description, type: "RECURRING", status: "PENDING", createdAt: at(-60, 9), intervalMinutes: 60, lastTriggered: at(-1, 9),
  nextTrigger: at(1, 9), isPaused: false, repeatMode: "DAILY", scheduleTime: "09:00", tags: [], endsOn: null, remainingCount: null, ...extra
});

const NOTES = {
  release: "- [x] 更新日志定稿\n- [x] 回归测试\n- [ ] 灰度 10%\n- [ ] 全量发布\n\n**回滚负责人**：小波",
  trip: "**元旦去厦门**\n\n- [x] 订高铁票\n- [ ] 订民宿（鼓浪屿）\n- [ ] 充电宝、雨伞\n- [ ] 沙坡尾 → 环岛路",
  idea: "读《置身事内》\n\n> 地方政府的钱从哪里来，又花到哪里去？\n\n1. 土地财政\n2. 城投与地方债"
};

const tasks = [
  task("t-release", "v2.4 发布清单", { tags: ["工作"], project: "版本发布", priority: 3, urgent: true, dueAt: at(0, 18), reminderTime: at(0, 16), stickyContent: NOTES.release, stickyColor: "blue", stickyIsOpen: true }),
  task("t-report", "写季度总结报告", { tags: ["工作"], project: "季度总结", priority: 3, dueAt: at(2, 18), reminderTime: at(2, 15), stickyContent: "- [x] 收集数据\n- [x] 写初稿\n- [ ] 请组长审阅\n- [ ] 提交", stickyColor: "purple" }),
  task("t-parcel", "取快递", { tags: ["生活"], priority: 1, urgent: true, dueAt: at(0, 19), reminderTime: at(0, 18, 30) }),
  task("t-review", "评审接口设计", { tags: ["工作"], project: "版本发布", priority: 2, urgent: true, dueAt: at(0, 14, 30), reminderTime: at(0, 14, 15) }),
  task("t-dentist", "预约牙医洗牙", { tags: ["健康"], priority: 1, dueAt: at(3, 10), reminderTime: at(3, 9) }),
  task("t-trip", "元旦旅行准备", { tags: ["生活"], project: "厦门旅行", priority: 2, dueAt: at(9, 20), reminderTime: at(8, 20), stickyContent: NOTES.trip, stickyColor: "yellow", stickyIsOpen: true }),
  task("t-course", "报名 Rust 进阶课", { tags: ["学习"], priority: 2, dueAt: at(5, 21), reminderTime: at(5, 20) }),
  task("t-card", "给奶奶寄生日贺卡", { tags: ["家人"], priority: 1, dueAt: at(6, 12), reminderTime: at(6, 11) }),
  task("t-clean", "整理旧照片", { tags: ["生活"] }),
  task("t-book", "读书笔记", { isNote: true, stickyContent: NOTES.idea, stickyColor: "green", stickyIsOpen: true }),
  done("d-1", "回复客户邮件", 0, 9, { tags: ["工作"], dueAt: at(0, 9, 30) }),
  done("d-2", "提交报销单", -1, 16, { tags: ["工作"] }),
  done("d-3", "交电费", -1, 20, { tags: ["生活"] }),
  done("d-4", "准备周会材料", -2, 9, { tags: ["工作"], project: "版本发布" }),
  ...Array.from({ length: 62 }, (_, i) =>
    done(`h-${i}`, ["整理会议纪要", "修复登录问题", "跑步 5 公里", "更新文档", "买水果"][i % 5], -3 - Math.floor(i * 1.25), 10 + (i % 8), {
      tags: [["工作", "工作", "健康", "学习", "生活"][i % 5]],
      project: i % 5 === 1 ? "版本发布" : i % 5 === 3 ? "季度总结" : ""
    })
  )
];

const recurringTasks = [
  recurring("r-standup", "站会", { repeatMode: "WORKDAY", scheduleTime: "09:30", tags: ["工作"], nextTrigger: at(1, 9, 30) }),
  recurring("r-water", "起身喝水", { repeatMode: "INTERVAL_RANGE", intervalMinutes: 60, startTime: "09:00", endTime: "18:00", tags: ["健康"], nextTrigger: at(0, 11), repeatOptions: { restPeriods: [{ start: "12:00", end: "14:00" }] } }),
  recurring("r-weekly", "写周报", { repeatMode: "WEEKLY", scheduleTime: "17:00", scheduleWeekday: 5, scheduleWeekdays: 0b0010000, tags: ["工作"], nextTrigger: at(2, 17), repeatOptions: { todoOnTrigger: true } }),
  recurring("r-gym", "健身", { repeatMode: "WEEKLY", scheduleTime: "19:30", scheduleWeekday: 2, scheduleWeekdays: 0b0101010, tags: ["健康"], nextTrigger: at(1, 19, 30) }),
  recurring("r-rent", "交房租", { repeatMode: "MONTHLY_LAST_DAY", scheduleTime: "20:00", tags: ["生活"], nextTrigger: at(15, 20), repeatOptions: { advanceDays: 2, advanceWorkday: true } }),
  recurring("r-birthday", "妈妈生日", { repeatMode: "LUNAR_YEARLY", scheduleTime: "09:00", scheduleDay: 15, tags: ["家人"], nextTrigger: "2027-09-15T09:00:00", repeatOptions: { month: 8, advanceDays: 3 } })
];

const reminderRecords = [];
const record = (id, reminderId, description, type, time, action) =>
  reminderRecords.push({ id, reminderId, description, type, triggerTime: time, closeTime: time, action, updatedAt: time, deletedAt: null });
for (let offset = -80; offset <= 0; offset += 1) {
  const weekday = new Date(`${day(offset)}T00:00:00`).getDay();
  if (weekday >= 1 && weekday <= 5) record(`rs${offset}`, "r-standup", "站会", "RECURRING", at(offset, 9, 30), offset % 11 === 0 && offset ? "SNOOZED" : "COMPLETED");
  for (const hour of offset ? [10, 16] : [10]) {
    record(`rw${offset}-${hour}`, "r-water", "起身喝水", "RECURRING", at(offset, hour), (offset + hour) % 5 === 0 && offset ? "DISMISSED" : "COMPLETED");
  }
}

// 日历用的后续触发时间（真实应用由后端预估）。
const upcoming = [];
for (const [taskId, weekdays, hour, minute] of [["r-standup", [1, 2, 3, 4, 5], 9, 30], ["r-weekly", [5], 17, 0], ["r-gym", [2, 4, 6], 19, 30]]) {
  const times = [];
  for (let offset = 1; offset <= 30; offset += 1) {
    // 2027-01-01 元旦放假，站会等跳过。
    if (day(offset) !== "2027-01-01" && weekdays.includes(new Date(`${day(offset)}T00:00:00`).getDay())) times.push(at(offset, hour, minute));
  }
  upcoming.push({ taskId, times, tempTime: null, advanceTime: null });
}
upcoming.push({ taskId: "r-rent", times: [at(15, 20)], tempTime: null, advanceTime: at(13, 20) });

const timeSessions = [];
[[0, 2], [-1, 5], [-2, 4], [-3, 0], [-4, 1], [-5, 6], [-6, 5], [-7, 3], [-8, 4], [-9, 5], [-12, 4], [-13, 6]].forEach(([offset, count]) => {
  for (let i = 0; i < count; i += 1) {
    const [taskId, description] = [["t-report", "写季度总结报告"], ["t-release", "v2.4 发布清单"], ["t-course", "报名 Rust 进阶课"]][i % 3];
    const hour = offset === 0 ? 8 : 9 + i;
    const minute = offset === 0 ? 20 + i * 30 : 0;
    const start = at(offset, hour, minute);
    timeSessions.push({
      id: `ts${offset}-${i}`, taskId, description, kind: "POMODORO", startedAt: start,
      endedAt: at(offset, hour + Math.floor((minute + 25) / 60), (minute + 25) % 60),
      durationSeconds: 1500, plannedSeconds: 1500, completed: true, updatedAt: start, deletedAt: null
    });
  }
});

const ME = "u-me";
const contacts = [
  { id: "u-alice", username: "alice", nickname: "林小满", online: true, lastActiveAt: null },
  { id: "u-bob", username: "bob", nickname: "小波", online: true, lastActiveAt: null },
  { id: "u-chen", username: "chen", nickname: "陈默", online: false, lastActiveAt: null }
];
const conversation = (id, kind, name, extra = {}) => ({
  id, kind, name, ownerId: null, peer: null, memberCount: 4, lastMessage: null, lastMessageAt: null, unreadCount: 0,
  lastReadMsgId: 99, muted: false, myRole: "member", createdAt: utc(60_000), ...extra
});
const message = (id, conversationId, senderId, minutesAgo, content, extra = {}) => ({
  id, conversationId, senderId, senderName: { [ME]: "小林", "u-alice": "林小满", "u-bob": "小波", "u-chen": "陈默" }[senderId], content,
  msgType: "text", replyToId: null, replyTo: null, clientMsgId: null, createdAt: utc(minutesAgo), recalledAt: null, recalledBy: null, ...extra
});
const attachment = (id, name, kind, size) => ({
  msgType: kind,
  attachment: { id, name, size, mime: kind === "image" ? "image/png" : "application/pdf", kind, sha256: id.replace(/[^0-9a-f]/g, "a").padEnd(64, "0"), available: true }
});
const chat = {
  contacts,
  conversations: [
    conversation("c-team", "group", "版本发布小组", { ownerId: ME, myRole: "owner", pinnedAt: utc(9000) }),
    conversation("c-alice", "direct", "林小满", { peer: contacts[0], memberCount: 2, unreadCount: 2, lastReadMsgId: 20 }),
    conversation("c-transfer", "transfer", "文件传输助手", { memberCount: 1 }),
    conversation("c-chen", "direct", "陈默", { peer: contacts[2], memberCount: 2 }),
    conversation("public-lobby", "channel", "公共大厅", { memberCount: 12, muted: true })
  ],
  members: {
    "c-team": [[ME, "xiaolin", "小林", "owner", true], ["u-alice", "alice", "林小满", "member", true], ["u-bob", "bob", "小波", "member", true], ["u-chen", "chen", "陈默", "member", false]]
      .map(([userId, username, nickname, role, online]) => ({ userId, username, nickname, role, online, enabled: true }))
  },
  pins: [{ conversationId: "c-team", messageId: 1, pinnedBy: ME, pinnedByName: "小林", pinnedAt: utc(50) }],
  messages: [
    message(1, "c-team", ME, 62, "v2.4 今天 18:00 发布，16:00 前完成回归测试"),
    message(2, "c-team", "u-bob", 14, "回归跑完了，全部通过 ✅"),
    message(3, "c-team", "u-bob", 14, "测试报告.pdf", attachment("fb1", "测试报告.pdf", "file", 1_258_291)),
    message(5, "c-team", "u-alice", 11, "数据看板.png", attachment("fb2", "数据看板.png", "image", 348_160)),
    message(6, "c-team", ME, 10, "很清楚 👍 我把它放进发布说明", { replyToId: 5, replyTo: { id: 5, senderId: "u-alice", senderName: "林小满", content: "[图片]", recalled: false } }),
    message(7, "c-team", "u-alice", 9, "好，下午两点半评审接口设计，别忘了"),
    message(21, "c-alice", "u-alice", 19, "周五一起吃午饭？"),
    message(22, "c-alice", "u-alice", 18, "我知道一家不错的面馆"),
    message(31, "c-transfer", ME, 180, "会议室投屏码 8806"),
    message(41, "c-chen", "u-chen", 1500, "合同已经寄出了"),
    message(51, "public-lobby", "u-bob", 2900, "欢迎新同事～")
  ]
};

// 阅读：最近三周的记录。
const reading = (() => {
  const book = (id, readerId, title, author, totalPages, category, status, extra = {}) => ({
    id, readerId, title, author, totalPages, category, status, startedOn: null, finishedOn: null, rating: null, review: "", cover: null,
    createdBy: ME, createdAt: utc(30_000), updatedAt: utc(3000), ...extra
  });
  const log = (id, readerId, bookId, bookTitle, offset, minutes, pageTo, together = false) => ({
    id, readerId, bookId, bookTitle, readOn: day(offset), minutes, pageTo, note: "", together, recordedBy: ME, createdAt: utc(-offset * 1440)
  });
  const logs = [];
  for (let offset = -26; offset <= -1; offset += 1) {
    if (offset % 9 === 0) continue;
    const old = offset < -14;
    logs.push(log(`lk${offset}`, "r-kid", old ? "b-3" : "b-1", old ? "窗边的小豆豆" : "小王子", offset, 15 + ((offset * -7) % 20), (old ? 27 + offset : 15 + offset) * 7, offset % 3 === 0));
  }
  return {
    readers: [
      { id: "r-me", kind: "self", name: "小林", color: "green", birthYear: null, selfUserId: ME, ownerId: ME, version: 3, createdAt: utc(60_000) },
      { id: "r-kid", kind: "managed", name: "朵朵", color: "rose", birthYear: 2018, selfUserId: null, ownerId: ME, version: 5, createdAt: utc(60_000) }
    ],
    invites: [],
    books: [
      book("b-1", "r-kid", "小王子", "圣埃克苏佩里", 120, "children", "reading", { startedOn: day(-14) }),
      book("b-2", "r-kid", "神奇校车", "乔安娜·柯尔", 48, "science", "reading", { startedOn: day(-4) }),
      book("b-3", "r-kid", "窗边的小豆豆", "黑柳彻子", 280, "children", "finished", { startedOn: day(-40), finishedOn: day(-15), rating: 5 }),
      book("b-4", "r-kid", "猜猜我有多爱你", "山姆·麦克布雷尼", 32, "picture", "finished", { startedOn: day(-50), finishedOn: day(-45), rating: 5 }),
      book("b-5", "r-kid", "夏洛的网", "E·B·怀特", 184, "children", "want")
    ],
    plans: [
      { id: "p-1", readerId: "r-kid", title: "十二月书单", period: "month", startDate: "2026-12-01", endDate: "2026-12-31", dailyMinutes: 20, weeklyDays: null, books: [{ bookId: "b-1" }, { bookId: "b-3" }, { bookId: "b-2" }], note: "", createdBy: ME, createdAt: utc(20_000), updatedAt: utc(20_000) }
    ],
    logs,
    activities: [{ id: 1, readerId: "r-kid", actorId: "u-mom", actorName: "妈妈", summary: "记录了阅读《小王子》20 分钟（亲子共读）", createdAt: utc(800) }]
  };
})();

const driveNodes = (() => {
  let next = 1;
  const file = (name, mime, size) => {
    const id = `fd${next}`;
    return { id, name, size, mime, kind: mime.startsWith("image/") ? "image" : "file", sha256: `d${next}`.padEnd(64, "0"), available: true };
  };
  const node = (name, parentId, attachment, minutesAgo) => ({
    id: `n-${next++}`, parentId, kind: attachment ? "file" : "folder", name, size: attachment?.size ?? 0, file: attachment,
    createdBy: ME, createdByName: "小林", createdAt: utc(minutesAgo), updatedAt: utc(minutesAgo), canManage: true, source: null
  });
  const work = node("项目资料", null, null, 3000);
  const travel = node("厦门旅行", null, null, 1600);
  return {
    personal: [
      work, travel,
      node("接口设计.docx", work.id, file("接口设计.docx", "application/octet-stream", 184_320), 2900),
      node("里程碑.xlsx", work.id, file("里程碑.xlsx", "application/octet-stream", 92_160), 2800),
      node("行程单.pdf", travel.id, file("行程单.pdf", "application/pdf", 412_000), 1500),
      node("季度总结.pptx", null, file("季度总结.pptx", "application/octet-stream", 8_912_000), 300),
      node("预算表.xlsx", null, file("预算表.xlsx", "application/octet-stream", 148_000), 900),
      node("租房合同.pdf", null, file("租房合同.pdf", "application/pdf", 1_920_000), 4000),
      node("设计素材.zip", null, file("设计素材.zip", "application/zip", 68_400_000), 5200)
    ]
  };
})();

const cloudUser = { userId: ME, username: "xiaolin", nickname: "小林", role: "user" };
const SEED = {
  withDefaults: true, tasks, recurringTasks, reminderRecords, timeSessions, chat, reading, drive: { nodes: driveNodes },
  settings: { appMode: "cloud", cloudUserId: ME, cloudUsername: "xiaolin", cloudNickname: "小林" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, lastSyncTime: at(0, 10, 19), serverUrl: "https://cloud.example.com", defaultServerUrl: "https://cloud.example.com", ...cloudUser }
};

// 模拟运行时里的示例账号名换成截图用的虚构名字。
const MOCK = readFileSync(`${root}e2e/tauri-mock.js`, "utf8").replaceAll('nickname: "周"', 'nickname: "小林"').replaceAll('username: "zhou"', 'username: "xiaolin"');

// ---- 截图 ----
const only = process.argv.slice(2);
const server = await createServer({ root, server: { port: 5198, strictPort: true, host: "127.0.0.1" }, logLevel: "error" });
await server.listen();
const browser = await chromium.launch();
mkdirSync(outDir, { recursive: true });

const openPage = async (path, { width, height, theme = "light", skin = "sky", tab, seed = {}, label, script = "" }) => {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2, locale: "zh-CN", timezoneId: "Asia/Shanghai" });
  page.on("pageerror", error => console.warn(`[${path}]`, error.message));
  await page.clock.setFixedTime(BASE);
  const metadata = label ? `window.__TAURI_INTERNALS__.metadata = ${JSON.stringify({ currentWindow: { label }, currentWebview: { label, windowLabel: label } })};` : "";
  await page.addInitScript({
    content: `localStorage.setItem("appTheme", "${theme}"); localStorage.setItem("appSkin", "${skin}"); ${tab ? `localStorage.setItem("activeTab", "${tab}");` : ""}
window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ ...SEED, ...seed })};\n${MOCK}\n${metadata}\n${script}`
  });
  await page.goto(`http://127.0.0.1:5198${path}`);
  return page;
};
const settle = async (page, ms = 900) => {
  await page.evaluate(() => document.fonts.ready);
  await page.mouse.move(0, 0);
  await page.waitForTimeout(ms);
};
const shoot = async (page, options = {}) => {
  await settle(page);
  const png = await page.screenshot({ omitBackground: true, ...options });
  await page.close();
  return png;
};
const dataUrl = png => `data:image/png;base64,${png.toString("base64")}`;
const renderHtml = async (html, width, height) => {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  await page.setContent(`<style>*{box-sizing:border-box}body{margin:0;font-family:system-ui,"PingFang SC","Microsoft YaHei",sans-serif}</style>${html}`);
  await page.waitForTimeout(200);
  const png = await page.screenshot({ omitBackground: true });
  await page.close();
  return png;
};
/** 用浏览器自带的编码器转 WebP，不需要额外工具。 */
const save = async (name, png) => {
  const page = await browser.newPage();
  const base64 = await page.evaluate(async ([url, quality]) => {
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = Object.assign(document.createElement("canvas"), { width: image.width, height: image.height });
    canvas.getContext("2d").drawImage(image, 0, 0);
    return canvas.toDataURL("image/webp", quality).split(",")[1];
  }, [dataUrl(png), QUALITY]);
  await page.close();
  const bytes = Buffer.from(base64, "base64");
  writeFileSync(`${outDir}${name}.webp`, bytes);
  console.log(`${name}.webp  ${Math.round(bytes.length / 1024)} KB`);
};

const MAIN = { width: 1200, height: 760 };
/** 预览命令在模拟运行时里返回空列表，这里补上日历要用的数据。 */
const UPCOMING = `{ const internals = window.__TAURI_INTERNALS__, invoke = internals.invoke.bind(internals);
internals.invoke = (cmd, args, options) => cmd === "preview_recurring_triggers" ? Promise.resolve(${JSON.stringify(upcoming)}) : invoke(cmd, args, options); }`;
const mainTab = (tab, { script = "", ...options } = {}) => openPage("/", { ...MAIN, tab, script: `${UPCOMING}\n${script}`, ...options });
const tool = (key, options = {}) => openPage("/standalone.html", { width: 1120, height: 720, label: `workbench-${key}`, ...options });
const todayPage = async options => {
  const page = await mainTab("today", options);
  // “需要关注”在启动约 5 秒后才核对数据。
  await page.locator(".attention-panel").waitFor({ timeout: 15_000 });
  return page;
};
/** 把几张窗口截图摆到一张背景上。每项：[图, 左, 上, 宽, 圆角]。 */
const compose = (width, height, windows) =>
  renderHtml(
    `<div style="position:relative;width:${width}px;height:${height}px;border-radius:18px;overflow:hidden;background:linear-gradient(135deg,#c9dcf7,#dfe6fb 45%,#cfeae4)">
     ${windows.map(([png, left, top, w, radius]) => `<img src="${dataUrl(png)}" style="position:absolute;left:${left}px;top:${top}px;width:${w}px;border-radius:${radius}px;box-shadow:0 14px 36px rgba(31,52,92,.24)">`).join("")}</div>`,
    width, height
  );
const note = id => openPage(`/sticky-note-item.html?noteId=${id}`, { width: 420, height: 300 });

const scenes = {
  today: async () => shoot(await todayPage()),
  calendar: async () => shoot(await mainTab("calendar")),
  quadrant: async () => shoot(await mainTab("quadrant")),
  recurring: async () => shoot(await mainTab("recurring")),
  focus: async () => shoot(await mainTab("focus")),
  stats: async () => {
    const page = await mainTab("stats");
    await page.getByText("近 30 天", { exact: true }).click();
    return shoot(page);
  },
  workbench: async () => shoot(await mainTab("workbench")),
  chat: async () => {
    const chart = await renderHtml(
      `<div style="width:640px;height:320px;padding:26px 32px;background:linear-gradient(135deg,#f5f9ff,#e8f1ff)"><b style="font-size:26px;color:#1e3a5f">近 7 天活跃用户</b>
       <div style="display:flex;gap:26px;align-items:flex-end;height:220px;margin-top:14px">${[100, 128, 116, 152, 170, 148, 206].map((h, i) => `<i style="flex:1;height:${h}px;border-radius:8px 8px 0 0;background:${i === 6 ? "#2f7cf6" : "#9cc3fb"}"></i>`).join("")}</div></div>`,
      640, 320
    );
    const page = await mainTab("chat", { height: 820, script: `window.__TAURI_MOCK__.chat.png = ${JSON.stringify(chart.toString("base64"))};` });
    await page.locator(".chat-item", { hasText: "版本发布小组" }).click();
    await page.locator(".chat-thread-name").waitFor();
    return shoot(page);
  },
  inventory: async () => shoot(await tool("inventory")),
  reading: async () => {
    const page = await tool("reading");
    await page.getByText("朵朵", { exact: true }).first().click();
    return shoot(page);
  },
  drive: async () => shoot(await tool("drive")),
  stickies: async () => {
    const [list, release, trip, book, popup] = await Promise.all([
      openPage("/sticky-todo-list.html", { width: 400, height: 520 }).then(page => shoot(page)),
      ...["t-release", "t-trip", "t-book"].map(id => note(id).then(page => shoot(page))),
      openPage("/notification.html", { width: 340, height: 154, seed: { notificationQueue: [{ recordId: "p", reminderId: "t-review", reminderType: "TASK", description: "评审接口设计", snoozeMinutes: 10, scheduledTime: null, sound: false }] } }).then(page => shoot(page))
    ]);
    return compose(1320, 700, [[list, 36, 90, 400, 14], [release, 460, 36, 400, 12], [trip, 884, 36, 400, 12], [book, 460, 366, 400, 12], [popup, 944, 510, 340, 14]]);
  },
  themes: async () => {
    const [sky, teal, graphite] = await Promise.all(
      [{ skin: "sky", theme: "light" }, { skin: "teal", theme: "light" }, { skin: "graphite", theme: "dark" }].map(async look => shoot(await todayPage(look)))
    );
    return compose(1320, 730, [[sky, 36, 36, 760, 12], [teal, 280, 124, 760, 12], [graphite, 524, 212, 760, 12]]);
  }
};

const names = Object.keys(scenes).filter(name => !only.length || only.includes(name));
const queue = [...names];
try {
  // 并发截图；页面多为等待，4 个一组即可。
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      for (let name = queue.shift(); name; name = queue.shift()) await save(name, await scenes[name]());
    })
  );
} finally {
  await browser.close();
  await server.close();
}
