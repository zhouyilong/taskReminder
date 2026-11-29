import { expect, invokeCalls, openStickyNote, test } from "./fixtures";

test("便签标题按住拖动窗口、单击进入编辑，标题之后的空白可拖动", async ({ page }) => {
  await openStickyNote(page, "note", "正文");
  const title = page.locator(".paper-note-title-input");
  await title.fill("读书笔记");
  await title.press("Enter");
  await expect(title).not.toBeFocused();

  const header = await page.locator(".paper-note-header").boundingBox();
  const field = await page.locator(".paper-note-title-field").boundingBox();
  expect(field!.width).toBeLessThan(header!.width / 2);

  const box = (await title.boundingBox())!;
  await page.mouse.move(box.x + 10, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 40, box.y + box.height / 2);
  await page.mouse.up();
  await expect.poll(async () => (await invokeCalls(page, "plugin:window|start_dragging")).length).toBe(1);
  await expect(title).not.toBeFocused();

  await page.mouse.click(box.x + 2, box.y + box.height / 2);
  await expect(title).toBeFocused();
  expect(await title.evaluate((input: HTMLInputElement) => input.selectionStart)).toBe(0);
  await page.keyboard.type("新");
  await expect(title).toHaveValue("新读书笔记");
  expect((await invokeCalls(page, "plugin:window|start_dragging")).length).toBe(1);
});
