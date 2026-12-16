// 单个文件的操作：下载、打开文件夹、复制图片，以及界面共用的提示。
import { ref } from "vue";
import { drive } from "../../sdk";
import type { ChatAttachment, ChatFileSource } from "../../../types";
import { errorText } from "./store";

export const useNotice = () => {
  const toast = ref("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  const notice = (text: string) => {
    toast.value = text;
    clearTimeout(timer);
    timer = setTimeout(() => (toast.value = ""), 2200);
  };
  /** 执行操作并提示结果。 */
  const run = async (task: () => Promise<unknown>, done = "") => {
    try {
      const result = await task();
      if (done && result !== null) notice(done);
      return true;
    } catch (error) {
      notice(errorText(error));
      return false;
    }
  };
  return { toast, notice, run };
};

export const fileActions = (
  source: ChatFileSource,
  file: ChatAttachment,
  name: string,
  run: ReturnType<typeof useNotice>["run"]
) => [
  ...(file.mime.startsWith("image/")
    ? [{ label: "复制图片", action: () => void run(() => drive.copyImage(source, file.sha256), "已复制图片") }]
    : []),
  { label: "另存为…", action: () => void run(() => drive.saveFile(source, file.sha256, name), "已保存") },
  { label: "打开文件夹", action: () => void run(() => drive.openFolder(source, file.sha256, name)) }
];
