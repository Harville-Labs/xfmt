use std::{
    fs,
    io::{self, Write},
    ops::Range,
    path::{Path, PathBuf},
};

use annotate_snippets::{AnnotationKind, Level, Origin, Renderer, Snippet};
use xfmt_lint::Spot;

use crate::file::{FORMAT, Line};

/// Writes each finding with the code that it is about, and how many there are.
pub(crate) fn print(
    files: &[(PathBuf, Vec<Line>)],
    renderer: &Renderer,
    to: &mut impl Write,
) -> io::Result<()> {
    for (path, lines) in files {
        let source = fs::read_to_string(path).unwrap_or_default();
        for line in lines {
            writeln!(to, "{}\n", finding(path, line, &source, renderer))?;
        }
    }
    writeln!(to, "{}", summary(files))?;
    to.flush()
}

fn finding(path: &Path, line: &Line, source: &str, renderer: &Renderer) -> String {
    let title = Level::ERROR
        .with_name(line.rule.as_ref())
        .primary_title(line.message.as_ref());
    let path = path.to_string_lossy();
    let number = line.spot.line as usize;
    let code = source.lines().nth(number.saturating_sub(1));
    let group = match code.filter(|code| line.rule != FORMAT && !code.trim().is_empty()) {
        Some(code) => title.element(
            Snippet::source(code)
                .path(path)
                .line_start(number)
                .annotation(AnnotationKind::Primary.span(word_at(code, line.spot))),
        ),
        None => title.element(Origin::path(path).line(number)),
    };
    renderer.render(&[group])
}

/// Returns the word that starts at a place in a line, or else the character there.
fn word_at(code: &str, spot: Spot) -> Range<usize> {
    let column = (spot.column as usize).saturating_sub(1);
    let start = code.char_indices().nth(column);
    let start = start.map_or(code.len(), |(offset, _)| offset);
    let rest = &code[start..];
    let is_part = |character: char| character.is_alphanumeric() || character == '_';
    let word = rest.find(|character| !is_part(character));
    let word = word.unwrap_or(rest.len());
    let character = rest.chars().next().map_or(0, char::len_utf8);
    start..start + word.max(character)
}

fn summary(files: &[(PathBuf, Vec<Line>)]) -> String {
    let findings = files.iter().map(|(_, lines)| lines.len()).sum();
    if findings == 0 {
        return "xfmt found nothing to fix.".into();
    }
    let findings = counted(findings, "finding");
    format!("xfmt has {findings} in {}.", counted(files.len(), "file"))
}

fn counted(count: usize, name: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {name}{plural}")
}

#[cfg(test)]
mod tests {
    use xfmt_lint::Spot;

    use super::word_at;

    #[test]
    fn the_marked_part_is_a_word_or_one_character() {
        let marked = |code: &'static str, column| &code[word_at(code, Spot { line: 1, column })];
        assert_eq!(marked("    except_all: x", 5), "except_all");
        assert_eq!(marked("é = größe + 1", 5), "größe");
        assert_eq!(marked("a = # why", 5), "#");
        assert_eq!(marked("a", 9), "");
    }
}
