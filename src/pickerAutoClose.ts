// 原生日期时间面板（datetime-local / time）点选分钟后自动收起。
// 面板不暴露“点了哪一列”，只能比较前后取值：日期与小时不变、只有分钟变化即视为点了分钟。
// 键盘逐位输入分钟时不收起（否则输入两位分钟的第一位就会失焦）。
import type { Directive } from "vue";

const DATETIME_PATTERN = /^(\d{4,}-\d{2}-\d{2})T(\d{2}):(\d{2})/;
const TIME_PATTERN = /^(\d{2}):(\d{2})/;

interface TimeParts {
  date: string;
  hour: string;
  minute: string;
}

const parseParts = (value: string): TimeParts | null => {
  const datetime = DATETIME_PATTERN.exec(value);
  if (datetime) return { date: datetime[1], hour: datetime[2], minute: datetime[3] };
  const time = TIME_PATTERN.exec(value);
  return time ? { date: "", hour: time[1], minute: time[2] } : null;
};

export function isMinutePick(previous: string, next: string): boolean {
  const before = parseParts(previous);
  const after = parseParts(next);
  return Boolean(before && after)
    && before!.date === after!.date
    && before!.hour === after!.hour
    && before!.minute !== after!.minute;
}

/** 收起原生选择面板：失焦，并让输入框的布局树重建一次（WebView2 下两者都会关闭面板）。 */
export function closeNativePicker(input: HTMLInputElement) {
  input.blur();
  const display = input.style.display;
  input.style.display = "none";
  void input.offsetWidth;
  input.style.display = display;
}

interface PickerState {
  last: string;
  typing: boolean;
  timer: ReturnType<typeof setTimeout> | null;
  dispose: () => void;
}

const states = new WeakMap<HTMLInputElement, PickerState>();

export const vPickerAutoClose: Directive<HTMLInputElement> = {
  mounted(input) {
    const state: PickerState = { last: input.value, typing: false, timer: null, dispose: () => undefined };
    const remember = () => {
      state.last = input.value;
    };
    const onKeydown = () => {
      state.typing = true;
      remember();
    };
    const onPointerdown = () => {
      state.typing = false;
      remember();
    };
    const onInput = () => {
      const previous = state.last;
      remember();
      if (state.typing || !isMinutePick(previous, input.value)) return;
      if (state.timer) clearTimeout(state.timer);
      // 等面板本次的 input / change 事件派发完再收起。
      state.timer = setTimeout(() => {
        state.timer = null;
        closeNativePicker(input);
      }, 0);
    };
    input.addEventListener("keydown", onKeydown);
    input.addEventListener("pointerdown", onPointerdown);
    input.addEventListener("focus", remember);
    input.addEventListener("input", onInput);
    state.dispose = () => {
      if (state.timer) clearTimeout(state.timer);
      input.removeEventListener("keydown", onKeydown);
      input.removeEventListener("pointerdown", onPointerdown);
      input.removeEventListener("focus", remember);
      input.removeEventListener("input", onInput);
    };
    states.set(input, state);
  },
  updated(input) {
    const state = states.get(input);
    if (state) state.last = input.value;
  },
  beforeUnmount(input) {
    states.get(input)?.dispose();
    states.delete(input);
  }
};
