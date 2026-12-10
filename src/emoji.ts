// 聊天表情（v3.2.6）：内置 Unicode 表情，消息仍是纯文本，旧版本也能正常显示。

export interface EmojiCategory {
  key: string;
  label: string;
  emojis: string[];
}

const split = (text: string) => Array.from(text.replace(/\s+/g, "")).filter(char => char !== "️");

export const EMOJI_CATEGORIES: EmojiCategory[] = [
  {
    key: "smileys",
    label: "表情",
    emojis: split(
      "😀😃😄😁😆😅🤣😂🙂🙃😉😊😇🥰😍🤩😘😗😚😙😋😛😜🤪😝🤑🤗🤭🤫🤔🤐🤨😐😑😶😏😒🙄😬😌😔😪🤤😴😷🤒🤕🤢🤮🥵🥶🥴😵🤯🤠🥳😎🤓🧐😕😟🙁😮😯😲😳🥺😦😧😨😰😥😢😭😱😖😣😞😓😩😫🥱😤😡😠🤬😈💀💩🤡👻👽🤖"
    )
  },
  {
    key: "gestures",
    label: "手势",
    emojis: split("👍👎👌🤌🤏✌🤞🤟🤘🤙👈👉👆👇☝✋🤚🖐🖖👋👏🙌👐🤲🤝🙏✍💪🫡🫶")
  },
  {
    key: "symbols",
    label: "符号",
    emojis: split("❤🧡💛💚💙💜🖤🤍💔❣💕💞💓💗💖💘💝💯✅❌⭕❓❗⚠🔥✨⭐🌟💡🎉🎊🎈🎁🏆🥇📌📎📅⏰⌛🔔💤💬👀")
  },
  {
    key: "nature",
    label: "自然",
    emojis: split("🐶🐱🐭🐹🐰🦊🐻🐼🐨🐯🦁🐮🐷🐸🐵🐔🐧🐦🐤🦆🦉🐴🦄🐝🦋🐌🐞🐢🐍🐙🐬🐳🌸🌹🌻🌼🌷🌱🌲🍀🍁🌈☀🌙⛅🌧❄⚡")
  },
  {
    key: "food",
    label: "食物",
    emojis: split("🍎🍊🍋🍌🍉🍇🍓🍒🍑🥭🍍🥝🍅🥑🌽🥕🍞🥐🍔🍟🍕🌭🥪🌮🍜🍝🍣🍱🥟🍚🍙🍰🎂🍩🍪🍫🍬🍭☕🍵🧋🍺🍻🥂🍷")
  },
  {
    key: "activities",
    label: "活动",
    emojis: split("⚽🏀🏈⚾🎾🏐🏓🏸⛳🏊🚴🏃💃🕺🎮🎲🎯🎵🎶🎤🎧🎬📷💻📱⌨🖥📚📝✏📦🚗🚀✈🏠🏢⛺")
  }
];

export const MAX_RECENT_EMOJIS = 24;

/** 最近使用：新用的放最前，去重并截断。 */
export const pushRecentEmoji = (recent: readonly string[], emoji: string, max = MAX_RECENT_EMOJIS) =>
  [emoji, ...recent.filter(item => item !== emoji)].slice(0, max);

/** 解析本机保存的最近使用列表（JSON 数组），格式不对时返回空。 */
export const parseRecentEmojis = (raw: string | null) => {
  try {
    const value = JSON.parse(raw ?? "[]");
    return Array.isArray(value)
      ? value.filter((item): item is string => typeof item === "string" && item.length > 0).slice(0, MAX_RECENT_EMOJIS)
      : [];
  } catch {
    return [];
  }
};

/** 把表情插入到光标处，返回新文本与插入后的光标位置。 */
export const insertAt = (text: string, insert: string, start: number, end = start) => {
  const from = Math.max(0, Math.min(start, text.length));
  const to = Math.max(from, Math.min(end, text.length));
  return { text: text.slice(0, from) + insert + text.slice(to), cursor: from + insert.length };
};
