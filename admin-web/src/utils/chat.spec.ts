import { describe, expect, it } from "vitest";
import type { ChatConversation, ChatMessage } from "../types";
import {
  RECONNECT_MAX_MS,
  RECONNECT_MIN_MS,
  applyNewMessage,
  conversationTitle,
  mergeMessages,
  messagePreview,
  nextBackoff,
  pushLog
} from "./chat";

const message = (id: number, extra: Partial<ChatMessage> = {}): ChatMessage => ({
  id,
  conversationId: "c1",
  senderId: "u2",
  senderName: "小王",
  msgType: "text",
  content: `消息 ${id}`,
  replyToId: null,
  replyTo: null,
  clientMsgId: null,
  createdAt: "2026-12-09T01:00:00.000Z",
  recalledAt: null,
  recalledBy: null,
  ...extra
});

const conversation = (id: string, extra: Partial<ChatConversation> = {}): ChatConversation => ({
  id,
  kind: "group",
  name: `群 ${id}`,
  ownerId: null,
  peer: null,
  memberCount: 3,
  lastMessage: null,
  lastMessageAt: null,
  unreadCount: 0,
  lastReadMsgId: 0,
  muted: false,
  myRole: "member",
  createdAt: "2026-12-01T00:00:00.000Z",
  ...extra
});

describe("mergeMessages", () => {
  it("去重、升序，新的覆盖旧的，超出上限丢最旧的", () => {
    const merged = mergeMessages([message(3), message(1)], [message(2), message(3, { recalledAt: "x" })], 2);
    expect(merged.map((item) => item.id)).toEqual([2, 3]);
    expect(merged[1].recalledAt).toBe("x");
  });
});

describe("applyNewMessage", () => {
  it("移到最前并累计未读；本人或正在看时不计未读", () => {
    const list = [conversation("c0"), conversation("c1")];
    const next = applyNewMessage(list, message(5), { currentUserId: "u1", viewing: false })!;
    expect(next.map((item) => item.id)).toEqual(["c1", "c0"]);
    expect(next[0].unreadCount).toBe(1);
    expect(applyNewMessage(list, message(6, { senderId: "u1" }), { currentUserId: "u1", viewing: false })![0].unreadCount).toBe(0);
    expect(applyNewMessage(list, message(7), { currentUserId: "u1", viewing: true })![0].unreadCount).toBe(0);
    expect(applyNewMessage(list, message(8, { conversationId: "zz" }), { currentUserId: "u1", viewing: false })).toBeNull();
  });
});

describe("显示文案", () => {
  it("私聊用对方昵称，撤回与长文本摘要", () => {
    const peer = { id: "u2", username: "wang", nickname: "", online: true, lastActiveAt: null };
    expect(conversationTitle(conversation("d", { kind: "direct", peer }))).toBe("wang");
    expect(conversationTitle(conversation("d", { kind: "direct", peer: null }))).toBe("（账号已删除）");
    expect(messagePreview(message(1, { recalledAt: "x" }))).toBe("消息已撤回");
    expect(messagePreview(message(1, { content: "a\n  b" }))).toBe("a b");
    expect(messagePreview(message(1, { msgType: "file", content: "报告.pdf" }))).toBe("[文件] 报告.pdf");
    expect(messagePreview(message(1, { msgType: "image", content: "a.png" }))).toBe("[图片] a.png");
    expect(messagePreview(message(1, { content: "x".repeat(50) }), 10)).toBe(`${"x".repeat(10)}…`);
  });
});

describe("调试日志与退避", () => {
  it("新的在前并截断", () => {
    let log = pushLog([], { seq: 1, at: "t", event: "chat", data: "a" }, 2);
    log = pushLog(log, { seq: 2, at: "t", event: "chat", data: "b" }, 2);
    log = pushLog(log, { seq: 3, at: "t", event: "chat", data: "c" }, 2);
    expect(log.map((item) => item.seq)).toEqual([3, 2]);
  });

  it("退避翻倍并封顶", () => {
    expect(nextBackoff(0)).toBe(RECONNECT_MIN_MS);
    expect(nextBackoff(RECONNECT_MIN_MS)).toBe(RECONNECT_MIN_MS * 2);
    expect(nextBackoff(RECONNECT_MAX_MS)).toBe(RECONNECT_MAX_MS);
  });
});
