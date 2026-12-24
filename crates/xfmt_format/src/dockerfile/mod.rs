//! Reads Dockerfiles, and gives them one plain layout.

mod form;
mod read;
mod words;
mod write;

pub use form::is_list;
pub use read::{File, Instruction, Part, Range, Row};
pub use words::words;

use crate::{Style, Unformattable, shell};
use form::Form;

const USUAL_INDENT: usize = 4;
const CHANGED: &str = "the result would not build the same image, which is a bug in xfmt";
const SHELLS: &[&[u8]] = &[b"sh", b"ash", b"bash", b"dash", b"ksh", b"zsh"];

/// Formats Dockerfiles, reusing its buffers between them.
#[derive(Default)]
pub(crate) struct Dockerfile {
    before: File,
    after: File,
    script: shell::Script,
}

impl Dockerfile {
    pub(crate) fn format(
        &mut self,
        source: &[u8],
        style: Style,
        out: &mut Vec<u8>,
    ) -> Result<(), Unformattable> {
        self.before.read(source)?;
        let forms = forms(&self.before, source, &mut self.script);
        let mark: &[u8] = b"\xef\xbb\xbf";
        if source.starts_with(mark) {
            out.extend_from_slice(mark);
        }
        let mut writer = write::Writer {
            source,
            out,
            escape: self.before.escape,
            indent: style.widths(USUAL_INDENT).indent,
        };
        writer.write(&self.before, &forms);
        if out == source {
            return Ok(());
        }
        let is_same = self.after.read(out).is_ok()
            && self.before.escape == self.after.escape
            && says(&self.before, source, &forms)
                == says(
                    &self.after,
                    out,
                    &self::forms(&self.after, out, &mut self.script),
                );
        if is_same {
            Ok(())
        } else {
            Err(Unformattable {
                offset: 0,
                reason: CHANGED,
            })
        }
    }
}

fn forms(file: &File, source: &[u8], script: &mut shell::Script) -> Vec<Form> {
    let mut is_posix = true;
    let mut forms = Vec::new();
    for instruction in file.instructions() {
        match instruction.keyword {
            b"FROM" => is_posix = !names_windows(&instruction.joined(source)),
            b"SHELL" => is_posix = names_posix_shell(&instruction.joined(source)),
            _ => {}
        }
        forms.push(Form::of(instruction, source, file.escape, is_posix, script));
    }
    forms
}

fn names_windows(image: &[u8]) -> bool {
    let image = image.to_ascii_lowercase();
    [&b"windows"[..], b"nanoserver"]
        .iter()
        .any(|name| memchr::memmem::find(&image, name).is_some())
}

fn names_posix_shell(list: &[u8]) -> bool {
    let program = list.split(|&byte| byte == b'"').nth(1).unwrap_or_default();
    let name = program.rsplit(|&byte| byte == b'/').next();
    name.is_some_and(|name| SHELLS.contains(&name))
}

/// Lists the instructions and the comments of a file, without what the layout may change.
fn says(file: &File, source: &[u8], forms: &[Form]) -> Vec<Vec<u8>> {
    let mut forms = forms.iter();
    let mut lines = Vec::new();
    for part in &file.parts {
        match part {
            Part::Blank => {}
            Part::Comment(comment) => lines.push(comment.of(source).to_vec()),
            Part::Instruction(instruction) => {
                lines.push(instruction.keyword.to_vec());
                lines.extend(forms.next().map(Form::plain));
                lines.push(instruction.body.of(source).to_vec());
                let comments = instruction.rows.iter().filter(|row| row.is_comment);
                lines.extend(comments.map(|comment| comment.text.of(source).to_vec()));
            }
        }
    }
    lines
}
