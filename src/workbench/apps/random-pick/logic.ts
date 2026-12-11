// 随机抽签（v3.2.8）：从名单抽取若干人、随机分组。随机数由调用方注入（界面用加密安全随机数）。

export type RandomInt = (max: number) => number;

/** 名单：按换行、逗号、顿号、分号拆分，去掉空白与重复。 */
export const parseNames = (text: string) => {
  const out: string[] = [];
  for (const item of text.split(/[\n\r,，、;；]+/)) {
    const name = item.trim();
    if (name && !out.includes(name)) out.push(name);
  }
  return out;
};

/** 洗牌（Fisher–Yates），不改原数组。 */
export const shuffle = <T>(items: T[], randomInt: RandomInt) => {
  const next = [...items];
  for (let i = next.length - 1; i > 0; i -= 1) {
    const j = randomInt(i + 1);
    [next[i], next[j]] = [next[j], next[i]];
  }
  return next;
};

/** 抽取 count 人（不重复）；count 超过人数时全部抽出。 */
export const pickNames = (names: string[], count: number, randomInt: RandomInt) =>
  shuffle(names, randomInt).slice(0, Math.max(0, Math.min(count, names.length)));

/** 随机分成 groups 组，人数尽量平均（前面的组多一人）。 */
export const groupNames = (names: string[], groups: number, randomInt: RandomInt) => {
  const count = Math.max(1, Math.min(groups, names.length || 1));
  const result: string[][] = Array.from({ length: count }, () => []);
  shuffle(names, randomInt).forEach((name, index) => result[index % count].push(name));
  return result;
};
