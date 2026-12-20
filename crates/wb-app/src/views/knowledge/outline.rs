//! 知识库预览滚动大纲：源码行与预览块的双向映射。

#[derive(Debug, Clone, Default)]
pub(super) struct ScrollOutline {
    /// Pairs of (source line, preview list item), including document start/end.
    pub(super) anchors: Vec<(f32, f32)>,
    /// `anchors` 的转置，反向查表用。滚动时每帧现算会白白分配一个 Vec。
    pub(super) reverse: Vec<(f32, f32)>,
}

impl ScrollOutline {
    pub(super) fn new(anchors: Vec<(f32, f32)>) -> Self {
        let reverse = anchors.iter().map(|(line, item)| (*item, *line)).collect();
        Self { anchors, reverse }
    }

    pub(super) fn item_for_line(&self, line: f32) -> f32 {
        map_axis(line, &self.anchors)
    }

    pub(super) fn line_for_item(&self, item: f32) -> f32 {
        map_axis(item, &self.reverse)
    }
}

pub(super) fn map_axis(pos: f32, anchors: &[(f32, f32)]) -> f32 {
    if anchors.is_empty() {
        return 0.0;
    }
    if anchors.len() == 1 || pos <= anchors[0].0 {
        return anchors[0].1;
    }
    for pair in anchors.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if pos <= x1 {
            if (x1 - x0).abs() < f32::EPSILON {
                return y0;
            }
            let t = ((pos - x0) / (x1 - x0)).clamp(0.0, 1.0);
            return y0 + t * (y1 - y0);
        }
    }
    anchors[anchors.len() - 1].1
}

pub(super) fn is_atx_heading(line: &str) -> bool {
    let t = line.trim();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes) && (t.len() == hashes || t.as_bytes().get(hashes) == Some(&b' '))
}

pub(super) fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

pub(super) fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        return true;
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && t.as_bytes().get(digits..digits + 2) == Some(b". ")
}

pub(super) fn is_hr(line: &str) -> bool {
    let t: String = line.trim().chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3
        && (t.bytes().all(|b| b == b'-')
            || t.bytes().all(|b| b == b'*')
            || t.bytes().all(|b| b == b'_'))
}

/// Approximate gpui-kit markdown list rows: each ATX heading, fence, rule,
/// list, blockquote or paragraph is one top-level block.
pub(super) fn markdown_scroll_outline(source: &str) -> ScrollOutline {
    let lines: Vec<&str> = source.split('\n').collect();
    let last_line = lines.len().saturating_sub(1);
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut next_item = 0usize;
    let mut in_fence = false;
    let mut para_open = false;
    let mut list_open = false;
    let mut quote_open = false;

    let close_flow = |para: &mut bool, list: &mut bool, quote: &mut bool| {
        *para = false;
        *list = false;
        *quote = false;
    };

    for (line_idx, line) in lines.iter().enumerate() {
        if is_fence(line) {
            if !in_fence {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                next_item += 1;
                in_fence = true;
            } else {
                in_fence = false;
            }
            continue;
        }
        if in_fence {
            continue;
        }
        if line.trim().is_empty() {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            continue;
        }
        if is_atx_heading(line) {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            headings.push((line_idx, next_item));
            next_item += 1;
            continue;
        }
        if is_hr(line) {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            next_item += 1;
            continue;
        }
        if line.trim_start().starts_with('>') {
            if !quote_open {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                quote_open = true;
                next_item += 1;
            }
            continue;
        }
        if is_list_item(line) {
            if !list_open {
                close_flow(&mut para_open, &mut list_open, &mut quote_open);
                list_open = true;
                next_item += 1;
            }
            continue;
        }
        if !para_open {
            close_flow(&mut para_open, &mut list_open, &mut quote_open);
            para_open = true;
            next_item += 1;
        }
    }

    let last_item = next_item.saturating_sub(1);
    let mut anchors: Vec<(f32, f32)> = Vec::new();
    if headings.first().is_none_or(|(line, _)| *line > 0) {
        anchors.push((0.0, 0.0));
    }
    for (line, item) in headings {
        let pair = (line as f32, item as f32);
        if anchors.last() != Some(&pair) {
            anchors.push(pair);
        }
    }
    let end = (last_line as f32, last_item as f32);
    if anchors.last() != Some(&end) {
        anchors.push(end);
    }
    ScrollOutline::new(anchors)
}
