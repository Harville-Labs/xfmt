use xfmt_layout::write_spaces;

use super::{
    BYTE_ORDER_MARK, USUAL_INDENT,
    atom::{Atoms, Place, Shape},
    lex::{Lexer, is_space, name_end},
    params::Params,
    selector::Selectors,
    statement::{End, Piece, PieceKind, Sheet, fail},
    value::{Property, Values, Verbatim},
    verify, words,
};
use crate::{Style, Unformattable};

const OFF_MARKERS: [&[u8]; 2] = [b"prettier-ignore", b"biome-ignore format"];

#[derive(Default)]
pub(crate) struct Document {
    atoms: Atoms,
    values: Values,
    selectors: Selectors,
}

struct Writer<'a, 'b> {
    sheet: Sheet<'a>,
    parts: &'b mut Document,
    indent_width: usize,
    out: &'b mut Vec<u8>,
}

impl Document {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        self.values.follows_oracle = !style.hug;
        let widths = style.widths(USUAL_INDENT);
        self.atoms.start(widths);
        let start = if source.starts_with(BYTE_ORDER_MARK) {
            BYTE_ORDER_MARK.len()
        } else {
            0
        };
        out.reserve(source.len() + source.len() / 4);
        out.extend_from_slice(&source[..start]);
        let sheet = Sheet {
            source,
            at: start,
            depth: 0,
        };
        Writer {
            sheet,
            parts: self,
            indent_width: widths.indent,
            out,
        }
        .write()?;
        verify::same_meaning(
            sheet,
            Sheet {
                source: out,
                ..sheet
            },
        )
    }
}

impl<'a> Writer<'a, '_> {
    fn write(&mut self) -> Result<(), Unformattable> {
        let mut is_first = true;
        let mut is_off = false;
        while let Some(piece) = self.sheet.next_piece()? {
            let opens = piece.kind == PieceKind::Statement(End::Block);
            let depth = self.sheet.depth - usize::from(opens);
            let indent = depth * self.indent_width;
            let shares_line = piece.kind == PieceKind::Comment && piece.newlines == 0 && !is_first;
            if shares_line {
                self.out.push(b' ');
            } else if !(is_first && depth == 0 && piece.kind != PieceKind::Close) {
                let has_blank = piece.newlines > 1 && !is_first && piece.kind != PieceKind::Close;
                self.out
                    .extend_from_slice(if has_blank { b"\n\n" } else { b"\n" });
                write_spaces(self.out, indent);
            }
            is_first = opens;
            match piece.kind {
                PieceKind::Comment => {
                    self.out.extend_from_slice(piece.text);
                    let inside = piece.text[2..].trim_ascii_start();
                    is_off = OFF_MARKERS.iter().any(|marker| inside.starts_with(marker));
                    continue;
                }
                PieceKind::Close => self.out.push(b'}'),
                PieceKind::Statement(end) if is_off => {
                    self.verbatim(piece, end)?;
                    is_first = false;
                }
                PieceKind::Statement(End::Block) => {
                    if piece.text.starts_with(b"@") {
                        self.at_rule(piece, b" {", indent);
                    } else {
                        self.selector(piece, indent);
                    }
                }
                PieceKind::Statement(_) => {
                    if piece.text.starts_with(b"@") {
                        self.at_rule(piece, b";", indent);
                    } else {
                        self.declaration(piece, indent)?;
                    }
                }
            }
            is_off = false;
        }
        if !self.out.is_empty() && !self.out.ends_with(b"\n") {
            self.out.push(b'\n');
        }
        Ok(())
    }

    /// Writes a statement and its block as they are.
    fn verbatim(&mut self, piece: Piece, end: End) -> Result<(), Unformattable> {
        if end != End::Block {
            self.out.extend_from_slice(piece.text);
            self.out.push(b';');
            return Ok(());
        }
        let outside = self.sheet.depth - 1;
        while self.sheet.depth > outside {
            self.sheet.next_piece()?;
        }
        let text = &self.sheet.source[piece.start..self.sheet.at];
        self.out.extend_from_slice(text);
        Ok(())
    }

    fn lexer(&self, start: usize, end: usize) -> Lexer<'a> {
        Lexer::new(self.sheet.source, start, end)
    }

    fn at_rule(&mut self, piece: Piece, tail: &'static [u8], indent: usize) {
        let name_stop = name_end(piece.text, 1);
        let start = self.out.len();
        let name = &piece.text[..name_stop];
        if name.iter().any(u8::is_ascii_lowercase) {
            self.out.extend_from_slice(name);
        } else {
            words::write_lowercase(name, self.out);
        }
        let params = Params::of(&self.out[start + 1..], self.parts.values.follows_oracle);
        let text = piece.text[name_stop..].trim_ascii_start();
        if text.is_empty() {
            self.out.extend_from_slice(tail);
            return;
        }
        let first = piece.text[name_stop];
        let is_page = first == b':' && &self.out[start..] == b"@page";
        if is_space(first) || matches!(first, b'(' | b'[' | b'"' | b'\'') || is_page {
            self.out.push(b' ');
        }
        let end = piece.start + piece.text.len();
        let place = Place {
            indent,
            column: indent + self.out.len() - start,
            tail,
            follows_name: false,
        };
        let lexer = self.lexer(end - text.len(), end);
        let atoms = &mut self.parts.atoms;
        atoms.clear();
        match params.read(lexer, atoms) {
            Ok(()) => atoms.write(self.sheet.source, Shape::Continue, place, self.out),
            Err(Verbatim) => {
                self.out.extend_from_slice(text);
                self.out.extend_from_slice(tail);
            }
        }
    }

    fn selector(&mut self, piece: Piece, indent: usize) {
        let start = self.out.len();
        let end = piece.start + piece.text.len();
        let mut at = piece.start;
        loop {
            self.parts.atoms.clear();
            let atoms = &mut self.parts.atoms;
            let read = self.parts.selectors.read(self.sheet.source, at, end, atoms);
            let Ok(stop) = read else {
                self.out.truncate(start);
                self.out.extend_from_slice(piece.text);
                self.out.extend_from_slice(b" {");
                return;
            };
            let place = Place {
                indent,
                column: indent,
                tail: if stop < end { b"," } else { b" {" },
                follows_name: false,
            };
            atoms.write(self.sheet.source, Shape::Continue, place, self.out);
            if stop >= end {
                return;
            }
            self.out.push(b'\n');
            write_spaces(self.out, indent);
            at = stop + 1;
        }
    }

    fn declaration(&mut self, piece: Piece, indent: usize) -> Result<(), Unformattable> {
        let Some(colon) = piece.text.iter().position(|&byte| byte == b':') else {
            return fail(piece.start, "a declaration has no colon");
        };
        let name = piece.text[..colon].trim_ascii_end();
        if name.is_empty() {
            return fail(piece.start, "a declaration has no name");
        }
        if indent == 0 && name.starts_with(b"--") {
            return fail(piece.start, "a custom property is outside a rule");
        }
        if !name.contains(&b'/') && !is_property(name) {
            return fail(piece.start, "a declaration's name is not a name");
        }
        let start = self.out.len();
        if name.starts_with(b"--") || name.contains(&b'/') {
            self.out.extend_from_slice(name);
        } else {
            words::write_lowercase(name, self.out);
        }
        self.out.push(b':');
        let value = piece.text[colon + 1..].trim_ascii_start();
        let end = piece.start + piece.text.len();
        if value.is_empty() {
            if self.sheet.source.get(end).copied().is_some_and(is_space) {
                self.out.push(b' ');
            }
            self.out.push(b';');
            return Ok(());
        }
        let is_filter = value
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"progid:"));
        self.parts.atoms.clear();
        let lexer = self.lexer(end - value.len(), end);
        let atoms = &mut self.parts.atoms;
        let shape = if is_filter {
            Err(Verbatim)
        } else {
            self.parts.values.read(lexer, Property::of(name), atoms)
        };
        match shape {
            Ok(shape) => {
                let place = Place {
                    indent,
                    column: indent + self.out.len() - start,
                    tail: b";",
                    follows_name: true,
                };
                atoms.write(self.sheet.source, shape, place, self.out);
            }
            Err(Verbatim) => {
                self.out.push(b' ');
                self.out.extend_from_slice(value);
                self.out.push(b';');
            }
        }
        Ok(())
    }
}

/// Whether text is the name of a property. Tailwind has `--color-*`, and old hacks `*zoom`.
fn is_property(text: &[u8]) -> bool {
    let mut at = 0;
    while at < text.len() {
        let end = if text[at] == b'*' {
            at + 1
        } else {
            name_end(text, at)
        };
        if end == at {
            return false;
        }
        at = end;
    }
    true
}
