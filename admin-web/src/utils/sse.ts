// SSE（text/event-stream）增量解析（v3.2.5，后台聊天页读取 `/sync/events`）。
// 网络分块可能把一个中文字符或一行拆开：按字节流解码（TextDecoder stream 模式），只处理完整的行。

export interface SseMessage {
  /** `event:` 字段，缺省为空字符串（规范中视为 message）。 */
  event: string;
  data: string;
}

export class SseParser {
  private decoder = new TextDecoder("utf-8");
  private buffer = "";
  private event = "";
  private data: string[] = [];

  /** 喂入一块数据（字节或已解码的文本），返回其中完整的事件。 */
  push(chunk: Uint8Array | string): SseMessage[] {
    this.buffer += typeof chunk === "string" ? chunk : this.decoder.decode(chunk, { stream: true });
    const out: SseMessage[] = [];
    let index: number;
    while ((index = this.buffer.search(/\r\n|\r|\n/)) >= 0) {
      // 末尾单独的 \r 可能是被切开的 \r\n，等下一块再判断。
      if (this.buffer[index] === "\r" && index === this.buffer.length - 1) break;
      const line = this.buffer.slice(0, index);
      const sep = this.buffer.startsWith("\r\n", index) ? 2 : 1;
      this.buffer = this.buffer.slice(index + sep);
      this.feedLine(line, out);
    }
    return out;
  }

  private feedLine(line: string, out: SseMessage[]) {
    if (line === "") {
      if (this.data.length || this.event) {
        out.push({ event: this.event, data: this.data.join("\n") });
      }
      this.event = "";
      this.data = [];
      return;
    }
    // 注释行（服务端心跳 `: ping`）。
    if (line.startsWith(":")) return;
    const colon = line.indexOf(":");
    const field = colon < 0 ? line : line.slice(0, colon);
    let value = colon < 0 ? "" : line.slice(colon + 1);
    if (value.startsWith(" ")) value = value.slice(1);
    if (field === "event") this.event = value;
    else if (field === "data") this.data.push(value);
  }
}
