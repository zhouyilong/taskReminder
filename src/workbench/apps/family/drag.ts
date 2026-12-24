// 把日历上的内容拖到另一天（用指针事件实现：Windows WebView 会拦截 HTML5 拖放）。
import { reactive } from "vue";

export const drag = reactive({
  active: false,
  label: "",
  x: 0,
  y: 0,
  /** 鼠标下的格子：`YYYY-MM-DD`、`YYYY-MM-DD|时` 或 `YYYY-MM-DD|all`。 */
  over: "",
  /** 刚拖完，忽略随后的一次点击。 */
  suppressClick: false
});

const THRESHOLD = 6;

const targetAt = (x: number, y: number) =>
  document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop-day]")?.dataset.dropDay ?? "";

export const beginDrag = (event: PointerEvent, label: string, onDrop: (target: string) => void) => {
  if (event.button !== 0) return;
  const { clientX: startX, clientY: startY } = event;
  const reset = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", reset);
    window.removeEventListener("keydown", onKey, true);
    drag.active = false;
    drag.over = "";
  };
  const move = (e: PointerEvent) => {
    if (!drag.active && Math.hypot(e.clientX - startX, e.clientY - startY) < THRESHOLD) return;
    Object.assign(drag, { active: true, label, x: e.clientX, y: e.clientY, over: targetAt(e.clientX, e.clientY) });
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || !drag.active) return;
    e.stopPropagation();
    reset();
  };
  const up = () => {
    const { active, over } = drag;
    reset();
    if (!active) return;
    drag.suppressClick = true;
    setTimeout(() => (drag.suppressClick = false), 0);
    if (over) onDrop(over);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", reset);
  window.addEventListener("keydown", onKey, true);
};
