//! 滚动截图的拼接（v3.2.17）：连续截取同一块区域，找出相邻两帧的滚动距离，只把新露出来的行接到后面。
//!
//! 纯计算，不依赖系统接口。每行按横向分块取平均亮度作“指纹”，比较指纹得出位移；
//! 没有随滚动移动的部分（固定的页眉、页脚、侧栏）不参与比较，页脚只在最后补一次。

use super::capture::Frame;

/// 每行分成多少块。
const BLOCKS: usize = 32;
/// 亮度相差不超过这么多视为相同（文字抗锯齿会有细小差异）。
const TOLERANCE: u8 = 3;
/// 参与比较的块至少要有这么多，太少时无法判断。
const MIN_CELLS: usize = 24;
/// 比较的块过多时按间隔抽取，控制每帧的计算量。
const MAX_CELLS: usize = 5000;
/// 至少这么大比例的块吻合才认为找到了位移。
const MATCH_RATIO: f64 = 0.82;
/// 结果的最大高度（像素）：再长时图片难以打开、发送。
pub const MAX_HEIGHT: usize = 20_000;
/// 右侧不参与比较的宽度：滚动条的滑块自己在移动。
const SCROLLBAR: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// 画面没有滚动。
    Still,
    /// 已跟上滚动（往回滚时不新增内容）。
    Moved,
    /// 和上一帧对不上（滚得太快，或画面整个变了），仍以最后对上的一帧为准。
    Lost,
    /// 已到最大高度。
    Full,
}

/// 一帧的指纹，`rows × BLOCKS`。
struct Signature {
    rows: usize,
    cells: Vec<u8>,
}

impl Signature {
    fn new(frame: &Frame) -> Self {
        let (width, rows) = (frame.width as usize, frame.height as usize);
        // 很窄的选区没有余地去掉滚动条。
        let used = if width > SCROLLBAR * 8 {
            width - SCROLLBAR
        } else {
            width
        };
        let mut cells = Vec::with_capacity(rows * BLOCKS);
        for row in frame.pixels.chunks_exact(width * 4) {
            for block in 0..BLOCKS {
                let (from, to) = (used * block / BLOCKS, used * (block + 1) / BLOCKS);
                let sum: u32 = row[from * 4..to * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| {
                        (u32::from(p[0]) * 77 + u32::from(p[1]) * 151 + u32::from(p[2]) * 28) >> 8
                    })
                    .sum();
                cells.push((sum / (to - from).max(1) as u32) as u8);
            }
        }
        Self { rows, cells }
    }

    fn at(&self, row: usize, block: usize) -> u8 {
        self.cells[row * BLOCKS + block]
    }

    fn row(&self, row: usize) -> &[u8] {
        &self.cells[row * BLOCKS..(row + 1) * BLOCKS]
    }
}

fn close(a: u8, b: u8) -> bool {
    a.abs_diff(b) <= TOLERANCE
}

fn same_row(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1)
}

/// 两帧之间的位移：内容向上移动（往下滚）为正。
#[derive(Debug, PartialEq, Eq)]
enum Shift {
    None,
    By(isize),
    Unknown,
}

/// `header` / `footer`：两帧首尾没有变化的行数。
fn find_shift(prev: &Signature, next: &Signature, header: usize, footer: usize) -> Shift {
    let rows = next.rows;
    // 有内容（与上一行不同）且发生了变化的块。
    let mut moving: Vec<(usize, usize, u8, u8)> = Vec::new();
    for row in header.max(1)..rows - footer {
        for block in 0..BLOCKS {
            let (value, above) = (next.at(row, block), next.at(row - 1, block));
            if !close(value, above) && !close(value, prev.at(row, block)) {
                moving.push((row, block, value, above));
            }
        }
    }
    if moving.len() < MIN_CELLS {
        return Shift::None;
    }
    let step = moving.len().div_ceil(MAX_CELLS);
    let cells: Vec<_> = moving.into_iter().step_by(step).collect();
    let (top, bottom) = (header as isize, (rows - footer) as isize);
    // 两帧至少重叠八分之一，否则靠少量行碰巧吻合不可信。
    let reach = (bottom - top) - ((bottom - top) / 8).max(8);
    let enough = (cells.len() / 10).max(MIN_CELLS.min(cells.len()));
    let score = |shift: isize| -> Option<f64> {
        let (mut total, mut matched) = (0usize, 0usize);
        for &(row, block, value, above) in &cells {
            let from = row as isize + shift;
            if from > top && from < bottom {
                let from = from as usize;
                total += 1;
                // 连同上一行一起比：只看单行时，空白处很容易碰巧相同。
                matched += usize::from(
                    close(value, prev.at(from, block)) && close(above, prev.at(from - 1, block)),
                );
            }
        }
        (total >= enough).then_some(matched as f64 / total as f64)
    };
    let mut best: Option<(isize, f64)> = None;
    // 从小到大试：重复的内容（如空表格）取最近的一个位移。
    for distance in 1..=reach.max(0) {
        for shift in [distance, -distance] {
            if let Some(ratio) = score(shift) {
                if ratio >= MATCH_RATIO && best.is_none_or(|(_, top)| ratio > top + 0.02) {
                    best = Some((shift, ratio));
                }
            }
        }
    }
    best.map_or(Shift::Unknown, |(shift, _)| Shift::By(shift))
}

pub struct Stitcher {
    width: usize,
    height: usize,
    /// 已拼好的内容（RGBA），不含页脚。
    canvas: Vec<u8>,
    last: Frame,
    signature: Signature,
    /// `last` 顶端在结果中的位置；滚回起点之前时为负。
    position: isize,
    /// 是否已经滚动过（此前不知道页脚有多高）。
    moved: bool,
    /// 到过的最低位置，以及那一帧的画面：最后用它补上页脚。
    deepest: isize,
    bottom: Vec<u8>,
}

impl Stitcher {
    pub fn new(first: Frame) -> Self {
        Self {
            width: first.width as usize,
            height: first.height as usize,
            canvas: first.pixels.clone(),
            bottom: first.pixels.clone(),
            signature: Signature::new(&first),
            last: first,
            position: 0,
            moved: false,
            deepest: 0,
        }
    }

    fn stride(&self) -> usize {
        self.width * 4
    }

    fn canvas_rows(&self) -> usize {
        self.canvas.len() / self.stride()
    }

    /// 当前结果的总高度。
    pub fn rows(&self) -> usize {
        self.canvas_rows().max(self.deepest as usize + self.height)
    }

    /// 把 `frame`（顶端在 `position`）里还没有的行接上，直到它的第 `until` 行。
    fn append(&mut self, pixels: &[u8], position: isize, until: usize) {
        let start = self.canvas_rows() as isize - position;
        if start < 0 || start >= until as isize {
            return;
        }
        let stride = self.stride();
        self.canvas
            .extend_from_slice(&pixels[start as usize * stride..until * stride]);
    }

    pub fn push(&mut self, frame: Frame) -> Step {
        if frame.width as usize != self.width || frame.height as usize != self.height {
            return Step::Lost;
        }
        let next = Signature::new(&frame);
        let limit = self.height / 3;
        let fixed = |row: usize| same_row(self.signature.row(row), next.row(row));
        let header = (0..limit).take_while(|row| fixed(*row)).count();
        let footer = (0..limit)
            .take_while(|row| fixed(self.height - 1 - row))
            .count();
        let shift = match find_shift(&self.signature, &next, header, footer) {
            Shift::None => return Step::Still,
            Shift::Unknown => return Step::Lost,
            Shift::By(shift) => shift,
        };
        let until = self.height - footer;
        if !self.moved {
            // 第一次滚动才知道页脚有多高：从第一帧里去掉。
            self.moved = true;
            self.canvas.truncate(until * self.stride());
        }
        let position = self.position + shift;
        // 上一帧被多算进页脚的空白行先补上，再接新的一帧。
        let last = std::mem::replace(&mut self.last, frame);
        self.append(&last.pixels, self.position, until);
        let pixels = std::mem::take(&mut self.last.pixels);
        self.append(&pixels, position, until);
        if position >= self.deepest {
            self.deepest = position;
            self.bottom.clone_from(&pixels);
        }
        self.last.pixels = pixels;
        self.signature = next;
        self.position = position;
        if self.rows() >= MAX_HEIGHT {
            return Step::Full;
        }
        Step::Moved
    }

    /// 结果末尾的一段，缩小到 `width` 宽，供预览：返回（宽，高，RGBA）。
    pub fn preview(&self, width: u32, max_height: u32) -> (u32, u32, Vec<u8>) {
        let width = width.clamp(1, self.width as u32);
        let wanted = (max_height as usize * self.width / width as usize).max(1);
        let rows = self.canvas_rows();
        let from = rows.saturating_sub(wanted);
        let taken = rows - from;
        let height = ((taken * width as usize / self.width) as u32).clamp(1, max_height);
        let tail = image::RgbaImage::from_raw(
            self.width as u32,
            taken as u32,
            self.canvas[from * self.stride()..].to_vec(),
        )
        .unwrap_or_default();
        let small = image::imageops::thumbnail(&tail, width, height);
        (width, height, small.into_raw())
    }

    /// 拼好的整张图。
    pub fn finish(mut self) -> Frame {
        let bottom = std::mem::take(&mut self.bottom);
        self.append(&bottom, self.deepest, self.height);
        self.canvas.truncate(MAX_HEIGHT * self.stride());
        let height = self.canvas_rows() as u32;
        Frame {
            width: self.width as u32,
            height,
            pixels: self.canvas,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 320;

    /// 一页模拟的长文：每 20 行一行“文字”，内容各不相同。
    fn page(rows: usize) -> Vec<u8> {
        let mut pixels = vec![255u8; rows * WIDTH * 4];
        for y in 0..rows {
            if y % 20 >= 12 {
                continue;
            }
            let line = (y / 20) as u32;
            for x in 16..WIDTH - 40 {
                let mut noise = (line << 16) ^ ((y as u32 % 20 / 3) << 10) ^ (x as u32 / 5);
                for _ in 0..3 {
                    noise = (noise ^ (noise >> 15)).wrapping_mul(0x2c1b_3c6d);
                }
                noise ^= noise >> 12;
                if noise >> 30 == 0 {
                    let at = (y * WIDTH + x) * 4;
                    pixels[at..at + 3].fill(30);
                }
            }
        }
        pixels
    }

    fn view(page: &[u8], top: usize, height: usize) -> Frame {
        Frame {
            width: WIDTH as u32,
            height: height as u32,
            pixels: page[top * WIDTH * 4..(top + height) * WIDTH * 4].to_vec(),
        }
    }

    fn fill(frame: &mut Frame, rows: std::ops::Range<usize>, seed: usize) {
        for y in rows {
            for x in 0..WIDTH {
                let at = (y * WIDTH + x) * 4;
                let value = if (x / 7 + y / 3 + seed).is_multiple_of(3) {
                    60
                } else {
                    200
                };
                frame.pixels[at..at + 3].fill(value);
            }
        }
    }

    #[test]
    fn scrolling_down_rebuilds_the_page_exactly() {
        let page = page(1600);
        let mut stitcher = Stitcher::new(view(&page, 0, 400));
        let mut top = 0;
        for delta in [100, 37, 0, 250, 300, 13, 500] {
            top += delta;
            let step = stitcher.push(view(&page, top.min(1200), 400));
            if delta == 0 {
                assert_eq!(step, Step::Still);
            } else if delta == 500 {
                // 没有重叠：对不上，等用户滚回来。
                assert_eq!(step, Step::Lost);
                top = 700;
            } else {
                assert_eq!(step, Step::Moved, "滚动 {delta}");
            }
        }
        for top in [950, 1200] {
            assert_eq!(stitcher.push(view(&page, top, 400)), Step::Moved);
        }
        let result = stitcher.finish();
        assert_eq!(result.height, 1600);
        assert!(result.pixels == page, "逐像素一致");
    }

    #[test]
    fn scrolling_back_adds_nothing_and_can_continue() {
        let page = page(1200);
        let mut stitcher = Stitcher::new(view(&page, 100, 400));
        assert_eq!(stitcher.push(view(&page, 300, 400)), Step::Moved);
        assert_eq!(stitcher.push(view(&page, 150, 400)), Step::Moved);
        // 滚到起点之前：不往前接，继续往下时仍能对上。
        assert_eq!(stitcher.push(view(&page, 20, 400)), Step::Moved);
        assert_eq!(stitcher.push(view(&page, 260, 400)), Step::Moved);
        assert_eq!(stitcher.push(view(&page, 500, 400)), Step::Moved);
        let result = stitcher.finish();
        assert_eq!(result.height, 800);
        assert!(result.pixels == view(&page, 100, 800).pixels);
    }

    #[test]
    fn fixed_header_and_footer_appear_once() {
        let page = page(1500);
        let frame = |top: usize| {
            let mut frame = view(&page, top, 400);
            fill(&mut frame, 0..50, 0);
            fill(&mut frame, 360..400, 1);
            frame
        };
        let mut stitcher = Stitcher::new(frame(0));
        for top in [120, 300, 420] {
            assert!(matches!(stitcher.push(frame(top)), Step::Moved));
        }
        let result = stitcher.finish();
        assert_eq!(result.height, 820);
        let mut expected = view(&page, 0, 820);
        fill(&mut expected, 0..50, 0);
        let footer = frame(0).pixels[360 * WIDTH * 4..].to_vec();
        let at = 780 * WIDTH * 4;
        expected.pixels[at..].copy_from_slice(&footer);
        assert!(result.pixels == expected.pixels);
    }

    #[test]
    fn blinking_caret_and_moving_scrollbar_do_not_confuse() {
        let page = page(1200);
        let decorate = |top: usize, caret: bool| {
            let mut frame = view(&page, top, 400);
            for y in top / 4..top / 4 + 80 {
                let at = (y * WIDTH + WIDTH - 12) * 4;
                frame.pixels[at..at + 40].fill(120);
            }
            if caret {
                for y in 200..214 {
                    let at = (y * WIDTH + 8) * 4;
                    frame.pixels[at..at + 8].fill(0);
                }
            }
            frame
        };
        let mut stitcher = Stitcher::new(decorate(0, false));
        assert_eq!(stitcher.push(decorate(0, true)), Step::Still);
        assert_eq!(stitcher.push(decorate(180, false)), Step::Moved);
        assert_eq!(stitcher.push(decorate(300, true)), Step::Moved);
        assert_eq!(stitcher.rows(), 700);
    }

    #[test]
    fn a_different_page_is_reported_as_lost() {
        let page = page(1200);
        let mut stitcher = Stitcher::new(view(&page, 0, 400));
        let mut other = view(&page, 0, 400);
        fill(&mut other, 0..400, 2);
        assert_eq!(stitcher.push(other), Step::Lost);
        assert_eq!(stitcher.push(view(&page, 90, 400)), Step::Moved);
    }

    #[test]
    fn preview_shows_the_tail_at_the_requested_width() {
        let page = page(1200);
        let mut stitcher = Stitcher::new(view(&page, 0, 400));
        stitcher.push(view(&page, 200, 400));
        let (width, height, pixels) = stitcher.preview(160, 200);
        assert_eq!((width, height), (160, 200));
        assert_eq!(pixels.len(), 160 * 200 * 4);
    }
}
