import { describe, expect, it } from "vitest";
import { SseParser } from "./sse";

describe("SseParser", () => {
  it("解析事件名与数据，忽略心跳注释", () => {
    const parser = new SseParser();
    const events = parser.push(': ping\n\nevent: chat\ndata: {"a":1}\n\nevent: sync\ndata: x\n\n');
    expect(events).toEqual([
      { event: "chat", data: '{"a":1}' },
      { event: "sync", data: "x" }
    ]);
  });

  it("跨分块的行与多字节字符", () => {
    const parser = new SseParser();
    const bytes = new TextEncoder().encode('event: chat\ndata: {"text":"你好"}\n\n');
    // 在“你”的 UTF-8 编码中间切开
    const cut = bytes.indexOf(0xe4) + 1;
    expect(parser.push(bytes.slice(0, cut))).toEqual([]);
    expect(parser.push(bytes.slice(cut))).toEqual([{ event: "chat", data: '{"text":"你好"}' }]);
  });

  it("多行 data 用换行连接，支持 CRLF", () => {
    const parser = new SseParser();
    expect(parser.push("data: a\r\ndata: b\r\n\r\n")).toEqual([{ event: "", data: "a\nb" }]);
  });
});
