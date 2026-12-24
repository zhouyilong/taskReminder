// 便签类窗口（普通便签、便签集合、家庭便签）共用的窗口行为（v3.2.27 从各窗口抽出）。
import { getCurrentWindow } from "@tauri-apps/api/window";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { computed, onBeforeUnmount, ref, type Ref } from "vue";
import { api } from "./api";
import { safeStorage } from "./safeStorage";
import { STICKY_COLOR_OPTIONS, stickyColorClass } from "./stickies";
import { caretIndexAt, exceedsDragThreshold } from "./stickyTitleDrag";
import type { AppSettings, UiStatePayload } from "./types";
import type { WorkbenchTarget } from "./workbench/attention";

/**
 * 关闭、完成前收齐还没进入 v-model 的输入（v2.2.6）：失焦让输入法把正在组合的文字上屏
 * （ProseMirror 在 compositionend 后约 20ms 才读取 DOM 改动，所以稍等一下），
 * 再冲刷编辑器 200ms 的防抖。
 */
export const settleEditorInput = async (editor: { flush: () => void } | null) => {
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== document.body) {
    active.blur();
    await new Promise(resolve => window.setTimeout(resolve, 60));
  }
  editor?.flush();
};

/** 纸面颜色：在 html/body 上加 sticky-color-<颜色>，覆盖纸面颜色令牌（Linux 不透明窗口的底色也随之改变）。 */
export const applyStickyColorClass = (color?: string | null) => {
  for (const element of [document.documentElement, document.body]) {
    for (const option of STICKY_COLOR_OPTIONS) {
      element.classList.remove(`sticky-color-${option.value}`);
    }
    element.classList.add(stickyColorClass(color));
  }
};

const clamp = (value: number, min: number, max: number, fallback: number) =>
  Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;

/** 主题、界面缩放与便签透明度：先用本机存的，再以后端为准，之后跟着广播变。`start` 在 `onMounted` 里调用。 */
export const useStickyUi = () => {
  const uiScale = ref(1);
  const opacity = ref(1);
  const light = ref(safeStorage.getItem("appTheme") === "light");
  const unlisteners: UnlistenFn[] = [];
  let stopped = false;

  const rootStyle = computed(() => ({
    width: "100%",
    height: "100%",
    "--sticky-ui-scale": `${uiScale.value}`,
    opacity: opacity.value
  }));

  const applyTheme = (value: boolean) => {
    light.value = value;
    document.documentElement.classList.toggle("light-theme", value);
    document.body.classList.toggle("light-theme", value);
  };

  const apply = (payload: Partial<UiStatePayload> | null | undefined) => {
    if (!payload) return;
    if (payload.theme) applyTheme(payload.theme === "light");
    if (payload.uiScale !== undefined) uiScale.value = clamp(Number(payload.uiScale), 0.8, 1.2, 1);
    if (payload.stickyNoteOpacity !== undefined) opacity.value = clamp(Number(payload.stickyNoteOpacity), 0.3, 1, 1);
  };

  const listenSafely = async <T,>(event: string, handler: (payload: T) => void) => {
    try {
      const stop = await listen<T>(event, item => handler(item.payload));
      if (stopped) stop();
      else unlisteners.push(stop);
    } catch (error) {
      console.warn(`[sticky] 监听 ${event} 失败`, error);
    }
  };

  const start = async () => {
    applyTheme(light.value);
    apply({
      uiScale: Number(safeStorage.getItem("uiScale") ?? 1),
      stickyNoteOpacity: Number(safeStorage.getItem("stickyNoteOpacity") ?? 1)
    });
    try {
      apply(await api.getUiState());
    } catch (error) {
      console.warn("[sticky] 读取界面状态失败", error);
    }
    try {
      apply({ stickyNoteOpacity: (await api.getSettings()).stickyNoteOpacity ?? 1 });
    } catch (error) {
      console.warn("[sticky] 读取设置失败", error);
    }
    await listenSafely<UiStatePayload>("ui-state-changed", apply);
    await listenSafely<AppSettings>("settings-updated", settings => apply({ stickyNoteOpacity: settings.stickyNoteOpacity ?? 1 }));
  };

  onBeforeUnmount(() => {
    stopped = true;
    unlisteners.forEach(stop => stop());
  });

  return { light, rootStyle, start, listenSafely };
};

// 标题：未聚焦时按住即可拖动窗口，原地松开才进入编辑；已在编辑时保留原生的选字行为。
export const useStickyTitle = (inputRef: Ref<HTMLInputElement | null>) => {
  const windowRef = getCurrentWindow();
  let press: { screenX: number; screenY: number; offsetX: number } | null = null;
  let measureContext: CanvasRenderingContext2D | null = null;

  const measurePrefix = (input: HTMLInputElement) => {
    measureContext ??= document.createElement("canvas").getContext("2d");
    const context = measureContext;
    if (!context) return null;
    const style = getComputedStyle(input);
    context.font = style.font;
    if ("letterSpacing" in context) {
      context.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing;
    }
    return (prefix: string) => context.measureText(prefix).width;
  };

  const endPress = () => {
    press = null;
    window.removeEventListener("mousemove", onMove);
    window.removeEventListener("mouseup", onUp);
  };

  const onMove = (event: MouseEvent) => {
    if (!press || !exceedsDragThreshold(event.screenX - press.screenX, event.screenY - press.screenY)) return;
    endPress();
    void windowRef.startDragging().catch(error => {
      console.error("[sticky] 拖动便签失败", error);
    });
  };

  const onUp = () => {
    const current = press;
    endPress();
    const input = inputRef.value;
    if (!current || !input) return;
    input.focus();
    const measure = measurePrefix(input);
    const caret = measure ? caretIndexAt(input.value, current.offsetX, measure) : input.value.length;
    input.setSelectionRange(caret, caret);
  };

  const onMouseDown = (event: MouseEvent) => {
    const input = event.currentTarget as HTMLInputElement;
    if (event.button !== 0 || document.activeElement === input) return;
    event.preventDefault();
    endPress();
    press = {
      screenX: event.screenX,
      screenY: event.screenY,
      offsetX: event.clientX - input.getBoundingClientRect().left + input.scrollLeft
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const onKeydown = (event: KeyboardEvent) => {
    if (event.isComposing || (event.key !== "Enter" && event.key !== "Escape")) return;
    event.preventDefault();
    (event.currentTarget as HTMLInputElement).blur();
  };

  const onBlur = (event: FocusEvent) => {
    (event.currentTarget as HTMLInputElement).scrollLeft = 0;
  };

  onBeforeUnmount(endPress);
  return { onMouseDown, onKeydown, onBlur };
};

/** 在家庭日历里查看：交给主窗口按打开方式打开（主窗口隐藏时也在运行）。 */
export const openFamilyCalendar = (target: Omit<Extract<WorkbenchTarget, { app: "family" }>, "app">) =>
  emitTo("main", "family-open-target", { app: "family", ...target } satisfies WorkbenchTarget);
