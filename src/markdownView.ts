// 只读 Markdown（更新说明等）的轻量解析：产出块级 / 行内结构，由 MarkdownView 组件用文本节点渲染，不经过 v-html。
// 覆盖常用语法：标题、段落、无序 / 有序 / 任务列表（可嵌套）、引用、代码块、表格、分隔线，
// 以及行内的粗体、斜体、删除线、行内代码、链接与裸网址。

export type MarkdownInline =
  | { type: "text"; text: string }
  | { type: "code"; text: string }
  | { type: "strong" | "em" | "del"; children: MarkdownInline[] }
  | { type: "link"; href: string; children: MarkdownInline[] }
  | { type: "break" };

export type MarkdownTableAlign = "left" | "center" | "right" | null;

export interface MarkdownListItem {
  /** 任务列表项的勾选状态；普通列表项为 null。 */
  checked: boolean | null;
  children: MarkdownBlock[];
}

export type MarkdownBlock =
  | { type: "heading"; level: number; children: MarkdownInline[] }
  | { type: "paragraph"; children: MarkdownInline[] }
  | { type: "code"; lang: string; text: string }
  | { type: "quote"; children: MarkdownBlock[] }
  | { type: "list"; ordered: boolean; start: number; items: MarkdownListItem[] }
  | { type: "table"; align: MarkdownTableAlign[]; header: MarkdownInline[][]; rows: MarkdownInline[][][] }
  | { type: "hr" };

const FENCE_PATTERN = /^( {0,3})(`{3,}|~{3,})[ \t]*([^\s`]*)[^`]*$/;
const HEADING_PATTERN = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const HR_PATTERN = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE_PATTERN = /^ {0,3}>[ \t]?(.*)$/;
const LIST_ITEM_PATTERN = /^( *)([-*+]|\d{1,9}[.)])(?:[ \t]+(.*))?$/;
const TASK_PATTERN = /^\[( |x|X)\](?:[ \t]+|$)(.*)$/;
const TABLE_DELIMITER_PATTERN = /^ {0,3}\|?(?:[ \t]*:?-+:?[ \t]*\|)*[ \t]*:?-+:?[ \t]*\|?[ \t]*$/;
const ESCAPABLE = "\\`*_{}[]()#+-.!|~<>";
const CJK_PATTERN = /[\u2E80-\u9FFF\uF900-\uFAFF\uFE30-\uFE4F\uFF00-\uFFEF]/;
const WORD_CHAR_PATTERN = /[\p{L}\p{N}]/u;
const BARE_URL_PATTERN = /^https?:\/\/[^\s<>"'`\u3000-\u303F\uFF00-\uFFEF]+/i;
const URL_TRAILING_PUNCTUATION = /[.,;:!?)\]'"]+$/;
const WEB_URL_PATTERN = /^https?:\/\/\S+$/i;

const isBlank = (line: string) => line.trim() === "";
const leadingSpaces = (line: string) => line.length - line.trimStart().length;
const isListItem = (line: string) => LIST_ITEM_PATTERN.test(line) && !HR_PATTERN.test(line);

/** 链接只有 http(s) 才可点击，其余协议按纯文本显示。 */
export const isWebUrl = (href: string): boolean => WEB_URL_PATTERN.test(href.trim());

export function parseMarkdown(source: string | null | undefined): MarkdownBlock[] {
  if (!source) return [];
  const lines = source.replace(/\r\n?/g, "\n").replace(/\t/g, "    ").split("\n");
  return parseBlocks(lines);
}

function startsBlock(line: string): boolean {
  return FENCE_PATTERN.test(line) || HEADING_PATTERN.test(line) || HR_PATTERN.test(line)
    || QUOTE_PATTERN.test(line) || isListItem(line);
}

function parseBlocks(lines: string[]): MarkdownBlock[] {
  const blocks: MarkdownBlock[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (isBlank(line)) {
      i += 1;
      continue;
    }

    const fence = FENCE_PATTERN.exec(line);
    if (fence) {
      const [, indent, marker, lang] = fence;
      const closing = new RegExp(`^ {0,3}${marker[0] === "`" ? "`" : "~"}{${marker.length},}[ \\t]*$`);
      const body: string[] = [];
      i += 1;
      while (i < lines.length && !closing.test(lines[i])) {
        const current = lines[i];
        body.push(current.slice(Math.min(indent.length, leadingSpaces(current))));
        i += 1;
      }
      i += 1;
      blocks.push({ type: "code", lang, text: body.join("\n") });
      continue;
    }

    const heading = HEADING_PATTERN.exec(line);
    if (heading) {
      blocks.push({ type: "heading", level: heading[1].length, children: parseInline(heading[2] ?? "") });
      i += 1;
      continue;
    }

    if (HR_PATTERN.test(line)) {
      blocks.push({ type: "hr" });
      i += 1;
      continue;
    }

    if (QUOTE_PATTERN.test(line)) {
      const body: string[] = [];
      while (i < lines.length && !isBlank(lines[i])) {
        const quote = QUOTE_PATTERN.exec(lines[i]);
        if (quote) {
          body.push(quote[1]);
        } else if (!startsBlock(lines[i])) {
          body.push(lines[i].trim());
        } else {
          break;
        }
        i += 1;
      }
      blocks.push({ type: "quote", children: parseBlocks(body) });
      continue;
    }

    if (isListItem(line)) {
      const parsed = parseList(lines, i);
      blocks.push(parsed.block);
      i = parsed.next;
      continue;
    }

    const table = parseTable(lines, i);
    if (table) {
      blocks.push(table.block);
      i = table.next;
      continue;
    }

    const paragraph: string[] = [];
    while (i < lines.length && !isBlank(lines[i]) && (paragraph.length === 0 || !startsBlock(lines[i]))) {
      paragraph.push(lines[i]);
      i += 1;
    }
    blocks.push({ type: "paragraph", children: parseInline(joinParagraph(paragraph)) });
  }
  return blocks;
}

function parseList(lines: string[], from: number): { block: MarkdownBlock; next: number } {
  const first = LIST_ITEM_PATTERN.exec(lines[from])!;
  const baseIndent = first[1].length;
  const ordered = /\d/.test(first[2]);
  const items: MarkdownListItem[] = [];
  let i = from;
  while (i < lines.length && isListItem(lines[i])) {
    const match = LIST_ITEM_PATTERN.exec(lines[i])!;
    const indent = match[1].length;
    if (indent < baseIndent || /\d/.test(match[2]) !== ordered) break;
    const afterMarker = lines[i].slice(indent + match[2].length);
    const padding = leadingSpaces(afterMarker);
    const contentIndent = indent + match[2].length + (padding >= 1 && padding <= 4 ? padding : 1);

    let content = match[3] ?? "";
    let checked: boolean | null = null;
    const task = TASK_PATTERN.exec(content);
    if (task) {
      checked = task[1] !== " ";
      content = task[2];
    }

    const body = [content];
    i += 1;
    while (i < lines.length) {
      const current = lines[i];
      if (isBlank(current)) {
        let next = i + 1;
        while (next < lines.length && isBlank(lines[next])) next += 1;
        if (next < lines.length && leadingSpaces(lines[next]) >= contentIndent) {
          for (; i < next; i += 1) body.push("");
          continue;
        }
        break;
      }
      const lead = leadingSpaces(current);
      if (lead >= contentIndent) {
        body.push(current.slice(contentIndent));
      } else if (isListItem(current)) {
        // 缩进不足内容列、但比当前项更深的列表项也视为子列表（兼容两空格缩进的有序列表）。
        if (lead <= indent) break;
        body.push(current.slice(lead));
      } else if (body[body.length - 1] !== "" && !startsBlock(current)) {
        body.push(current.trim());
      } else {
        break;
      }
      i += 1;
    }
    items.push({ checked, children: parseBlocks(body) });
  }
  const start = ordered ? Number.parseInt(first[2], 10) : 1;
  return { block: { type: "list", ordered, start, items }, next: i };
}

function splitTableRow(line: string): string[] {
  let row = line.trim();
  if (row.startsWith("|")) row = row.slice(1);
  if (row.endsWith("|") && !row.endsWith("\\|")) row = row.slice(0, -1);
  const cells: string[] = [];
  let cell = "";
  for (let index = 0; index < row.length; index += 1) {
    const char = row[index];
    if (char === "\\" && row[index + 1] === "|") {
      cell += "|";
      index += 1;
    } else if (char === "|") {
      cells.push(cell.trim());
      cell = "";
    } else {
      cell += char;
    }
  }
  cells.push(cell.trim());
  return cells;
}

function parseTable(lines: string[], from: number): { block: MarkdownBlock; next: number } | null {
  const headerLine = lines[from];
  const delimiter = lines[from + 1];
  if (!headerLine.includes("|") || delimiter === undefined || !TABLE_DELIMITER_PATTERN.test(delimiter)) {
    return null;
  }
  const header = splitTableRow(headerLine);
  const align = splitTableRow(delimiter).map<MarkdownTableAlign>(cell => {
    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    if (left && right) return "center";
    if (right) return "right";
    if (left) return "left";
    return null;
  });
  if (align.length !== header.length) return null;
  const rows: MarkdownInline[][][] = [];
  let i = from + 2;
  while (i < lines.length && !isBlank(lines[i]) && lines[i].includes("|") && !startsBlock(lines[i])) {
    const cells = splitTableRow(lines[i]);
    rows.push(header.map((_, column) => parseInline(cells[column] ?? "")));
    i += 1;
  }
  return { block: { type: "table", align, header: header.map(cell => parseInline(cell)), rows }, next: i };
}

/** 段内换行：行尾两个空格或反斜杠为硬换行；其余软换行在中文之间直接相连，否则以空格相连。 */
function joinParagraph(lines: string[]): string {
  let text = "";
  lines.forEach((raw, index) => {
    const hardBreak = / {2,}$/.test(raw) || /\\$/.test(raw.trimEnd());
    let line = raw.trim();
    if (hardBreak && line.endsWith("\\")) line = line.slice(0, -1);
    if (index > 0 && !text.endsWith("\n")) {
      const cjk = CJK_PATTERN.test(text.slice(-1)) || CJK_PATTERN.test(line.charAt(0));
      text += cjk ? "" : " ";
    }
    text += line;
    if (hardBreak && index < lines.length - 1) text += "\n";
  });
  return text;
}

export function parseInline(source: string): MarkdownInline[] {
  const nodes: MarkdownInline[] = [];
  let text = "";
  const flush = () => {
    if (text) nodes.push({ type: "text", text });
    text = "";
  };
  const push = (node: MarkdownInline) => {
    flush();
    nodes.push(node);
  };

  let i = 0;
  while (i < source.length) {
    const char = source[i];
    const rest = source.slice(i);
    const previous = i > 0 ? source[i - 1] : "";

    if (char === "\\" && i + 1 < source.length && ESCAPABLE.includes(source[i + 1])) {
      text += source[i + 1];
      i += 2;
      continue;
    }

    if (char === "\n") {
      push({ type: "break" });
      i += 1;
      continue;
    }

    if (char === "`") {
      const code = /^(`+)([\s\S]*?[^`])\1(?!`)/.exec(rest);
      if (code) {
        const value = code[2].replace(/\n/g, " ");
        push({ type: "code", text: /^ .* $/.test(value) && value.trim() ? value.slice(1, -1) : value });
        i += code[0].length;
        continue;
      }
      const run = /^`+/.exec(rest)![0];
      text += run;
      i += run.length;
      continue;
    }

    if (char === "!" && source[i + 1] === "[") {
      const image = /^!\[([^\]]*)\]\(([^)\s]*)(?:[ \t]+"[^"]*")?\)/.exec(rest);
      if (image) {
        text += image[1];
        i += image[0].length;
        continue;
      }
    }

    if (char === "[") {
      const link = /^\[((?:\\.|[^\]\\])*)\]\(\s*<?([^)\s>]*)>?(?:[ \t]+"[^"]*")?\s*\)/.exec(rest);
      if (link) {
        push({ type: "link", href: link[2], children: parseInline(link[1]) });
        i += link[0].length;
        continue;
      }
    }

    if (char === "<") {
      const autolink = /^<(https?:\/\/[^\s<>]+)>/i.exec(rest);
      if (autolink) {
        push({ type: "link", href: autolink[1], children: [{ type: "text", text: autolink[1] }] });
        i += autolink[0].length;
        continue;
      }
    }

    if ((char === "h" || char === "H") && !/[A-Za-z0-9]/.test(previous)) {
      const bare = BARE_URL_PATTERN.exec(rest);
      if (bare) {
        const url = bare[0].replace(URL_TRAILING_PUNCTUATION, "");
        if (url.length > url.indexOf("//") + 2) {
          push({ type: "link", href: url, children: [{ type: "text", text: url }] });
          i += url.length;
          continue;
        }
      }
    }

    const emphasis = matchEmphasis(rest, previous);
    if (emphasis) {
      push({ type: emphasis.type, children: parseInline(emphasis.content) });
      i += emphasis.length;
      continue;
    }

    text += char;
    i += 1;
  }
  flush();
  return nodes;
}

function matchEmphasis(rest: string, previous: string): { type: "strong" | "em" | "del"; content: string; length: number } | null {
  const char = rest[0];
  if (char === "~") {
    const del = /^~~(?=\S)([\s\S]*?\S)~~/.exec(rest);
    return del ? { type: "del", content: del[1], length: del[0].length } : null;
  }
  if (char !== "*" && char !== "_") return null;
  // 下划线不在单词内部生效，避免 CHAT_ENABLED 这类标识被当作斜体。
  if (char === "_" && previous && WORD_CHAR_PATTERN.test(previous)) return null;
  const after = (match: RegExpExecArray) => rest.charAt(match[0].length);
  const boundaryOk = (match: RegExpExecArray) => char !== "_" || !WORD_CHAR_PATTERN.test(after(match));

  const strong = char === "*"
    ? /^\*\*(?=\S)([\s\S]*?\S)\*\*/.exec(rest)
    : /^__(?=\S)([\s\S]*?\S)__/.exec(rest);
  if (strong && boundaryOk(strong)) return { type: "strong", content: strong[1], length: strong[0].length };

  const em = char === "*"
    ? /^\*(?=[^\s*])([\s\S]*?[^\s*])\*(?!\*)/.exec(rest)
    : /^_(?=[^\s_])([\s\S]*?[^\s_])_(?!_)/.exec(rest);
  if (em && boundaryOk(em)) return { type: "em", content: em[1], length: em[0].length };
  return null;
}
