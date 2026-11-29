// 便签标题“按住拖动窗口 / 单击编辑”的判定：未聚焦时移动超过阈值即拖动窗口，否则视为点击进入编辑。
export const TITLE_DRAG_THRESHOLD_PX = 4;

export const exceedsDragThreshold = (dx: number, dy: number, threshold = TITLE_DRAG_THRESHOLD_PX) =>
  dx * dx + dy * dy >= threshold * threshold;

// 按点击横坐标（相对文字起点）求最近的字符边界，返回 UTF-16 下标，供 setSelectionRange 使用。
export const caretIndexAt = (text: string, offsetX: number, measure: (prefix: string) => number): number => {
  if (offsetX <= 0) {
    return 0;
  }
  let prefix = "";
  let start = 0;
  for (const char of text) {
    const end = measure(prefix + char);
    if (offsetX < (start + end) / 2) {
      return prefix.length;
    }
    prefix += char;
    start = end;
  }
  return text.length;
};
