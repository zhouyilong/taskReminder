// 把 Mac 菜单栏模板图标渲染成 44 × 44 的透明 PNG（图形用了 mask，交给 Chromium 渲染）。
// 在仓库根目录执行：node src-tauri/icons/source/render-tray-mac.mjs
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "@playwright/test";

const path = name => fileURLToPath(new URL(name, import.meta.url));
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 44, height: 44 } });
for (const name of ["tray-mac", "tray-mac-badge"]) {
  const svg = readFileSync(path(`${name}.svg`), "utf8");
  await page.setContent(`<style>* { margin: 0 } svg { display: block; width: 44px; height: 44px }</style>${svg}`);
  await page.screenshot({ path: path(`../${name}.png`), omitBackground: true });
}
await browser.close();
