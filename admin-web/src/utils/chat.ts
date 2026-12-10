// 后台聊天页的纯函数（v3.2.5，测试见 chat.spec.ts）。
import type { ChatConversation, ChatMessage } from "../types";

/** 调试面板最多保留的事件条数。 */
export const EVENT_LOG_LIMIT = 200;
/** 一个会话在页面里最多保留的消息条数。 */
export const MESSAGE_LIMIT = 300;
/** 事件流断线重连的退避区间（毫秒）。 */
export const RECONNECT_MIN_MS = 2000;
export const RECONNECT_MAX_MS = 15000;

/** 按 ID 去重合并并升序排列；同 ID 以新的为准（撤回等状态更新）。超出上限时丢掉最旧的。 */
export function mergeMessages(base: readonly ChatMessage[], incoming: readonly ChatMessage[], limit = MESSAGE_LIMIT) {
  const map = new Map<number, ChatMessage>();
  for (const message of base) map.set(message.id, message);
  for (const message of incoming) map.set(message.id, message);
  const merged = [...map.values()].sort((a, b) => a.id - b.id);
  return merged.length > limit ? merged.slice(merged.length - limit) : merged;
}

/** 收到新消息后更新会话摘要并移到最前；不在列表里的会话返回 null（需要重新拉列表）。 */
export function applyNewMessage(
  list: readonly ChatConversation[],
  message: ChatMessage,
  options: { currentUserId: string; viewing: boolean }
): ChatConversation[] | null {
  const index = list.findIndex((item) => item.id === message.conversationId);
  if (index < 0) return null;
  const current = list[index];
  const mine = message.senderId === options.currentUserId;
  const updated: ChatConversation = {
    ...current,
    lastMessage: message,
    lastMessageAt: message.createdAt,
    unreadCount: mine || options.viewing ? current.unreadCount : current.unreadCount + 1
  };
  return [updated, ...list.slice(0, index), ...list.slice(index + 1)];
}

/** 会话显示名：私聊为对方昵称。 */
export function conversationTitle(item: ChatConversation) {
  if (item.kind === "direct") return item.peer ? item.peer.nickname || item.peer.username : "（账号已删除）";
  return item.name || (item.kind === "channel" ? "公共大厅" : "群聊");
}

/** 消息正文：图片 / 文件消息显示类型与文件名（v3.2.6）。 */
export function messageText(message: Pick<ChatMessage, "msgType" | "content">) {
  if (message.msgType === "image") return `[图片] ${message.content}`;
  if (message.msgType === "file") return `[文件] ${message.content}`;
  return message.content;
}

/** 一行摘要：撤回的显示“消息已撤回”，压缩空白并截断。 */
export function messagePreview(message: ChatMessage | null, max = 40) {
  if (!message) return "";
  if (message.recalledAt) return "消息已撤回";
  const text = messageText(message).replace(/\s+/g, " ").trim();
  return text.length > max ? `${text.slice(0, max)}…` : text;
}

export interface EventLogEntry {
  seq: number;
  at: string;
  event: string;
  /** 载荷原文（过长时截断）。 */
  data: string;
}

/** 追加一条调试日志，新的在前，超出上限截断。 */
export function pushLog(log: readonly EventLogEntry[], entry: EventLogEntry, limit = EVENT_LOG_LIMIT) {
  const next = [entry, ...log];
  return next.length > limit ? next.slice(0, limit) : next;
}

/** 下次重连的等待时间（翻倍，封顶）。 */
export function nextBackoff(current: number) {
  return Math.min(RECONNECT_MAX_MS, Math.max(RECONNECT_MIN_MS, current * 2));
}
