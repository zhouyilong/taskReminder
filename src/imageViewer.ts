/** 图片查看器里的一张图（`components/ImageViewer.vue`）。 */
export interface ViewerImage {
  key: string;
  name: string;
  /** 取得原图的地址（对象 URL）。 */
  load: () => Promise<string>;
  /** 复制到剪贴板，省略时不显示按钮。 */
  copy?: () => Promise<unknown>;
  /** 另存为文件，省略时不显示按钮。 */
  save?: () => Promise<unknown>;
}
