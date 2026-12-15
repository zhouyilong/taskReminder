import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// 通话窗口（v3.2.17）：两个页面用 Chromium 的假麦克风真正建立一次 WebRTC 连接，信令由测试转发。

test.use({
  viewport: { width: 320, height: 420 },
  permissions: ["microphone"],
  // 默认会把本机地址换成 mDNS 名字，测试机上解析不了。
  launchOptions: {
    args: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--disable-features=WebRtcHideLocalIpsWithMdns"]
  }
});

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const call = {
  id: "call-1", conversationId: "c-alice", callerId: "u-admin", callerName: "管理员", calleeId: "u-alice", calleeName: "爱丽丝",
  state: "ringing", ringSeconds: 45
};
const openCall = async (page: Page, incoming: boolean) => {
  const info = { incoming, peer: { name: incoming ? "管理员" : "爱丽丝", avatar: null }, call: incoming ? call : null, ring: false };
  await page.addInitScript({ content: `${MOCK_SOURCE}\nwindow.__CALL__ = ${JSON.stringify(info)};` });
  await page.goto("/call.html");
  await expect(page.locator(".call-name")).toHaveText(info.peer.name);
};
const emit = (page: Page, payload: unknown) =>
  page.evaluate(data => (window as any).__TAURI_MOCK__.emit("call-event", data), payload);

test("呼叫、接听后双方听得到声音，静音与挂断", async ({ page: caller, context }) => {
  const callee = await context.newPage();
  const bridge = (from: Page, to: Page) =>
    from.exposeFunction("__callSignal", (kind: string, data: string) => emit(to, { type: "call_signal", callId: "call-1", kind, data }));
  await bridge(caller, callee);
  await bridge(callee, caller);

  await openCall(callee, true);
  await expect(callee.locator(".call-status")).toHaveText("邀请你语音通话");
  await openCall(caller, false);
  // 首次打开假麦克风要几秒。
  await expect(caller.locator(".call-status")).toHaveText("正在呼叫…", { timeout: 15_000 });

  await callee.getByRole("button", { name: "接听" }).click();
  await expect.poll(async () => (await invokeCalls(callee, "call_accept")).length).toBe(1);
  await emit(caller, { type: "call_accepted", callId: "call-1" });
  for (const page of [caller, callee]) {
    await expect(page.locator(".call-status")).toHaveText(/^00:0\d$/, { timeout: 15_000 });
    // 对方的声音确实在播放。
    await expect.poll(() => page.locator("audio").evaluate((audio: HTMLAudioElement) => audio.currentTime)).toBeGreaterThan(0);
  }

  await caller.getByRole("button", { name: "静音" }).click();
  await expect(caller.getByText("麦克风已关闭")).toBeVisible();
  await caller.getByRole("button", { name: "挂断" }).click();
  await expect(caller.locator(".call-status")).toHaveText(/^通话已结束 · 通话时长 00:\d\d$/);
  await emit(callee, { type: "call_ended", callId: "call-1", result: "completed", durationSeconds: 5 });
  await expect(callee.locator(".call-status")).toHaveText("通话已结束 · 通话时长 00:05");
  for (const page of [caller, callee]) await expect.poll(async () => (await invokeCalls(page, "call_close")).length).toBe(1);
  expect(await invokeCalls(caller, "call_hang_up")).toHaveLength(1);
  expect(await invokeCalls(callee, "call_hang_up")).toHaveLength(0);
});

test("拒绝来电后关闭窗口；对方无应答时说明结果", async ({ page, context }) => {
  await openCall(page, true);
  await page.getByRole("button", { name: "拒绝" }).click();
  await expect(page.locator(".call-status")).toHaveText("已拒绝");
  await expect.poll(async () => (await invokeCalls(page, "call_close")).length).toBe(1);
  expect(await invokeCalls(page, "call_hang_up")).toHaveLength(1);

  const caller = await context.newPage();
  await openCall(caller, false);
  // 首次打开假麦克风要几秒。
  await expect(caller.locator(".call-status")).toHaveText("正在呼叫…", { timeout: 15_000 });
  await emit(caller, { type: "call_ended", callId: "call-1", result: "missed", durationSeconds: 0 });
  await expect(caller.locator(".call-status")).toHaveText("对方无应答");
});
