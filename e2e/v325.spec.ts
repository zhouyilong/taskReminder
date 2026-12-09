import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.5：便签集合默认截止时间、记事便签（不进入便签集合与待办）、便签上的截止时间、网络代理设置。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const NOW = "2026-12-09T09:00:00";
const base = {
  type: "ONE_TIME",
  status: "PENDING",
  createdAt: NOW,
  updatedAt: NOW,
  completedAt: null,
  reminderTime: null,
  deletedAt: null,
  tags: [],
  priority: 0,
  dueAt: null,
  project: ""
};
const tasks = [
  { ...base, id: "t-todo", description: "交周报", stickyContent: "本周进展", stickyIsOpen: true },
  { ...base, id: "t-memo", description: "会议纪要", stickyContent: "要点", stickyIsOpen: true, isNote: true },
  { ...base, id: "t-due", description: "写方案", stickyContent: "", stickyIsOpen: true, dueAt: "2026-12-01T17:30:00" }
];

const boot = async (page: Page, path: string, setup?: () => void) => {
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ tasks })};\n${MOCK_SOURCE}` });
  if (setup) await page.addInitScript(setup);
  await page.goto(path);
};

test("便签集合：没写时间默认 17:30 截止；记事不出现，右键可移出", async ({ page }) => {
  await boot(page, "/sticky-todo-list.html");
  await expect(page.locator(".todo-sticky-text")).toHaveText(["写方案", "交周报"]);

  const input = page.locator(".todo-sticky-input");
  await input.fill("买牛奶");
  await input.press("Enter");
  await expect(page.locator(".todo-sticky-toast")).toContainText(/已添加，(今天|明天) 17:30 截止/);
  const [add] = await invokeCalls(page, "quick_add_task");
  expect(add.args.payload).toMatchObject({ description: "买牛奶", reminderTime: null });
  expect(String((add.args.payload as { dueAt: string }).dueAt)).toMatch(/T17:30:00$/);

  await page.locator(".todo-sticky-row", { hasText: "交周报" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "移出便签集合" }).click();
  const [note] = await invokeCalls(page, "set_task_note");
  expect(note.args).toEqual({ id: "t-todo", isNote: true });
  await expect(page.locator(".todo-sticky-text", { hasText: "交周报" })).toHaveCount(0);
  await expect(page.locator(".todo-sticky-toast")).toContainText("已转为记事");
});

test("记事不在待办页，便签页可筛选、新建与转换", async ({ page }) => {
  await boot(page, "/", () => localStorage.setItem("activeTab", "tasks"));
  await expect(page.locator(".section-title")).toHaveText("待办事项");
  await expect(page.getByText("交周报").first()).toBeVisible();
  await expect(page.locator(".cell-title", { hasText: "会议纪要" })).toHaveCount(0);

  await page.locator(".sidebar").getByText("便签", { exact: true }).click();
  await expect(page.locator(".section-title")).toHaveText("便签");
  const memoRow = page.locator(".sticky-table tr", { hasText: "会议纪要" });
  await expect(memoRow.locator(".sticky-note-kind")).toHaveText("记事");

  await page.locator(".segmented-item", { hasText: "记事" }).click();
  await expect(page.locator(".sticky-table tbody tr.table-row")).toHaveCount(1);

  await page.getByRole("button", { name: "新建记事" }).click();
  const [created] = await invokeCalls(page, "create_sticky_note");
  expect(created.args.payload).toMatchObject({ isNote: true });

  await memoRow.click({ button: "right" });
  await page.getByRole("button", { name: "转为待办（加入便签集合）" }).click();
  const [toggle] = await invokeCalls(page, "set_task_note");
  expect(toggle.args).toEqual({ id: "t-memo", isNote: false });
});

test("便签窗口显示截止时间，可清除；可移出便签集合", async ({ page }) => {
  await boot(page, "/sticky-note-item.html?noteId=t-due");
  await expect(page.locator(".paper-note-window .ProseMirror")).toBeVisible();
  const due = page.locator(".paper-note-due-trigger");
  await expect(due).toContainText("截止 12/1 17:30");
  await expect(due).toHaveClass(/is-overdue/);

  await page.locator(".paper-note-due").getByRole("button", { name: "清除截止时间" }).click({ force: true });
  const [clear] = await invokeCalls(page, "update_sticky_note_due");
  expect(clear.args.payload).toEqual({ taskId: "t-due", dueAt: null });
  await expect(page.locator(".paper-note-due")).toHaveCount(0);

  await page.locator(".paper-note-action.note-kind").click({ force: true });
  const [toggle] = await invokeCalls(page, "set_task_note");
  expect(toggle.args).toEqual({ id: "t-due", isNote: true });
  await expect(page.locator(".paper-note-action.note-kind")).toHaveClass(/active/);
});

test("设置中切换网络代理：默认不使用代理", async ({ page }) => {
  await boot(page, "/");
  await page.getByRole("button", { name: "设置", exact: true }).click();
  const select = page.locator(".modal select", { has: page.locator("option[value=none]") });
  await expect(select).toHaveValue("none");
  await expect(page.locator(".modal")).toContainText("一律直连");
  await select.selectOption("system");
  const [call] = await invokeCalls(page, "set_network_proxy_mode");
  expect(call.args).toEqual({ mode: "system" });
  await expect(page.locator(".modal")).toContainText("当前经 http://127.0.0.1:7890 访问云端");
});
