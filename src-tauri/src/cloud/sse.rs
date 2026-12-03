//! `text/event-stream` 的增量解析。
//!
//! 网络分块可能落在一个多字节字符中间，因此按字节缓冲，凑齐整行后再解码。

/// 一条 `data:` 行及它所属的事件名（没有 `event:` 行时为空字符串）。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct SseData {
    pub event: String,
    pub data: String,
}

#[derive(Default)]
pub(super) struct SseParser {
    buffer: Vec<u8>,
    event: String,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseData> {
        self.buffer.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(offset) = self.buffer[start..].iter().position(|b| *b == b'\n') {
            let end = start + offset;
            let text = String::from_utf8_lossy(&self.buffer[start..end]);
            let line = text.trim_end_matches('\r');
            if line.is_empty() {
                self.event.clear();
            } else if let Some(event) = line.strip_prefix("event:") {
                self.event = event.trim().to_string();
            } else if let Some(data) = line.strip_prefix("data:") {
                out.push(SseData {
                    event: self.event.clone(),
                    data: data.trim().to_string(),
                });
            }
            start = end + 1;
        }
        self.buffer.drain(..start);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multibyte_characters_split_across_chunks_stay_intact() {
        let stream = "event: chat\r\ndata: {\"content\":\"你好 😀\"}\r\n\r\ndata: x\n".as_bytes();
        for size in 1..8 {
            let mut parser = SseParser::default();
            let items: Vec<SseData> = stream.chunks(size).flat_map(|c| parser.push(c)).collect();
            assert_eq!(
                items,
                vec![
                    SseData {
                        event: "chat".to_string(),
                        data: "{\"content\":\"你好 😀\"}".to_string(),
                    },
                    SseData {
                        event: String::new(),
                        data: "x".to_string(),
                    },
                ],
                "chunk size {size}"
            );
        }
    }
}
