import { describe, expect, it } from "vitest";
import {
  activeTypers,
  callResultText,
  formatCallDuration,
  composeMessages,
  attachmentError,
  attachmentKindFor,
  formatFileSize,
  isImageName,
  messageSummary,
  toReplyPreview,
  typingText,
  applyRecall,
  buildMessageRows,
  capMessages,
  highlightParts,
  searchSnippet,
  withoutMessages,
  canDeleteForEveryone,
  canRecall,
  dropDeleted,
  conversationPreview,
  formatDividerTime,
  formatListTime,
  formatUnread,
  matchesKeyword,
  mergeMessages,
  parseMessageSegments,
  quoteText,
  recallNotice,
  reconcilePending,
  sortConversations,
  todoDraftFromMessage,
  totalUnread,
  withNewMessage,
  type PendingMessage
} from "./chat";
import type { ChatConversation, ChatMessage } from "./types";

const at = (hour: number, minute = 0, day = 3) => new Date(2026, 11, day, hour, minute).toISOString();

const message = (id: number, extra: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  conversationId: "c1",
  senderId: "u2",
  senderName: "张三",
  msgType: "text",
  content: `消息 ${id}`,
  createdAt: at(9, id),
  ...extra
});

const conversation = (id: string, extra: Partial<ChatConversation> = {}): ChatConversation => ({
  id,
  kind: "group",
  name: id,
  memberCount: 3,
  unreadCount: 0,
  lastReadMsgId: 0,
  muted: false,
  myRole: "member",
  createdAt: at(8),
  ...extra
});

describe("会话列表", () => {
  it("汇总未读并在超过 99 时显示 99+", () => {
    expect(totalUnread([conversation("a", { unreadCount: 60 }), conversation("b", { unreadCount: 45 })])).toBe(105);
    expect(formatUnread(0)).toBe("");
    expect(formatUnread(99)).toBe("99");
    expect(formatUnread(105)).toBe("99+");
  });

  it("按最后消息时间倒序，没有消息的按创建时间", () => {
    const sorted = sortConversations([
      conversation("old", { lastMessageAt: at(9) }),
      conversation("empty", { createdAt: at(10) }),
      conversation("new", { lastMessageAt: at(11) })
    ]);
    expect(sorted.map(item => item.id)).toEqual(["new", "empty", "old"]);
  });

  it("预览区分本人、私聊、群聊与撤回", () => {
    const last = message(1, { content: "第一行\n第二行" });
    expect(conversationPreview(conversation("g", { lastMessage: last }), "me")).toBe("张三：第一行 第二行");
    expect(conversationPreview(conversation("d", { kind: "direct", lastMessage: last }), "me")).toBe("第一行 第二行");
    expect(conversationPreview(conversation("g", { lastMessage: last }), "u2")).toBe("我：第一行 第二行");
    const gone = { ...last, content: "", recalledAt: at(9, 2), recalledBy: "u2" };
    expect(conversationPreview(conversation("g", { lastMessage: gone }), "me")).toBe("张三 撤回了一条消息");
    expect(conversationPreview(conversation("g"), "me")).toBe("暂无消息");
  });

  it("时间按今天、昨天与更早分别显示", () => {
    const now = new Date(2026, 11, 3, 18, 0);
    expect(formatListTime(at(9, 5), now)).toBe("09:05");
    expect(formatListTime(at(9, 5, 2), now)).toBe("昨天");
    expect(formatListTime(at(9, 5, 1), now)).toBe("12-01");
    expect(formatListTime(new Date(2025, 0, 2).toISOString(), now)).toBe("2025-01-02");
    expect(formatDividerTime(at(9, 5, 2), now)).toBe("昨天 09:05");
    expect(formatListTime(null, now)).toBe("");
  });

  it("搜索要求所有关键词命中", () => {
    expect(matchesKeyword("项目 张", "项目组", "张三：好的")).toBe(true);
    expect(matchesKeyword("项目 李", "项目组", "张三：好的")).toBe(false);
    expect(matchesKeyword("  ", "任意")).toBe(true);
  });
});

describe("消息流", () => {
  it("间隔 5 分钟插入时间线，连续发言只显示一次名字", () => {
    const rows = buildMessageRows(
      [
        message(1, { createdAt: at(9, 0) }),
        message(2, { createdAt: at(9, 1) }),
        message(3, { createdAt: at(9, 2), senderId: "me", senderName: "我" }),
        message(4, { createdAt: at(9, 10) }),
        message(5, { createdAt: at(9, 11), msgType: "system", content: "李四 加入了群聊" })
      ],
      { currentUserId: "me", direct: false }
    );
    expect(rows.map(row => row.type)).toEqual(["time", "message", "message", "message", "time", "message", "notice"]);
    expect(rows.flatMap(row => (row.type === "message" ? [row.showSender] : []))).toEqual([true, false, false, true]);
  });

  it("撤回提示区分本人与群主操作", () => {
    const base = message(1, { recalledAt: at(9), recalledBy: "u2" });
    expect(recallNotice(base, "u2")).toBe("你撤回了一条消息");
    expect(recallNotice({ ...base, recalledBy: "boss" }, "me")).toBe("群主撤回了 张三 的一条消息");
    expect(recallNotice({ ...base, recalledBy: "boss" }, "boss")).toBe("你撤回了 张三 的一条消息");
    expect(recallNotice({ ...base, recalledBy: "boss" }, "u2")).toBe("群主撤回了你的一条消息");
  });

  it("本人 2 分钟内可撤回，群主不受时限", () => {
    const mine = message(1, { senderId: "me", createdAt: at(9, 0) });
    const sent = Date.parse(mine.createdAt);
    expect(canRecall(mine, { currentUserId: "me", groupOwner: false, now: sent + 119_000 })).toBe(true);
    expect(canRecall(mine, { currentUserId: "me", groupOwner: false, now: sent + 120_000 })).toBe(false);
    expect(canRecall(mine, { currentUserId: "other", groupOwner: false, now: sent })).toBe(false);
    expect(canRecall(mine, { currentUserId: "boss", groupOwner: true, now: sent + 999_000 })).toBe(true);
    expect(canRecall({ ...mine, msgType: "system" }, { currentUserId: "me", groupOwner: true })).toBe(false);
  });

  it("撤回同时更新引用它的消息", () => {
    const reply = message(2, { replyTo: { id: 1, senderName: "张三", content: "原文", recalled: false } });
    const [first, second] = applyRecall([message(1), reply], 1, "u2", at(9, 3));
    expect(first.content).toBe("");
    expect(first.recalledAt).toBe(at(9, 3));
    expect(quoteText(second.replyTo!)).toBe("原消息已撤回");
  });

  it("合并按 ID 去重排序，确认过的待发消息移除", () => {
    const merged = mergeMessages([message(3), message(1)], [message(2), message(3, { content: "更新" })]);
    expect(merged.map(item => item.id)).toEqual([1, 2, 3]);
    expect(merged[2].content).toBe("更新");
    const pending: PendingMessage[] = ["a", "b"].map(clientMsgId => ({
      clientMsgId,
      content: "x",
      replyTo: null,
      createdAt: at(9),
      status: "sending"
    }));
    const left = reconcilePending(pending, [message(4, { senderId: "me", clientMsgId: "a" }), message(5, { clientMsgId: "b" })], "me");
    expect(left.map(item => item.clientMsgId)).toEqual(["b"]);
  });

  it("新消息只对没见过的他人消息计未读", () => {
    const start = conversation("g", { lastMessage: message(5), lastReadMsgId: 5 });
    const next = withNewMessage(start, message(6), "me");
    expect(next.unreadCount).toBe(1);
    expect(withNewMessage(next, message(6), "me").unreadCount).toBe(1);
    expect(withNewMessage(next, message(4), "me")).toBe(next);
    expect(withNewMessage(next, message(7, { senderId: "me" }), "me").unreadCount).toBe(1);
  });
});

describe("正文分段", () => {
  it("识别代码块、行内代码与链接", () => {
    expect(parseMessageSegments("看 `npm test`：\n```sh\npnpm build\n```\n详见 https://example.com/a?b=1。")).toEqual([
      { type: "text", value: "看 " },
      { type: "code", value: "npm test" },
      { type: "text", value: "：" },
      { type: "codeblock", lang: "sh", value: "pnpm build" },
      { type: "text", value: "详见 " },
      { type: "link", value: "https://example.com/a?b=1" },
      { type: "text", value: "。" }
    ]);
  });

  it("链接末尾的标点不算在内，成对括号保留", () => {
    const links = parseMessageSegments("(见 https://zh.wikipedia.org/wiki/A_(b)) http://x.io/y.")
      .filter(item => item.type === "link")
      .map(item => item.value);
    expect(links).toEqual(["https://zh.wikipedia.org/wiki/A_(b)", "http://x.io/y"]);
  });

  it("HTML、其他协议与未闭合的围栏按纯文本处理", () => {
    const text = "<img src=x onerror=alert(1)> javascript:alert(1)\n```\n没有结束";
    expect(parseMessageSegments(text)).toEqual([{ type: "text", value: text }]);
  });
});

describe("消息转待办", () => {
  it("短消息作标题并注明来源", () => {
    expect(todoDraftFromMessage({ content: " 周五交报告 ", senderName: "张三" })).toEqual({
      description: "周五交报告",
      stickyContent: "来自聊天 · 张三"
    });
  });

  it("多行或超长时首行作标题、全文进正文", () => {
    const content = "发布清单\n1. 打包\n2. 上传";
    const draft = todoDraftFromMessage({ content, senderName: "李四" });
    expect(draft.description).toBe("发布清单");
    expect(draft.stickyContent).toBe(`${content}\n\n来自聊天 · 李四`);
    const long = todoDraftFromMessage({ content: "长".repeat(80), senderName: "李四" });
    expect(long.description).toBe(`${"长".repeat(60)}…`);
    expect(long.stickyContent).toContain("长".repeat(80));
  });
});

describe("限量加载、删除与搜索（v3.2.4）", () => {
  const list = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => message(from + i));

  it("超出上限时按方向裁剪", () => {
    const newest = capMessages(list(1, 5), "newest", 3);
    expect(newest.messages.map(item => item.id)).toEqual([3, 4, 5]);
    expect(newest.trimmed).toBe(true);
    const oldest = capMessages(list(1, 5), "oldest", 3);
    expect(oldest.messages.map(item => item.id)).toEqual([1, 2, 3]);
    expect(capMessages(list(1, 3), "newest", 3).trimmed).toBe(false);
  });

  it("删除只去掉指定的消息", () => {
    expect(withoutMessages(list(1, 4), [2, 4, 9]).map(item => item.id)).toEqual([1, 3]);
  });

  it("对所有人删除时引用它的消息不再显示引用内容", () => {
    const reply = message(3, { replyToId: 1, replyTo: { id: 1, senderName: "张三", content: "原文", recalled: false } });
    expect(withoutMessages([message(1), reply], [1])[0].replyTo?.content).toBe("原文");
    expect(withoutMessages([message(1), reply], [1], true)[0].replyTo).toBeNull();
  });

  it("补拉时去掉断线期间被删除的消息", () => {
    const ids = (page: { messages: ChatMessage[]; hasMore: boolean }, knownId: number) =>
      dropDeleted(list(1, 6), page, knownId).map(item => item.id);
    // 最新一页从 3 开始：3 以前的不在比对范围内，6 是请求期间才到的。
    expect(ids({ messages: [message(3), message(5)], hasMore: true }, 5)).toEqual([1, 2, 3, 5, 6]);
    expect(ids({ messages: [message(3), message(5)], hasMore: false }, 6)).toEqual([3, 5]);
    expect(ids({ messages: [], hasMore: false }, 6)).toEqual([]);
  });

  it("只有自己发的消息可以对所有人删除，群主不限", () => {
    const own = { currentUserId: "u2", groupOwner: false };
    const other = { currentUserId: "me", groupOwner: false };
    expect(canDeleteForEveryone(message(1), own)).toBe(true);
    expect(canDeleteForEveryone(message(1), other)).toBe(false);
    expect(canDeleteForEveryone(message(1), { ...other, groupOwner: true })).toBe(true);
    expect(canDeleteForEveryone(message(1, { recalledAt: at(9), recalledBy: "u2" }), own)).toBe(false);
    expect(canDeleteForEveryone(message(1, { msgType: "system" }), { ...own, groupOwner: true })).toBe(false);
    expect(canDeleteForEveryone(message(1, { msgType: "call" }), own)).toBe(false);
  });

  it("搜索高亮忽略大小写并转义正则字符", () => {
    expect(highlightParts("发布 Build 清单 build", "build")).toEqual([
      { text: "发布 ", match: false },
      { text: "Build", match: true },
      { text: " 清单 ", match: false },
      { text: "build", match: true }
    ]);
    expect(highlightParts("a+b=c", "a+b")).toEqual([
      { text: "a+b", match: true },
      { text: "=c", match: false }
    ]);
    expect(highlightParts("文字", "")).toEqual([{ text: "文字", match: false }]);
  });

  it("搜索摘要从命中处附近开始", () => {
    const long = `${"前".repeat(100)}关键字${"后".repeat(100)}`;
    const snippet = searchSnippet(long, "关键字", 40);
    expect(snippet.startsWith("…")).toBe(true);
    expect(snippet.endsWith("…")).toBe(true);
    expect(snippet).toContain("关键字");
    expect(searchSnippet("短消息\n第二行", "第二")).toBe("短消息 第二行");
  });
});

describe("v3.2.6 图片、文件与正在输入", () => {
  const limits = { imageMaxBytes: 10 * 1024 * 1024, fileMaxBytes: 50 * 1024 * 1024 };

  it("附件消息的摘要显示类型与文件名", () => {
    expect(messageSummary({ msgType: "image", content: "a.png" })).toBe("[图片]");
    expect(messageSummary({ msgType: "file", content: "报告\n.pdf" })).toBe("[文件] 报告 .pdf");
    expect(messageSummary({ msgType: "unknown", content: "x" })).toBe("[暂不支持的消息]");
  });

  it("文件大小按 B / KB / MB 显示", () => {
    expect(formatFileSize(512)).toBe("512 B");
    expect(formatFileSize(1536)).toBe("1.5 KB");
    expect(formatFileSize(10 * 1024 * 1024)).toBe("10.0 MB");
  });

  it("按扩展名与大小决定按图片还是文件发送", () => {
    expect(attachmentKindFor("截图.PNG", 1024, limits)).toBe("image");
    expect(attachmentKindFor("a.svg", 1024, limits)).toBe("file");
    expect(attachmentKindFor("big.jpg", 11 * 1024 * 1024, limits)).toBe("file");
    expect(isImageName("noext")).toBe(false);
  });

  it("超过上限或空文件不能发送", () => {
    expect(attachmentError("image", 11 * 1024 * 1024, limits)).toBe("图片不能超过 10.0 MB");
    expect(attachmentError("file", 0, limits)).toBe("不能发送空文件");
    expect(attachmentError("file", 1024, limits)).toBe("");
  });

  it("正在输入的文案与过期", () => {
    const now = 1_000;
    const entries = { a: { name: "张三", until: 2_000 }, b: { name: "李四", until: 500 } };
    expect(activeTypers(entries, now)).toEqual(["张三"]);
    expect(typingText(["张三"], true)).toBe("对方正在输入…");
    expect(typingText(["张三", "李四"], false)).toBe("张三、李四 正在输入…");
    expect(typingText(["甲", "乙", "丙"], false)).toBe("甲、乙 等 3 人正在输入…");
    expect(typingText([], false)).toBe("");
  });

  it("图片与文件消息也可以撤回，引用时显示摘要", () => {
    const message = {
      id: 9,
      conversationId: "c",
      senderId: "me",
      senderName: "我",
      msgType: "file" as const,
      content: "a.zip",
      createdAt: new Date(10_000).toISOString()
    };
    expect(canRecall(message, { currentUserId: "me", groupOwner: false, now: 20_000 })).toBe(true);
    expect(toReplyPreview(message).content).toBe("[文件] a.zip");
  });
});


describe("图文草稿", () => {
  it("附件按选择顺序排在正文之前，只引用一次，每条有独立重试键", () => {
    const quote = { id: 3, content: "文档", senderName: "张三", recalled: false };
    const batch = composeMessages("\n说明  ", [
      { kind: "file", name: "a.pdf", size: 42 },
      { kind: "image", name: "b.png", size: 64 }
    ], quote);
    expect(batch.map(item => item.content)).toEqual(["a.pdf", "b.png", "说明"]);
    expect(batch.map(item => item.replyTo)).toEqual([quote, null, null]);
    expect(new Set(batch.map(item => item.clientMsgId)).size).toBe(3);
  });

  it("允许单发附件，拒绝空消息和超长文字", () => {
    const files = [{ kind: "file" as const, name: "a.pdf", size: 42 }];
    expect(composeMessages("  ", [], null)).toEqual([]);
    expect(composeMessages("  ", files, null)).toHaveLength(1);
    expect(composeMessages("文".repeat(4001), files, null)).toEqual([]);
  });
});

describe("置顶与通话记录（v3.2.17）", () => {
  it("置顶的会话排在最前，组内仍按最近消息", () => {
    const list = [
      conversation("a", { lastMessageAt: at(12) }),
      conversation("b", { lastMessageAt: at(9), pinnedAt: at(8) }),
      conversation("c", { lastMessageAt: at(10), pinnedAt: at(7) })
    ];
    expect(sortConversations(list).map(item => item.id)).toEqual(["c", "b", "a"]);
  });

  it("通话结果按本人是不是呼叫方说明", () => {
    expect(formatCallDuration(125)).toBe("02:05");
    expect(formatCallDuration(3725)).toBe("1:02:05");
    expect(callResultText({ result: "completed", durationSeconds: 5 }, true)).toBe("通话时长 00:05");
    expect(callResultText({ result: "missed", durationSeconds: 0 }, false)).toBe("未接听");
    expect(callResultText({ result: "missed", durationSeconds: 0 }, true)).toBe("对方无应答");
    expect(callResultText({ result: "declined", durationSeconds: 0 }, true)).toBe("对方已拒绝");
  });

  it("通话记录在会话列表显示说明，不能撤回", () => {
    const record = message(1, { msgType: "call", content: "语音通话 02:05", call: { result: "completed", durationSeconds: 125 } });
    expect(messageSummary(record)).toBe("[语音通话 02:05]");
    expect(canRecall(record, { currentUserId: "u2", groupOwner: true })).toBe(false);
  });
});
