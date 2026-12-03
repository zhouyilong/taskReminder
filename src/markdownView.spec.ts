import { describe, expect, it } from "vitest";
import { isWebUrl, markdownText, parseMarkdown } from "./markdownView";

it("parses release notes with Windows line endings and nested Markdown", () => {
  const notes = [
    "更新说明", "========", "",
    "- 修复 **便签**", "  - `保存`", "",
    "- [x] 通过校验", "",
    "| 平台 | 状态 |", "| --- | --- |", "| Windows | 就绪 |", "",
    "[文档][release]", "", "[release]: https://example.com/releases"
  ].join("\r\n");
  expect(parseMarkdown(notes).children).toMatchObject([
    { type: "heading", depth: 1, children: [{ value: "更新说明" }] },
    { type: "list", children: [
      { children: [{ type: "paragraph", children: [{ value: "修复 " }, { type: "strong" }] }, { type: "list" }] },
      { checked: true }
    ] },
    { type: "table" },
    { type: "paragraph", children: [{ type: "linkReference", identifier: "release" }] },
    { type: "definition", identifier: "release", url: "https://example.com/releases" }
  ]);
});

it("removes soft line breaks around Chinese text", () => {
  expect(markdownText("第一行\n第二行\nfoo\nbar")).toBe("第一行第二行foo\nbar");
});

describe("isWebUrl", () => {
  it("allows only valid absolute HTTP and HTTPS links", () => {
    expect(isWebUrl("https://example.com")).toBe(true);
    expect(isWebUrl("HTTP://example.com/a")).toBe(true);
    expect(isWebUrl("https://?")).toBe(false);
    expect(isWebUrl("javascript:alert(1)")).toBe(false);
    expect(isWebUrl("file:///C:/a")).toBe(false);
    expect(isWebUrl("/relative")).toBe(false);
  });
});
