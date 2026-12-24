//! Finds how wide the code after each possible line break is.

use xfmt_layout::display_width;

use super::{
    item::{Item, Newlines},
    stream::Items,
};

/// The buffers of a printer, which the next file can use again.
#[derive(Default)]
pub(super) struct Buffers {
    pub(super) lengths: Vec<i64>,
    waiting: Vec<u32>,
}

pub(super) fn measure(source: &str, items: &Items, line: i64, buffers: &mut Buffers) {
    let Buffers { lengths, waiting } = buffers;
    lengths.clear();
    waiting.clear();
    let mut total = 0;
    let is_break = |index: u32| matches!(items.list[index as usize], Item::Break { .. });
    for (index, item) in items.list.iter().enumerate() {
        let length = match *item {
            Item::Open { .. } => {
                waiting.push(index as u32);
                -total
            }
            Item::Close => {
                while let Some(index) = waiting.pop() {
                    lengths[index as usize] += total;
                    if !is_break(index) {
                        break;
                    }
                }
                0
            }
            Item::Break { size, newlines, .. } => {
                if let Some(last) = waiting.last().copied().filter(|index| is_break(*index)) {
                    lengths[last as usize] += total;
                    waiting.pop();
                }
                waiting.push(index as u32);
                let length = -total;
                total += match newlines {
                    Newlines::Elective { .. } => i64::from(size),
                    _ => line,
                };
                length
            }
            Item::Space { size, .. } => {
                total += i64::from(size);
                i64::from(size)
            }
            Item::Syntax { start, end } => {
                let text = &source.as_bytes()[start as usize..end as usize];
                let width = display_width(text) as i64;
                total += width;
                width
            }
            Item::Comment { index, ends_line } => {
                let width = items.comments[index as usize].width as i64;
                if !ends_line {
                    total += width;
                }
                width
            }
            Item::Verbatim { index } => {
                let place = items.verbatims[index as usize];
                let text = &source.as_bytes()[place.start as usize..place.end as usize];
                let width = if text.contains(&b'\n') {
                    line
                } else {
                    display_width(text) as i64
                };
                total += width;
                width
            }
            Item::ListEnd {
                is_collection: true,
                is_single: false,
                ..
            } => {
                total += 1;
                1
            }
            _ => 0,
        };
        lengths.push(length);
    }
    while let Some(index) = waiting.pop() {
        lengths[index as usize] += total;
    }
}
