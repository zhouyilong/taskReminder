import { describe, expect, it } from "vitest";
import { renderMarkdown } from "./markdown";

describe("renderMarkdown", () => {
  it("escapes raw html", () => {
    const html = renderMarkdown("<img src=x onerror=alert(1)> **粗体**");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img");
    expect(html).toContain("<strong>粗体</strong>");
  });

  it("opens links safely", () => {
    const html = renderMarkdown("[链接](https://example.com)");
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer nofollow"');
  });

  it("does not render javascript links", () => {
    expect(renderMarkdown("[x](javascript:alert(1))")).not.toContain("href=\"javascript");
  });
});
