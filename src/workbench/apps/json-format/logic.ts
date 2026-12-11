// JSON 格式化（v3.2.8）：自带解析器校验并定位错误；按原文重新排版，
// 保留键的顺序和数字的原始写法（不经 JSON.parse，避免大整数丢精度、数字键被重排）。

type Node =
  | { type: "object"; entries: [string, Node][] }
  | { type: "array"; items: Node[] }
  | { type: "literal"; raw: string };

export interface JsonError {
  message: string;
  /** 从 0 开始的字符位置。 */
  offset: number;
  /** 从 1 开始的行、列。 */
  line: number;
  column: number;
}

export type JsonResult = { ok: true; output: string; lines: number } | { ok: false; error: JsonError };

class ParseError extends Error {
  constructor(
    message: string,
    readonly offset: number
  ) {
    super(message);
  }
}

class Parser {
  private pos = 0;

  constructor(private readonly text: string) {}

  parse(): Node {
    this.skipSpace();
    if (this.pos >= this.text.length) throw new ParseError("内容为空", 0);
    const value = this.value();
    this.skipSpace();
    if (this.pos < this.text.length) throw new ParseError("JSON 已结束，后面还有多余内容", this.pos);
    return value;
  }

  private skipSpace() {
    while (this.pos < this.text.length && " \t\n\r﻿".includes(this.text[this.pos])) this.pos += 1;
  }

  private value(): Node {
    const ch = this.text[this.pos];
    if (ch === "{") return this.object();
    if (ch === "[") return this.array();
    if (ch === '"') return { type: "literal", raw: this.string() };
    if (ch === "-" || (ch >= "0" && ch <= "9")) return { type: "literal", raw: this.number() };
    for (const word of ["true", "false", "null"]) {
      if (this.text.startsWith(word, this.pos)) {
        this.pos += word.length;
        return { type: "literal", raw: word };
      }
    }
    if (ch === undefined) throw new ParseError("内容不完整，缺少值", this.pos);
    if (ch === "'") throw new ParseError("字符串要用双引号", this.pos);
    throw new ParseError(`这里不能出现 ${JSON.stringify(ch)}`, this.pos);
  }

  private object(): Node {
    const entries: [string, Node][] = [];
    this.pos += 1;
    this.skipSpace();
    if (this.text[this.pos] === "}") {
      this.pos += 1;
      return { type: "object", entries };
    }
    for (;;) {
      this.skipSpace();
      if (this.text[this.pos] !== '"') {
        if (this.text[this.pos] === "}") throw new ParseError("最后一项后面多了逗号", this.pos);
        throw new ParseError("这里应是用双引号括起的键名", this.pos);
      }
      const key = this.string();
      this.skipSpace();
      if (this.text[this.pos] !== ":") throw new ParseError("键名后缺少冒号", this.pos);
      this.pos += 1;
      this.skipSpace();
      entries.push([key, this.value()]);
      this.skipSpace();
      const ch = this.text[this.pos];
      if (ch === ",") {
        this.pos += 1;
        continue;
      }
      if (ch === "}") {
        this.pos += 1;
        return { type: "object", entries };
      }
      throw new ParseError(ch === undefined ? "对象没有结束，缺少 }" : "缺少逗号或 }", this.pos);
    }
  }

  private array(): Node {
    const items: Node[] = [];
    this.pos += 1;
    this.skipSpace();
    if (this.text[this.pos] === "]") {
      this.pos += 1;
      return { type: "array", items };
    }
    for (;;) {
      this.skipSpace();
      if (this.text[this.pos] === "]") throw new ParseError("最后一项后面多了逗号", this.pos);
      items.push(this.value());
      this.skipSpace();
      const ch = this.text[this.pos];
      if (ch === ",") {
        this.pos += 1;
        continue;
      }
      if (ch === "]") {
        this.pos += 1;
        return { type: "array", items };
      }
      throw new ParseError(ch === undefined ? "数组没有结束，缺少 ]" : "缺少逗号或 ]", this.pos);
    }
  }

  private string(): string {
    const start = this.pos;
    this.pos += 1;
    while (this.pos < this.text.length) {
      const ch = this.text[this.pos];
      if (ch === '"') {
        this.pos += 1;
        return this.text.slice(start, this.pos);
      }
      if (ch === "\\") {
        const next = this.text[this.pos + 1];
        if (next === "u") {
          if (!/^[0-9a-fA-F]{4}$/.test(this.text.slice(this.pos + 2, this.pos + 6))) {
            throw new ParseError("\\u 后应是 4 位十六进制数", this.pos);
          }
          this.pos += 6;
          continue;
        }
        if (next === undefined || !'"\\/bfnrt'.includes(next)) throw new ParseError("无效的转义字符", this.pos);
        this.pos += 2;
        continue;
      }
      if (ch < " ") throw new ParseError("字符串里不能直接换行或包含控制字符", this.pos);
      this.pos += 1;
    }
    throw new ParseError("字符串没有结束，缺少双引号", start);
  }

  private number(): string {
    const match = /^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/.exec(this.text.slice(this.pos));
    if (!match) throw new ParseError("数字格式不正确", this.pos);
    const end = this.pos + match[0].length;
    if (/[0-9.eE]/.test(this.text[end] ?? "")) throw new ParseError("数字格式不正确", end);
    this.pos = end;
    return match[0];
  }
}

const locate = (text: string, offset: number) => {
  const before = text.slice(0, offset);
  const line = before.split("\n").length;
  const column = offset - before.lastIndexOf("\n");
  return { line, column };
};

const parse = (text: string): { ok: true; node: Node } | { ok: false; error: JsonError } => {
  try {
    return { ok: true, node: new Parser(text).parse() };
  } catch (error) {
    if (error instanceof ParseError) {
      return { ok: false, error: { message: error.message, offset: error.offset, ...locate(text, error.offset) } };
    }
    throw error;
  }
};

const print = (node: Node, indent: string, depth: number): string => {
  if (node.type === "literal") return node.raw;
  const pretty = indent.length > 0;
  const inner = pretty ? `\n${indent.repeat(depth + 1)}` : "";
  const outer = pretty ? `\n${indent.repeat(depth)}` : "";
  const sep = pretty ? ": " : ":";
  if (node.type === "array") {
    if (!node.items.length) return "[]";
    return `[${node.items.map(item => inner + print(item, indent, depth + 1)).join(",")}${outer}]`;
  }
  if (!node.entries.length) return "{}";
  return `{${node.entries.map(([key, value]) => inner + key + sep + print(value, indent, depth + 1)).join(",")}${outer}}`;
};

export type JsonIndent = 2 | 4 | "tab";

const indentText = (indent: JsonIndent) => (indent === "tab" ? "\t" : " ".repeat(indent));

const result = (output: string): JsonResult => ({ ok: true, output, lines: output.split("\n").length });

export const formatJson = (text: string, indent: JsonIndent = 2): JsonResult => {
  const parsed = parse(text);
  return parsed.ok ? result(print(parsed.node, indentText(indent), 0)) : parsed;
};

export const minifyJson = (text: string): JsonResult => {
  const parsed = parse(text);
  return parsed.ok ? result(print(parsed.node, "", 0)) : parsed;
};

/** 只校验。 */
export const validateJson = (text: string): JsonError | null => {
  const parsed = parse(text);
  return parsed.ok ? null : parsed.error;
};

/** UTF-8 字节数。 */
export const byteLength = (text: string) => new TextEncoder().encode(text).length;
