// 密码生成（v3.2.8）：按长度与字符集生成，每种选中的字符至少出现一次；不保存生成结果。

export interface PasswordOptions {
  length: number;
  lower: boolean;
  upper: boolean;
  digits: boolean;
  symbols: boolean;
  /** 去掉容易看错的字符（Il1O0o 等）。 */
  excludeAmbiguous: boolean;
}

export const MIN_PASSWORD_LENGTH = 6;
export const MAX_PASSWORD_LENGTH = 64;

export const DEFAULT_PASSWORD_OPTIONS: PasswordOptions = {
  length: 16,
  lower: true,
  upper: true,
  digits: true,
  symbols: true,
  excludeAmbiguous: true,
};

const SETS = {
  lower: "abcdefghijklmnopqrstuvwxyz",
  upper: "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
  digits: "0123456789",
  symbols: "!@#$%^&*()-_=+[]{};:,.?/~",
};
const AMBIGUOUS = "Il1O0o|`'\"";

export type RandomInt = (max: number) => number;

/** 选中的字符集（已去掉易混字符）。 */
export const charsets = (options: PasswordOptions) =>
  (Object.keys(SETS) as (keyof typeof SETS)[])
    .filter(key => options[key])
    .map(key =>
      options.excludeAmbiguous ? [...SETS[key]].filter(ch => !AMBIGUOUS.includes(ch)).join("") : SETS[key]
    )
    .filter(set => set.length > 0);

export const clampLength = (length: number) =>
  Math.max(MIN_PASSWORD_LENGTH, Math.min(MAX_PASSWORD_LENGTH, Math.round(Number.isFinite(length) ? length : 16)));

export const generatePassword = (options: PasswordOptions, randomInt: RandomInt): string | null => {
  const sets = charsets(options);
  if (!sets.length) return null;
  const length = clampLength(options.length);
  const pool = sets.join("");
  const chars = sets.map(set => set[randomInt(set.length)]);
  while (chars.length < length) chars.push(pool[randomInt(pool.length)]);
  for (let i = chars.length - 1; i > 0; i -= 1) {
    const j = randomInt(i + 1);
    [chars[i], chars[j]] = [chars[j], chars[i]];
  }
  return chars.join("");
};

/** 熵（位）与强度：< 50 弱，< 70 中，< 100 强，否则很强。 */
export const passwordStrength = (options: PasswordOptions) => {
  const pool = charsets(options).join("").length;
  const bits = pool > 0 ? Math.round(clampLength(options.length) * Math.log2(pool)) : 0;
  const label = bits < 50 ? "弱" : bits < 70 ? "中" : bits < 100 ? "强" : "很强";
  const level = bits < 50 ? 1 : bits < 70 ? 2 : bits < 100 ? 3 : 4;
  return { bits, label, level };
};
