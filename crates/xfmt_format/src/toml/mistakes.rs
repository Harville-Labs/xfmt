use std::collections::HashMap;

use super::{MAX_DEPTH, reader::Reader};
use crate::{Unformattable, mistakes::Mistake};

const ROOT: u32 = 0;

/// How a name was defined, which decides what may still be added to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The `a` of `[a.b]`, which a later `[a]` may still define.
    Implied,
    Header,
    /// The `a` of `a.b = 1`.
    Dotted,
    /// `[[a]]`
    Array,
    Value,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    kind: Kind,
    /// The table with its keys. For an array, that of its last item.
    table: u32,
}

struct Finder<'a, R> {
    reader: Reader<'a>,
    report: &'a mut R,
    names: HashMap<(u32, &'a [u8]), Entry>,
    last_table: u32,
}

/// Reports names that are defined twice, which TOML does not allow.
pub(crate) fn find_mistakes<R: FnMut(Mistake, usize)>(
    source: &[u8],
    report: &mut R,
) -> Result<(), Unformattable> {
    let mark = "\u{feff}".as_bytes();
    let finder = Finder {
        reader: Reader {
            source,
            at: if source.starts_with(mark) {
                mark.len()
            } else {
                0
            },
        },
        report,
        names: HashMap::new(),
        last_table: ROOT,
    };
    finder.find()
}

impl<'a, R: FnMut(Mistake, usize)> Finder<'a, R> {
    fn find(mut self) -> Result<(), Unformattable> {
        let mut table = ROOT;
        loop {
            self.skip_gap();
            match self.reader.peek() {
                None => return Ok(()),
                Some(b'[') => table = self.header()?,
                Some(_) => self.entry(table, 0)?,
            }
        }
    }

    fn skip_gap(&mut self) {
        self.reader.skip_gap();
        while self.reader.peek() == Some(b'#') {
            self.reader.comment();
            self.reader.skip_gap();
        }
    }

    fn next_table(&mut self) -> u32 {
        self.last_table += 1;
        self.last_table
    }

    fn part(&mut self) -> Result<&'a [u8], Unformattable> {
        self.reader.skip_spaces();
        let text = self.reader.key_part()?;
        self.reader.skip_spaces();
        Ok(match text {
            [b'"', inner @ .., _] if !inner.contains(&b'\\') => inner,
            [b'\'', inner @ .., _] => inner,
            _ => text,
        })
    }

    /// Returns the table that the header opens.
    fn header(&mut self) -> Result<u32, Unformattable> {
        let start = self.reader.at;
        self.reader.at += 1;
        let is_array = self.reader.eat(b'[');
        let mut parent = ROOT;
        let mut is_valid = true;
        let mut part = self.part()?;
        while self.reader.eat(b'.') {
            let table = self.next_table();
            let entry = *self.names.entry((parent, part)).or_insert(Entry {
                kind: Kind::Implied,
                table,
            });
            is_valid &= entry.kind != Kind::Value;
            parent = entry.table;
            part = self.part()?;
        }
        let kind = if is_array { Kind::Array } else { Kind::Header };
        let table = self.next_table();
        let entry = self
            .names
            .entry((parent, part))
            .or_insert(Entry { kind, table });
        let is_new = entry.table == table;
        if is_array && entry.kind == Kind::Array {
            entry.table = table;
        } else if !is_array && entry.kind == Kind::Implied {
            entry.kind = Kind::Header;
        } else {
            is_valid &= is_new;
        }
        let table = entry.table;
        for _ in 0..=usize::from(is_array) {
            if !self.reader.eat(b']') {
                return self.reader.fail("a table name is not closed by `]`");
            }
        }
        if is_valid {
            return Ok(table);
        }
        (self.report)(Mistake::DuplicateTable, start);
        Ok(self.next_table())
    }

    fn entry(&mut self, table: u32, depth: usize) -> Result<(), Unformattable> {
        let start = self.reader.at;
        let mut parent = table;
        let mut is_valid = true;
        let mut part = self.part()?;
        while self.reader.eat(b'.') {
            let table = self.next_table();
            let entry = *self.names.entry((parent, part)).or_insert(Entry {
                kind: Kind::Dotted,
                table,
            });
            is_valid &= entry.kind == Kind::Dotted;
            parent = entry.table;
            part = self.part()?;
        }
        let entry = Entry {
            kind: Kind::Value,
            table: self.next_table(),
        };
        is_valid &= self.names.insert((parent, part), entry).is_none();
        if !is_valid {
            (self.report)(Mistake::DuplicateKey, start);
        }
        if !self.reader.eat(b'=') {
            return self.reader.fail("a key is not followed by `=`");
        }
        self.reader.skip_spaces();
        self.value(depth)
    }

    fn value(&mut self, depth: usize) -> Result<(), Unformattable> {
        let close = match self.reader.peek() {
            Some(b'[') => b']',
            Some(b'{') => b'}',
            _ => return self.reader.scalar().map(|_| ()),
        };
        if depth > MAX_DEPTH {
            return self.reader.fail("brackets are nested more than 128 deep");
        }
        self.reader.at += 1;
        let table = self.next_table();
        loop {
            self.skip_gap();
            if self.reader.eat(close) {
                return Ok(());
            }
            if close == b'}' {
                self.entry(table, depth + 1)?;
            } else {
                self.value(depth + 1)?;
            }
            self.skip_gap();
            if !self.reader.eat(b',') && self.reader.peek() != Some(close) {
                return self
                    .reader
                    .fail("an item in brackets is not followed by a comma");
            }
        }
    }
}
