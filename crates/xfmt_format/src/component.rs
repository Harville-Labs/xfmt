use memchr::{memchr, memmem};
use xfmt_syntax::{ComponentReader, Dialect, Framework};

use crate::{
    Style, Unformattable, remove_carriage_returns,
    typescript::{Script, Setting},
};

/// Formats the scripts in a file and copies everything else.
pub(crate) struct Component {
    reader: ComponentReader,
    indent: usize,
    script: Script,
    unix_source: Vec<u8>,
    formatted: Vec<u8>,
}

impl Component {
    pub(crate) fn new(framework: Framework) -> Self {
        Self {
            reader: ComponentReader::new(framework),
            indent: match framework {
                Framework::Svelte => 2,
                Framework::Vue => 0,
            },
            script: Script::new(Dialect::TypeScript),
            unix_source: Vec::new(),
            formatted: Vec::new(),
        }
    }

    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let component = self.reader.read(source).map_err(|problem| Unformattable {
            offset: problem.offset,
            reason: problem.reason,
        })?;
        let mut copied = 0;
        for script in component.scripts {
            out.extend_from_slice(&source[copied..script.start]);
            let setting = Setting {
                dialect: script.dialect,
                style,
                indent: self.indent,
            };
            self.script(&source[script.start..script.end], setting, out)
                .map_err(|problem| Unformattable {
                    offset: script.start + problem.offset,
                    ..problem
                })?;
            copied = script.end;
        }
        out.extend_from_slice(&source[copied..]);
        Ok(())
    }

    fn script(
        &mut self,
        source: &[u8],
        setting: Setting,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        let start = out.len();
        if memchr(b'\r', source).is_none() {
            out.push(b'\n');
            self.script.statements(source, 0, setting, out)?;
        } else {
            remove_carriage_returns(source, &mut self.unix_source)?;
            self.formatted.clear();
            self.formatted.push(b'\n');
            self.script
                .statements(&self.unix_source, 0, setting, &mut self.formatted)
                .map_err(|problem| Unformattable {
                    offset: offset_with_carriage_returns(source, problem.offset),
                    ..problem
                })?;
            for line in self.formatted.split_inclusive(|&byte| byte == b'\n') {
                out.extend_from_slice(&line[..line.len() - 1]);
                out.extend_from_slice(b"\r\n");
            }
        }
        if closes_script(&out[start..]) && !closes_script(source) {
            return Err(Unformattable {
                offset: 0,
                reason: "formatting would end this script early",
            });
        }
        Ok(())
    }
}

fn closes_script(text: &[u8]) -> bool {
    memmem::find_iter(text, b"</").any(|at| {
        text[at + 2..]
            .get(..b"script".len())
            .is_some_and(|name| name.eq_ignore_ascii_case(b"script"))
    })
}

/// Finds an offset of a text without carriage returns in the text that has them.
fn offset_with_carriage_returns(source: &[u8], offset: usize) -> usize {
    let kept = source
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte != b'\r');
    kept.map(|(at, _)| at).nth(offset).unwrap_or(source.len())
}
