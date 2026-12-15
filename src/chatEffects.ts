// 聊天特效（v3.2.17）：消息里提到“下雪”时，会话里飘一阵雪。纯函数，画面在 components/ChatSnow.vue。

/** 雪的大小：0 不触发，1 小雪，2 下雪，3 大雪。 */
export type SnowLevel = 0 | 1 | 2 | 3;

/** 太长的多半是粘贴的资料，不触发。 */
const MAX_CHARS = 120;
// “没下雪”“不下大雪”之类先去掉，再看剩下的内容。
const NEGATED = /[没不别未无][有会]?(?:再)?下(?:了|着|过|起)?(?:一场|场)?[大小]?雪/g;
const LEVELS: [SnowLevel, RegExp][] = [
  [3, /暴风雪|暴雪|鹅毛大雪|下(?:了|着|起|起了)?(?:一场|场|好)?大雪|雪(?:下得)?(?:好|真|很|太)大|\bblizzard\b/i],
  [1, /下(?:了|着|起|起了|点|点儿)?(?:一场|场)?小雪|飘(?:着|起|起了)?(?:小雪|雪花|雪)|零星小雪/],
  [2, /下(?:了|着|起|起了|点|点儿)?(?:一场|场)?雪|初雪|落雪|瑞雪|雪天|看雪|赏雪|堆雪人|打雪仗|\blet it snow\b|\bsnow(?:ing|y)?\b|[❄☃⛄🌨]/iu]
];

/** 文字消息会触发多大的雪。 */
export const snowLevel = (text: string): SnowLevel => {
  const value = text.replace(/\s+/g, " ").trim().replace(NEGATED, "");
  if (!value || Array.from(value).length > MAX_CHARS) return 0;
  return LEVELS.find(([, pattern]) => pattern.test(value))?.[0] ?? 0;
};

/** 各档的持续时间（毫秒）与每万平方像素的雪花数。 */
export const SNOW_DURATION_MS = [0, 7_000, 9_000, 12_000] as const;
const DENSITY = [0, 1.1, 2.2, 4.6] as const;
const MAX_FLAKES = 420;
/** 开头与结尾淡入淡出的时间。 */
export const SNOW_FADE_MS = 1_200;

export interface Flake {
  x: number;
  y: number;
  radius: number;
  /** 每秒下落的像素。 */
  speed: number;
  /** 左右摆动的幅度、频率与相位。 */
  sway: number;
  frequency: number;
  phase: number;
  alpha: number;
}

export const flakeCount = (level: SnowLevel, width: number, height: number) =>
  Math.min(MAX_FLAKES, Math.round((DENSITY[level] * width * height) / 10_000));

/** 一片雪：大的近、落得快、更清楚，小的远、慢、更淡。 */
export const createFlake = (level: SnowLevel, width: number, y: number, random = Math.random): Flake => {
  const depth = random() ** 1.6;
  const strong = level === 3 ? 1.25 : 1;
  return {
    x: random() * width,
    y,
    radius: (1 + depth * 2.8) * strong,
    speed: (32 + depth * 62) * (level === 3 ? 1.7 : 1),
    sway: 6 + random() * 16,
    frequency: 0.5 + random() * 0.9,
    phase: random() * Math.PI * 2,
    alpha: 0.35 + depth * 0.6
  };
};

/** 前进 `seconds`；落出底部后从顶部重新落下。 */
export const stepFlake = (flake: Flake, seconds: number, width: number, height: number, random = Math.random) => {
  flake.y += flake.speed * seconds;
  flake.phase += flake.frequency * seconds;
  if (flake.y - flake.radius > height) {
    flake.y = -flake.radius - random() * 20;
    flake.x = random() * width;
  }
};

/** 整体透明度：开头淡入、结尾淡出。 */
export const snowOpacity = (elapsed: number, duration: number) =>
  Math.max(0, Math.min(1, elapsed / SNOW_FADE_MS, (duration - elapsed) / SNOW_FADE_MS));
