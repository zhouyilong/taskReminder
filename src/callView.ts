// 语音通话（v3.2.17）的界面文案与图标，聊天窗口与通话窗口共用。
import { callResultText } from "./chat";
import type { ChatCallRecord } from "./types";

export const PHONE_ICON =
  "M6.2 3.8l3 .6 1.2 3.6-1.9 1.6a12.5 12.5 0 0 0 5.9 5.9l1.6-1.9 3.6 1.2.6 3c.1.9-.5 1.7-1.4 1.7C10.6 19.5 4.5 13.4 4.5 5.2c0-.9.8-1.5 1.7-1.4z";

/**
 * 通话阶段：`preparing` 正在取得麦克风，`calling` 呼叫中等对方接听，`ringing` 有来电，
 * `connecting` 已接听、正在建立音频连接，`reconnecting` 连接中断正在恢复。
 */
export type CallPhase = "preparing" | "calling" | "ringing" | "connecting" | "active" | "reconnecting" | "ended";

export const phaseText = (phase: CallPhase) =>
  ({
    preparing: "正在准备…",
    calling: "正在呼叫…",
    ringing: "邀请你语音通话",
    connecting: "正在连接…",
    active: "",
    reconnecting: "连接中断，正在恢复…",
    ended: "通话已结束"
  })[phase];

/** 通话结束时显示的文字；接通过的显示时长。 */
export const endedText = (call: ChatCallRecord, outgoing: boolean) =>
  call.result === "completed" ? `通话已结束 · ${callResultText(call, outgoing)}` : callResultText(call, outgoing);

/** 取得麦克风失败的原因。 */
export const microphoneError = (error: unknown) => {
  const name = (error as { name?: string } | null)?.name;
  if (name === "NotFoundError" || name === "OverconstrainedError") return "没有找到麦克风";
  if (name === "NotAllowedError" || name === "SecurityError") {
    return "无法使用麦克风：请在 Windows“设置 → 隐私和安全性 → 麦克风”中允许桌面应用访问";
  }
  if (name === "NotReadableError") return "麦克风被其他程序占用";
  return "无法使用麦克风";
};
