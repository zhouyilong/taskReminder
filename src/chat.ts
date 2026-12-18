// 在线聊天（v3.1.1）的纯函数：列表展示、消息分组、正文分段、撤回判断与乐观发送合并（测试在 chat.spec.ts）。
import type { ChatCallRecord, ChatConversation, ChatFileLimits, ChatMessage, ChatReplyPreview, ChatUploadedFile } from "./types";

/** 与服务端一致（crates/core/src/chat.rs）。 */
export const PUBLIC_LOBBY_ID = "public-lobby";
export const MAX_MESSAGE_CHARS = 4000;
export const MAX_GROUP_NAME_CHARS = 40;
export const MAX_GROUP_MEMBERS = 100;
export const RECALL_WINDOW_MS = 120_000;
export const MESSAGE_PAGE = 50;
export const CATCH_UP_PAGE = 100;
/** v3.2.4：一个会话在内存中最多保留的消息条数，更早的请用历史搜索。 */
export const MAX_THREAD_MESSAGES = 200;
/** v3.2.4：按消息定位时加载的上下文条数，与搜索每页条数。 */
export const AROUND_PAGE = 40;
export const SEARCH_PAGE = 20;
/** v3.2.4：服务端聊天能力（健康接口 `chatFeatures`）。 */
export const CHAT_FEATURE_HIDE = "chat.hide";
/** 删除消息时可以同时从其他成员的聊天记录中删除；旧服务端会忽略这个参数，没有声明时不能显示该选项。 */
export const CHAT_FEATURE_DELETE_FOR_EVERYONE = "chat.delete_for_everyone";
export const CHAT_FEATURE_SEARCH = "chat.search";
/** v3.2.6：图片与文件、正在输入。 */
export const CHAT_FEATURE_FILES = "chat.files";
export const CHAT_FEATURE_TYPING = "chat.typing";
/** v3.2.16：个人头像与群头像。 */
export const CHAT_FEATURE_AVATARS = "chat.avatars";
/** v3.2.17：会话内置顶消息、会话列表置顶、收藏、语音通话。 */
export const CHAT_FEATURE_PINS = "chat.pins";
export const CHAT_FEATURE_CONVERSATION_PIN = "chat.conversation_pin";
export const CHAT_FEATURE_FAVORITES = "chat.favorites";
export const CHAT_FEATURE_CALLS = "chat.calls";
/** 微盘（v3.2.18）。 */
export const CHAT_FEATURE_DRIVE = "chat.drive";
/** 微盘分享链接（v3.2.23）。 */
export const CHAT_FEATURE_DRIVE_SHARE = "drive.share";
export const FAVORITE_PAGE = 30;
/** 输入时最多每 3 秒上报一次“正在输入”，接收方 6 秒没有新信号即隐藏。 */
export const TYPING_SEND_INTERVAL_MS = 3_000;
export const TYPING_DISPLAY_MS = 6_000;
/** 服务端没有返回上限时的默认值（与 crates/core 一致）。 */
export const DEFAULT_FILE_LIMITS: ChatFileLimits = { imageMaxBytes: 10 * 1024 * 1024, fileMaxBytes: 50 * 1024 * 1024 };
const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

const DIVIDER_GAP_MS = 5 * 60_000;
const TODO_TITLE_CHARS = 60;
const QUOTE_CHARS = 60;

/** 待发送的图片或文件（v3.2.6）：先上传，成功后记下 `uploaded`，重试时不再重复上传。 */
export interface PendingAttachment {
  kind: "image" | "file";
  name: string;
  size: number;
  /** 本机路径（选择或拖入的文件）或剪贴板里的文件（包括截图）。 */
  path?: string;
  clipboardFile?: File;
  progress?: number;
  /** 仅在当前窗口中有效的预览地址。 */
  previewUrl?: string;
  uploaded?: ChatUploadedFile;
}

/** 尚未得到服务端确认的本机消息。 */
export interface PendingMessage {
  clientMsgId: string;
  content: string;
  replyTo: ChatReplyPreview | null;
  createdAt: string;
  attachment?: PendingAttachment;
  status: "queued" | "sending" | "failed";
  error?: string;
}

/** 兼容单附件协议，文件按选择顺序发送，再发送文字。引用只出现一次。 */
export const composeMessages = (
  draft: string,
  files: PendingAttachment[],
  reply: ChatReplyPreview | null
): PendingMessage[] => {
  const text = draft.trimEnd().replace(/^[\r\n]+/, "");
  if (Array.from(text).length > MAX_MESSAGE_CHARS) return [];
  const parts: Array<{ content: string; attachment?: PendingAttachment }> =
    files.map(attachment => ({ content: attachment.name, attachment }));
  if (text.trim()) parts.push({ content: text });
  return parts.map((part, index) => ({
    ...part,
    clientMsgId: crypto.randomUUID(),
    createdAt: new Date().toISOString(),
    replyTo: index === 0 ? reply : null,
    status: "queued"
  }));
};

export const displayName = (person: { nickname?: string | null; username: string }) =>
  person.nickname?.trim() || person.username;

export const avatarText = (name: string) => Array.from(name.trim())[0]?.toUpperCase() ?? "?";

/** 超过 99 显示 `99+`，没有未读时为空串。 */
export const formatUnread = (count: number) => (count <= 0 ? "" : count > 99 ? "99+" : String(count));

export const totalUnread = (conversations: readonly ChatConversation[]) =>
  conversations.reduce((sum, item) => sum + Math.max(0, item.unreadCount), 0);

const activityTime = (item: ChatConversation) => Date.parse(item.lastMessageAt ?? item.createdAt) || 0;

/** 置顶的在最前（v3.2.17），其余最近有消息的排在前面。 */
export const sortConversations = (conversations: readonly ChatConversation[]) =>
  [...conversations].sort(
    (a, b) =>
      Number(Boolean(b.pinnedAt)) - Number(Boolean(a.pinnedAt)) ||
      activityTime(b) - activityTime(a) ||
      a.id.localeCompare(b.id)
  );

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

export const truncate = (text: string, limit: number) => {
  const chars = Array.from(text);
  return chars.length > limit ? `${chars.slice(0, limit).join("")}…` : text;
};

/** 一行消息摘要：文本压成一行，图片 / 文件显示类型与文件名。 */
export const messageSummary = (message: Pick<ChatMessage, "msgType" | "content">) => {
  if (message.msgType === "text") return oneLine(message.content);
  if (message.msgType === "image") return "[图片]";
  if (message.msgType === "file") return `[文件] ${oneLine(message.content)}`;
  // 通话记录的正文就是一行说明，如“语音通话 02:05”。
  if (message.msgType === "call") return `[${oneLine(message.content)}]`;
  return "[暂不支持的消息]";
};

/** 文件大小：B / KB / MB，一位小数。 */
export const formatFileSize = (bytes: number) => {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${Math.max(0, Math.round(bytes || 0))} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
};

export const fileExtension = (name: string) => {
  const index = name.lastIndexOf(".");
  return index > 0 ? name.slice(index + 1).toLowerCase() : "";
};

export const isImageName = (name: string) => IMAGE_EXTENSIONS.includes(fileExtension(name));

/** 拖入或粘贴的文件按什么发送：常见图片格式且不超过图片上限时按图片，其余按文件。 */
export const attachmentKindFor = (name: string, size: number, limits: ChatFileLimits): "image" | "file" =>
  isImageName(name) && size <= limits.imageMaxBytes ? "image" : "file";

/** 发送前检查大小，返回错误提示；可以发送时返回空字符串。 */
export const attachmentError = (kind: "image" | "file", size: number, limits: ChatFileLimits) => {
  if (size <= 0) return "不能发送空文件";
  const max = kind === "image" ? limits.imageMaxBytes : limits.fileMaxBytes;
  if (size > max) return `${kind === "image" ? "图片" : "文件"}不能超过 ${formatFileSize(max)}`;
  return "";
};

/** 正在输入的人（未过期的），按开始时间先后。 */
export const activeTypers = (entries: Record<string, { name: string; until: number }> | undefined, now: number) =>
  Object.values(entries ?? {})
    .filter(entry => entry.until > now)
    .map(entry => entry.name);

/** 会话标题下的“正在输入”文案。 */
export const typingText = (names: readonly string[], direct: boolean) => {
  if (!names.length) return "";
  if (direct) return "对方正在输入…";
  if (names.length <= 2) return `${names.join("、")} 正在输入…`;
  return `${names.slice(0, 2).join("、")} 等 ${names.length} 人正在输入…`;
};

const pad = (value: number) => String(value).padStart(2, "0");

/** 通话时长：`02:05`，超过一小时为 `1:02:05`。 */
export const formatCallDuration = (seconds: number) => {
  const total = Math.max(0, Math.floor(seconds));
  const tail = `${pad(Math.floor((total % 3600) / 60))}:${pad(total % 60)}`;
  return total >= 3600 ? `${Math.floor(total / 3600)}:${tail}` : tail;
};

/** 通话记录（或刚结束的通话）的说明，按本人是不是呼叫方区分。 */
export const callResultText = (call: ChatCallRecord | null | undefined, outgoing: boolean) => {
  switch (call?.result) {
    case "completed":
      return `通话时长 ${formatCallDuration(call.durationSeconds)}`;
    case "declined":
      return outgoing ? "对方已拒绝" : "已拒绝";
    case "cancelled":
      return outgoing ? "已取消" : "对方已取消";
    case "missed":
      return outgoing ? "对方无应答" : "未接听";
    default:
      return "语音通话";
  }
};

export const quoteText = (quoted: Pick<ChatReplyPreview, "content" | "recalled">) =>
  quoted.recalled ? "原消息已撤回" : truncate(oneLine(quoted.content), QUOTE_CHARS);

export const toReplyPreview = (message: ChatMessage): ChatReplyPreview => ({
  id: message.id,
  senderId: message.senderId,
  senderName: message.senderName,
  content: message.msgType === "text" ? message.content : messageSummary(message),
  recalled: Boolean(message.recalledAt)
});

export const recallNotice = (message: ChatMessage, currentUserId: string) => {
  const own = message.senderId === currentUserId;
  const byOther = Boolean(message.recalledBy) && message.recalledBy !== message.senderId;
  if (byOther) {
    const who = message.recalledBy === currentUserId ? "你" : "群主";
    return `${who}撤回了${own ? "你" : ` ${message.senderName} `}的一条消息`;
  }
  return own ? "你撤回了一条消息" : `${message.senderName} 撤回了一条消息`;
};

/** 会话列表中的最后一条消息预览。 */
export const conversationPreview = (conversation: ChatConversation, currentUserId: string) => {
  const message = conversation.lastMessage;
  if (!message) return "暂无消息";
  if (message.recalledAt) return recallNotice(message, currentUserId);
  if (message.msgType === "system") return oneLine(message.content);
  const text = messageSummary(message);
  if (conversation.kind === "transfer") return text;
  if (message.senderId === currentUserId) return `我：${text}`;
  return conversation.kind === "direct" ? text : `${message.senderName}：${text}`;
};

const clock = (date: Date) => `${pad(date.getHours())}:${pad(date.getMinutes())}`;
const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();
const monthDay = (date: Date) => `${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

const dayBefore = (date: Date) => {
  const result = new Date(date);
  result.setDate(result.getDate() - 1);
  return result;
};

/** 会话列表右侧的时间：今天只显示时刻，更早的显示日期。 */
export const formatListTime = (value: string | null | undefined, now = new Date()) => {
  const date = new Date(value ?? "");
  if (Number.isNaN(date.getTime())) return "";
  if (sameDay(date, now)) return clock(date);
  if (sameDay(date, dayBefore(now))) return "昨天";
  return date.getFullYear() === now.getFullYear() ? monthDay(date) : `${date.getFullYear()}-${monthDay(date)}`;
};

/** 消息流中的时间分隔线。 */
export const formatDividerTime = (value: string, now = new Date()) => {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  if (sameDay(date, now)) return clock(date);
  if (sameDay(date, dayBefore(now))) return `昨天 ${clock(date)}`;
  const day = date.getFullYear() === now.getFullYear() ? monthDay(date) : `${date.getFullYear()}-${monthDay(date)}`;
  return `${day} ${clock(date)}`;
};

export type MessageRow =
  | { type: "time"; key: string; label: string }
  | { type: "notice"; key: string; text: string; messageId?: number }
  | { type: "message"; key: string; message: ChatMessage; own: boolean; showSender: boolean };

/** 把消息整理成消息流的行：间隔超过 5 分钟插入时间线；群聊中同一人连续发言只显示一次名字。 */
export const buildMessageRows = (
  messages: readonly ChatMessage[],
  options: { currentUserId: string; direct: boolean; now?: Date }
): MessageRow[] => {
  const rows: MessageRow[] = [];
  let previousTime = Number.NEGATIVE_INFINITY;
  let previousSender: string | null = null;
  for (const message of messages) {
    const time = Date.parse(message.createdAt) || 0;
    if (time - previousTime >= DIVIDER_GAP_MS) {
      rows.push({ type: "time", key: `t-${message.id}`, label: formatDividerTime(message.createdAt, options.now) });
      previousSender = null;
    }
    previousTime = time;
    if (message.recalledAt || message.msgType === "system") {
      const text = message.recalledAt ? recallNotice(message, options.currentUserId) : message.content;
      rows.push({ type: "notice", key: `m-${message.id}`, text, messageId: message.id });
      previousSender = null;
      continue;
    }
    const own = message.senderId === options.currentUserId;
    const sender = message.senderId ?? `deleted:${message.senderName}`;
    rows.push({
      type: "message",
      key: `m-${message.id}`,
      message,
      own,
      showSender: !own && !options.direct && sender !== previousSender
    });
    previousSender = sender;
  }
  return rows;
};

export type MessageSegment =
  | { type: "text"; value: string }
  | { type: "code"; value: string }
  | { type: "codeblock"; value: string; lang: string }
  | { type: "link"; value: string };

const FENCE = /^[ \t]*```([^\n`]*)\n([\s\S]*?)\n?^[ \t]*```[ \t]*(?:\n|$)/m;
const INLINE = /`([^`\n]+)`|(https?:\/\/[^\s<>"'`，。！？；：、（）【】《》「」]+)/gi;

/** 去掉紧跟在链接后的标点；成对出现在链接里的右括号保留。 */
const trimLink = (url: string) => {
  let end = url.length;
  while (end > 0) {
    const char = url[end - 1];
    if (".,;:!?".includes(char)) {
      end -= 1;
      continue;
    }
    const open = char === ")" ? "(" : char === "]" ? "[" : char === "}" ? "{" : "";
    if (open) {
      const body = url.slice(0, end);
      if (body.split(char).length > body.split(open).length) {
        end -= 1;
        continue;
      }
    }
    break;
  }
  return url.slice(0, end);
};

const pushText = (segments: MessageSegment[], value: string) => {
  if (!value) return;
  const last = segments[segments.length - 1];
  if (last?.type === "text") last.value += value;
  else segments.push({ type: "text", value });
};

const parseInline = (text: string, segments: MessageSegment[]) => {
  let cursor = 0;
  for (const match of text.matchAll(INLINE)) {
    pushText(segments, text.slice(cursor, match.index));
    cursor = match.index + match[0].length;
    if (match[1] !== undefined) {
      segments.push({ type: "code", value: match[1] });
      continue;
    }
    const url = trimLink(match[2]);
    if (/^https?:\/\/[^/]/i.test(url)) segments.push({ type: "link", value: url });
    else pushText(segments, url);
    pushText(segments, match[2].slice(url.length));
  }
  pushText(segments, text.slice(cursor));
};

/**
 * 把消息正文拆成纯文本、行内代码、代码块与链接。结果只用文本节点渲染，
 * 正文中的任何标记都不会被当作 HTML。没有闭合的代码围栏按普通文本处理。
 */
export const parseMessageSegments = (content: string): MessageSegment[] => {
  const segments: MessageSegment[] = [];
  let rest = content.replace(/\r\n?/g, "\n");
  for (let match = FENCE.exec(rest); match; match = FENCE.exec(rest)) {
    parseInline(rest.slice(0, match.index).replace(/\n$/, ""), segments);
    segments.push({ type: "codeblock", lang: match[1].trim(), value: match[2] });
    rest = rest.slice(match.index + match[0].length);
  }
  parseInline(rest, segments);
  return segments;
};

/** 本人 2 分钟内可撤回；群主可随时撤回群内消息（服务端会再次校验）。 */
export const canRecall = (
  message: ChatMessage,
  options: { currentUserId: string; groupOwner: boolean; now?: number }
) => {
  if (message.recalledAt || !["text", "image", "file"].includes(message.msgType)) return false;
  if (options.groupOwner) return true;
  if (message.senderId !== options.currentUserId) return false;
  const sentAt = Date.parse(message.createdAt);
  return !Number.isNaN(sentAt) && (options.now ?? Date.now()) - sentAt < RECALL_WINDOW_MS;
};

/** 按 ID 合并消息，后到的覆盖先到的，结果按 ID 升序。 */
export const mergeMessages = (existing: readonly ChatMessage[], incoming: readonly ChatMessage[]) => {
  const byId = new Map<number, ChatMessage>();
  for (const message of existing) byId.set(message.id, message);
  for (const message of incoming) byId.set(message.id, message);
  return [...byId.values()].sort((a, b) => a.id - b.id);
};

/** 去掉已经由服务端确认（按幂等键匹配本人消息）的待发消息。 */
export const reconcilePending = (
  pending: readonly PendingMessage[],
  confirmed: readonly ChatMessage[],
  currentUserId: string
) => {
  const keys = new Set(
    confirmed.filter(item => item.senderId === currentUserId && item.clientMsgId).map(item => item.clientMsgId)
  );
  return pending.filter(item => !keys.has(item.clientMsgId));
};

const recalled = (message: ChatMessage, messageId: number, recalledBy: string, recalledAt: string): ChatMessage => {
  if (message.id === messageId) {
    return { ...message, content: "", recalledBy, recalledAt };
  }
  if (message.replyTo?.id === messageId) {
    return { ...message, replyTo: { ...message.replyTo, content: "", recalled: true } };
  }
  return message;
};

/** 应用一次撤回：原消息清空正文，引用它的消息同步更新引用条。 */
export const applyRecall = (
  messages: readonly ChatMessage[],
  messageId: number,
  recalledBy: string,
  recalledAt: string
) => messages.map(message => recalled(message, messageId, recalledBy, recalledAt));

/**
 * 用一条新消息更新会话摘要。已经算进摘要的消息（ID 不大于最后一条）不重复计未读。
 */
export const withNewMessage = (
  conversation: ChatConversation,
  message: ChatMessage,
  currentUserId: string
): ChatConversation => {
  const lastId = conversation.lastMessage?.id ?? 0;
  if (message.id < lastId) return conversation;
  const unread = message.id > lastId && message.id > conversation.lastReadMsgId && message.senderId !== currentUserId;
  return {
    ...conversation,
    lastMessage: message,
    lastMessageAt: message.createdAt,
    unreadCount: conversation.unreadCount + (unread ? 1 : 0)
  };
};

/** 搜索会话或联系人：所有关键词都要命中。 */
export const matchesKeyword = (keyword: string, ...fields: Array<string | null | undefined>) => {
  const haystack = fields.filter(Boolean).join("\n").toLowerCase();
  return keyword
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every(word => haystack.includes(word));
};

/** 消息转待办：首行作标题；正文放不进标题时全文写入便签正文，并注明来源。 */
export const todoDraftFromMessage = (message: Pick<ChatMessage, "content" | "senderName">) => {
  const content = message.content.replace(/\r\n?/g, "\n").trim();
  const firstLine = oneLine(content.split("\n").find(line => line.trim() && !/^\s*```/.test(line)) ?? content);
  const description = truncate(firstLine, TODO_TITLE_CHARS);
  const source = `来自聊天 · ${message.senderName}`;
  return {
    description,
    stickyContent: description === content ? source : `${content}\n\n${source}`
  };
};

/**
 * 把消息条数限制在 `max` 以内（v3.2.4）。`keep` 为 `newest` 时裁掉最旧的（向下有新消息到达），
 * 为 `oldest` 时裁掉最新的（向上翻看历史）。返回裁剪结果与是否裁掉了内容。
 */
export const capMessages = (
  messages: readonly ChatMessage[],
  keep: "newest" | "oldest",
  max = MAX_THREAD_MESSAGES
): { messages: ChatMessage[]; trimmed: boolean } => {
  if (messages.length <= max) return { messages: [...messages], trimmed: false };
  return {
    messages: keep === "newest" ? messages.slice(messages.length - max) : messages.slice(0, max),
    trimmed: true
  };
};

/** 去掉已删除的消息（v3.2.4）。`forEveryone` 时原消息已不存在，引用它的消息也不再显示引用内容。 */
export const withoutMessages = (messages: readonly ChatMessage[], ids: readonly number[], forEveryone = false) => {
  const hidden = new Set(ids);
  const rest = messages.filter(message => !hidden.has(message.id));
  return forEveryone
    ? rest.map(message => (message.replyTo && hidden.has(message.replyTo.id) ? { ...message, replyTo: null } : message))
    : rest;
};

/**
 * 断线期间可能有消息被删除：用重新取到的最新一页 `page` 去掉这一页范围内已经不存在的消息。
 * `knownId` 是请求前已有的最后一条；请求期间实时到达的新消息（ID 更大）不受影响。
 */
export const dropDeleted = (
  messages: readonly ChatMessage[],
  page: { messages: readonly ChatMessage[]; hasMore: boolean },
  knownId: number
) => {
  const existing = new Set(page.messages.map(message => message.id));
  const from = page.hasMore ? page.messages[0]?.id ?? Infinity : 0;
  return messages.filter(message => message.id < from || message.id > knownId || existing.has(message.id));
};

/** 可以删除（只对自己）的消息：服务端已确认的任何消息都可以（v3.2.4）。 */
export const canHide = (message: ChatMessage) => message.id > 0;

/** 可以同时从其他成员的聊天记录中删除的消息：自己发的，群主另可删群内任何人的；没有时限。 */
export const canDeleteForEveryone = (
  message: ChatMessage,
  options: { currentUserId: string; groupOwner: boolean }
) =>
  canHide(message) &&
  !message.recalledAt &&
  ["text", "image", "file"].includes(message.msgType) &&
  (options.groupOwner || message.senderId === options.currentUserId);

export type HighlightPart = { text: string; match: boolean };

/** 按关键字（空白分隔，忽略大小写）切出高亮片段，用于搜索结果。 */
export const highlightParts = (text: string, keyword: string): HighlightPart[] => {
  const terms = keyword
    .split(/\s+/)
    .filter(Boolean)
    .map(term => term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!terms.length || !text) return text ? [{ text, match: false }] : [];
  const pattern = new RegExp(`(${terms.join("|")})`, "gi");
  return text
    .split(pattern)
    .filter(Boolean)
    .map(part => ({ text: part, match: terms.some(term => new RegExp(`^${term}$`, "i").test(part)) }));
};

/** 搜索结果的单行摘要：从第一个命中处往前留一点上下文。 */
export const searchSnippet = (content: string, keyword: string, limit = 80) => {
  const line = oneLine(content);
  const first = keyword.split(/\s+/).filter(Boolean)[0]?.toLowerCase();
  const chars = Array.from(line);
  if (!first || chars.length <= limit) return truncate(line, limit);
  const index = Array.from(line.toLowerCase().slice(0, Math.max(0, line.toLowerCase().indexOf(first)))).length;
  const start = Math.max(0, Math.min(index - 12, chars.length - limit));
  const body = chars.slice(start, start + limit).join("");
  return `${start > 0 ? "…" : ""}${body}${start + limit < chars.length ? "…" : ""}`;
};
