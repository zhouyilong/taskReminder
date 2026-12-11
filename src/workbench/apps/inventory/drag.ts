// 把物品拖到左侧位置树上（用鼠标事件实现：Windows WebView 会拦截 HTML5 拖放）。
import { reactive } from "vue";
import { UNPLACED } from "./logic";

export const drag = reactive({
  active: false,
  label: "",
  x: 0,
  y: 0,
  /** 鼠标下的位置：ID、`UNPLACED` 或无。 */
  overId: "" as string,
  /** 刚拖完，忽略随后的一次点击。 */
  suppressClick: false
});

const THRESHOLD = 6;

const targetAt = (x: number, y: number) => {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop-location]");
  return element?.dataset.dropLocation ?? "";
};

/** 在物品卡片上按下鼠标时调用；拖到位置上松开时 `onDrop(位置 ID 或 null 表示未放置)`。 */
export const beginItemDrag = (event: PointerEvent, label: string, onDrop: (locationId: string | null) => void) => {
  if (event.button !== 0) return;
  const startX = event.clientX;
  const startY = event.clientY;
  const move = (e: PointerEvent) => {
    if (!drag.active && Math.hypot(e.clientX - startX, e.clientY - startY) < THRESHOLD) return;
    drag.active = true;
    drag.label = label;
    drag.x = e.clientX;
    drag.y = e.clientY;
    drag.overId = targetAt(e.clientX, e.clientY);
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    if (!drag.active) return;
    const target = drag.overId;
    drag.active = false;
    drag.overId = "";
    drag.suppressClick = true;
    setTimeout(() => (drag.suppressClick = false), 0);
    if (target) onDrop(target === UNPLACED ? null : target);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
};
