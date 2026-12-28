// 界面上的平台文案。Windows 的输出必须与改动前逐字相同。

export const isMac =
  typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent);

export const isWindows =
  typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);

/** 修饰键在界面上的写法。Windows 仍显示 Ctrl。 */
export const modKeyLabel = isMac ? "⌘" : "Ctrl";

export const trayLabel = isMac ? "菜单栏" : "托盘";

export const taskbarLabel = isMac ? "程序坞" : "任务栏";

/** 把写死的 Ctrl 提示换成当前平台的修饰键。Windows 原样返回。 */
export const shortcutText = (text: string) => (isMac ? text.split("Ctrl").join("⌘") : text);
