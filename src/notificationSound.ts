// 提醒弹窗的提示音：后端在提醒入队时按“提示音”设置与勿扰时段决定 `sound`，
// 弹窗只为第一次出现的提醒响一次（同一批同时到达的多条只响一次）。
import type { NotificationPayload } from "./types";

type SoundItem = Pick<NotificationPayload, "recordId" | "sound">;

/** 根据上一次看到的提醒记录，判断这次队列更新是否需要响铃，并返回新的“已看到”集合。 */
export const nextSoundState = (seen: ReadonlySet<string>, items: readonly SoundItem[]) => {
  const play = items.some(item => item.sound === true && !seen.has(item.recordId));
  return { play, seen: new Set(items.map(item => item.recordId)) };
};

let context: AudioContext | null = null;

/** 用正弦波合成一组音符（频率、起始偏移秒）。失败时静默忽略。 */
const playNotes = async (notes: ReadonlyArray<readonly [number, number]>, peak: number, length: number) => {
  try {
    const AudioCtor =
      window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return;
    context ??= new AudioCtor();
    if (context.state === "suspended") await context.resume();
    const start = context.currentTime + 0.02;
    for (const [frequency, offset] of notes) {
      const oscillator = context.createOscillator();
      const gain = context.createGain();
      oscillator.type = "sine";
      oscillator.frequency.value = frequency;
      const at = start + offset;
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(peak, at + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
      oscillator.connect(gain).connect(context.destination);
      oscillator.start(at);
      oscillator.stop(at + length + 0.05);
    }
  } catch (error) {
    console.warn("[notification] 播放提示音失败", error);
  }
};

/** 任务提醒：约 0.6 秒的双音提示（Web Audio 合成，不需要音频文件）。 */
export const playChime = () => playNotes([[880, 0], [1318.5, 0.16]], 0.22, 0.45);

/** 来电铃声的一遍，由通话窗口每 3 秒重复（v3.2.17）。 */
export const playRingtone = () =>
  playNotes([[784, 0], [988, 0.18], [1175, 0.36], [988, 0.54], [784, 1], [988, 1.18], [1175, 1.36]], 0.2, 0.3);

/** 呼叫对方时的等待音。 */
export const playRingback = () => playNotes([[450, 0]], 0.06, 1);

/** 聊天新消息：更短更轻的单音，和任务提醒区分开。 */
export const playChatChime = () => playNotes([[660, 0]], 0.12, 0.22);
