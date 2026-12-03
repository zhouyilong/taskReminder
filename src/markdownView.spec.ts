import { describe, expect, it } from "vitest";
import { isWebUrl, parseInline, parseMarkdown } from "./markdownView";

const text = (value: string) => ({ type: "text", text: value });

describe("parseMarkdown", () => {
  it("returns nothing for empty input", () => {
    expect(parseMarkdown("")).toEqual([]);
    expect(parseMarkdown(null)).toEqual([]);
    expect(parseMarkdown("  \n\n ")).toEqual([]);
  });

  it("parses headings, paragraphs and horizontal rules", () => {
    expect(parseMarkdown("# 任务提醒 v3.1.2\n\n## 修复 ##\n\n正文一行\n---\n#标签不是标题")).toEqual([
      { type: "heading", level: 1, children: [text("任务提醒 v3.1.2")] },
      { type: "heading", level: 2, children: [text("修复")] },
      { type: "paragraph", children: [text("正文一行")] },
      { type: "hr" },
      { type: "paragraph", children: [text("#标签不是标题")] }
    ]);
  });

  it("joins soft line breaks without stray spaces between Chinese text", () => {
    expect(parseMarkdown("第一行\n第二行\nfoo\nbar")).toEqual([
      { type: "paragraph", children: [text("第一行第二行foo bar")] }
    ]);
    expect(parseMarkdown("行尾两个空格  \n下一行")).toEqual([
      { type: "paragraph", children: [text("行尾两个空格"), { type: "break" }, text("下一行")] }
    ]);
  });

  it("parses nested bullet lists with inline formatting", () => {
    const blocks = parseMarkdown([
      "- 新增环境变量（见 `deploy/.env.example`）：",
      "  - `CHAT_ENABLED`（默认 `true`）：设为 `false` 关闭聊天。",
      "  - `CHAT_RETENTION_DAYS`",
      "- 同步协议版本不变。"
    ].join("\n"));
    expect(blocks).toHaveLength(1);
    const list = blocks[0];
    expect(list).toMatchObject({ type: "list", ordered: false });
    if (list.type !== "list") throw new Error("expected list");
    expect(list.items).toHaveLength(2);
    expect(list.items[0].children[0]).toEqual({
      type: "paragraph",
      children: [text("新增环境变量（见 "), { type: "code", text: "deploy/.env.example" }, text("）：")]
    });
    const nested = list.items[0].children[1];
    expect(nested).toMatchObject({ type: "list", ordered: false });
    if (nested.type !== "list") throw new Error("expected nested list");
    expect(nested.items).toHaveLength(2);
    expect(nested.items[1].children).toEqual([
      { type: "paragraph", children: [{ type: "code", text: "CHAT_RETENTION_DAYS" }] }
    ]);
    expect(list.items[1].children).toEqual([{ type: "paragraph", children: [text("同步协议版本不变。")] }]);
  });

  it("parses ordered lists, start numbers, task items and loose items", () => {
    const blocks = parseMarkdown("3. 第一步\n\n   补充说明\n4. 第二步\n  - 子项\n\n- [x] 已完成\n- [ ] 未完成");
    expect(blocks[0]).toMatchObject({ type: "list", ordered: true, start: 3 });
    if (blocks[0].type !== "list") throw new Error("expected list");
    expect(blocks[0].items[0].children).toEqual([
      { type: "paragraph", children: [text("第一步")] },
      { type: "paragraph", children: [text("补充说明")] }
    ]);
    expect(blocks[0].items[1].children[1]).toMatchObject({ type: "list", ordered: false });
    expect(blocks[1]).toMatchObject({
      type: "list",
      items: [{ checked: true }, { checked: false }]
    });
  });

  it("keeps fenced code verbatim", () => {
    expect(parseMarkdown("```bash\ncurl -fsS **not bold**\n  indented\n```\n后续")).toEqual([
      { type: "code", lang: "bash", text: "curl -fsS **not bold**\n  indented" },
      { type: "paragraph", children: [text("后续")] }
    ]);
  });

  it("parses block quotes and tables", () => {
    expect(parseMarkdown("> 注意\n> **升级前备份**")).toEqual([{
      type: "quote",
      children: [{ type: "paragraph", children: [text("注意"), { type: "strong", children: [text("升级前备份")] }] }]
    }]);
    expect(parseMarkdown("| 变量 | 默认值 |\n| :--- | ---: |\n| `A` | 1 |\n| B |")).toEqual([{
      type: "table",
      align: ["left", "right"],
      header: [[text("变量")], [text("默认值")]],
      rows: [
        [[{ type: "code", text: "A" }], [text("1")]],
        [[text("B")], []]
      ]
    }]);
  });

  it("normalizes Windows line endings", () => {
    expect(parseMarkdown("# 标题\r\n\r\n- 一\r\n- 二")).toHaveLength(2);
  });
});

describe("parseInline", () => {
  it("parses emphasis, strikethrough and code", () => {
    expect(parseInline("**粗体** *斜体* _斜_ ~~删除~~ `a*b*c`")).toEqual([
      { type: "strong", children: [text("粗体")] },
      text(" "),
      { type: "em", children: [text("斜体")] },
      text(" "),
      { type: "em", children: [text("斜")] },
      text(" "),
      { type: "del", children: [text("删除")] },
      text(" "),
      { type: "code", text: "a*b*c" }
    ]);
  });

  it("does not treat underscores inside identifiers or spaced asterisks as emphasis", () => {
    expect(parseInline("CHAT_RATE_LIMIT_PER_10S 与 2 * 3 * 4")).toEqual([text("CHAT_RATE_LIMIT_PER_10S 与 2 * 3 * 4")]);
  });

  it("parses links, autolinks and bare urls", () => {
    expect(parseInline("见[文档](https://example.com/a?b=1)、<https://x.test>，或 https://y.test/p。")).toEqual([
      text("见"),
      { type: "link", href: "https://example.com/a?b=1", children: [text("文档")] },
      text("、"),
      { type: "link", href: "https://x.test", children: [text("https://x.test")] },
      text("，或 "),
      { type: "link", href: "https://y.test/p", children: [text("https://y.test/p")] },
      text("。")
    ]);
  });

  it("supports escapes and image alt text", () => {
    expect(parseInline("\\*不是斜体\\* ![截图](a.png)")).toEqual([text("*不是斜体* 截图")]);
  });

  it("leaves unmatched markers as text", () => {
    expect(parseInline("**未闭合 `反引号 [链接")).toEqual([text("**未闭合 `反引号 [链接")]);
  });
});

describe("isWebUrl", () => {
  it("only allows http and https", () => {
    expect(isWebUrl("https://example.com")).toBe(true);
    expect(isWebUrl("HTTP://example.com/a")).toBe(true);
    expect(isWebUrl("javascript:alert(1)")).toBe(false);
    expect(isWebUrl("file:///C:/a")).toBe(false);
    expect(isWebUrl("/relative")).toBe(false);
  });
});
