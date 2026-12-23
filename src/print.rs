use std::{
    fmt::NumBuffer,
    io::{self, Write},
    path::PathBuf,
};

use xfmt_repo::{Work, in_parallel};

use crate::file::Line;

/// How many files are turned into text before that is written.
const ROUND: usize = 1024;

/// Writes one line for each finding.
pub(crate) fn print(files: &[(PathBuf, Vec<Line>)], to: &mut impl Write) -> io::Result<()> {
    for round in files.chunks(ROUND) {
        let texts = in_parallel(round.len(), Work::Looks, |range| lines_of(&round[range]));
        for text in texts {
            to.write_all(text.as_bytes())?;
        }
    }
    to.flush()
}

fn lines_of(files: &[(PathBuf, Vec<Line>)]) -> String {
    let (mut line_digits, mut column_digits) = (NumBuffer::new(), NumBuffer::new());
    let mut text = String::new();
    for (path, lines) in files {
        let path = path.to_string_lossy();
        for line in lines {
            text.extend([
                &path,
                ":",
                line.spot.line.format_into(&mut line_digits),
                ":",
                line.spot.column.format_into(&mut column_digits),
                " ",
                &line.rule,
                ": ",
                &line.message,
                "\n",
            ]);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use xfmt_lint::Spot;

    use super::print;
    use crate::file::Line;

    #[test]
    fn a_finding_is_one_line_with_its_place_and_rule() {
        let line = Line {
            spot: Spot {
                line: 12,
                column: 3,
            },
            rule: "dead-code".into(),
            message: "Nothing uses it.".into(),
        };
        let mut text = Vec::new();
        print(&[("a/b.ts".into(), vec![line])], &mut text).unwrap();
        assert_eq!(text, b"a/b.ts:12:3 dead-code: Nothing uses it.\n");
    }
}
