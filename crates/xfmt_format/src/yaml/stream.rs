use super::{
    USUAL_INDENT,
    event::{Event, Kind},
    mistakes::Finder,
    parse::{Buffers, Parser},
    reader::fail,
    verify,
    write::Writer,
};
use crate::{Style, Unformattable, mistakes::Mistake, rows::Rows};

const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();
const OFF_MARKER: &[u8] = b"prettier-ignore";

#[derive(Default)]
pub(crate) struct Stream {
    events: Vec<Event>,
    new_events: Vec<Event>,
    buffers: Buffers,
    rows: Rows,
    columns: Vec<usize>,
}

impl Stream {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let source = match source.strip_prefix(BYTE_ORDER_MARK) {
            Some(rest) => {
                out.extend_from_slice(BYTE_ORDER_MARK);
                rest
            }
            None => source,
        };
        let start = out.len();
        self.lay_out(source, style, out).map_err(|mut problem| {
            problem.offset += start;
            problem
        })
    }

    pub(crate) fn find_mistakes(
        &mut self,
        source: &[u8],
        report: &mut impl FnMut(Mistake, usize),
    ) -> Result<(), Unformattable> {
        let text = source.strip_prefix(BYTE_ORDER_MARK).unwrap_or(source);
        let mark = source.len() - text.len();
        Parser::new(text, &mut self.events, &mut self.buffers).parse()?;
        let mut report = |mistake, offset| report(mistake, offset + mark);
        Finder::new(text, &mut report).find(&self.events)
    }

    fn lay_out(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        if let Some(offset) = disputed_character(source) {
            return Err(Unformattable {
                offset,
                reason: "it has a character that YAML parsers read in different ways",
            });
        }
        let start = out.len();
        let mut shallow = Parser::new(source, &mut self.events, &mut self.buffers).parse()?;
        if self.is_switched_off(source) {
            out.extend_from_slice(source);
            return Ok(());
        }
        let mut writer = Writer {
            source,
            out,
            rows: &mut self.rows,
            columns: &mut self.columns,
            widths: style.widths(USUAL_INDENT),
            follows_oracle: !style.hug,
        };
        writer.write(&self.events)?;
        if out.len() > start && !self.ends_inside_block(source) {
            out.push(b'\n');
        }
        let result = &out[start..];
        if result != source {
            shallow = Parser::new(result, &mut self.new_events, &mut self.buffers)
                .parse()
                .and_then(|shallow| {
                    verify::same_events(source, &self.events, result, &self.new_events)?;
                    Ok(shallow)
                })
                .map_err(|problem| Unformattable {
                    offset: 0,
                    reason: problem.reason,
                })?;
        }
        match shallow {
            None => Ok(()),
            Some(_) => fail(
                0,
                "the result would have a line that is not deeper than its key, which is a bug in xfmt",
            ),
        }
    }

    /// Whether a comment asks formatters to stay away from part of the file.
    fn is_switched_off(&self, source: &[u8]) -> bool {
        memchr::memmem::find(source, OFF_MARKER).is_some()
            && self.events.iter().any(|event| {
                let text = event.text(source);
                matches!(event.kind, Kind::Comment | Kind::Trailing)
                    && text[1..].trim_ascii_start().starts_with(OFF_MARKER)
            })
    }

    /// Whether adding a line break at the end would add it to the text of a scalar.
    fn ends_inside_block(&self, source: &[u8]) -> bool {
        !source.ends_with(b"\n")
            && self.events.last().is_some_and(|event| {
                event.kind == Kind::Block
                    && event.end as usize == source.len()
                    && !matches!(source.get(event.start as usize + 1), Some(b'-'))
            })
    }
}

/// Finds a line break that only some versions of YAML know, or a byte order mark inside the file.
fn disputed_character(source: &[u8]) -> Option<usize> {
    memchr::memchr3_iter(0xC2, 0xE2, 0xEF, source).find(|&at| {
        matches!(
            source[at..],
            [0xC2, 0x85, ..] | [0xE2, 0x80, 0xA8 | 0xA9, ..] | [0xEF, 0xBB, 0xBF, ..]
        )
    })
}
