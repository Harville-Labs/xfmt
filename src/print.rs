use std::{
    fmt::NumBuffer,
    io::{self, Write},
    path::PathBuf,
};

use crate::file::Line;

/// Writes one line for each finding.
pub(crate) fn print(files: &[(PathBuf, Vec<Line>)], to: &mut impl Write) -> io::Result<()> {
    let (mut line_digits, mut column_digits) = (NumBuffer::new(), NumBuffer::new());
    let mut text = String::new();
    for (path, lines) in files {
        let path = path.to_string_lossy();
        for line in lines {
            text.clear();
            let parts = [
                &path,
                ":",
                line.spot.line.format_into(&mut line_digits),
                ":",
                line.spot.column.format_into(&mut column_digits),
                " ",
                line.rule,
                ": ",
                &line.message,
                "\n",
            ];
            text.extend(parts);
            to.write_all(text.as_bytes())?;
        }
    }
    to.flush()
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
            rule: "dead-code",
            message: "Nothing uses it.".to_owned(),
        };
        let mut text = Vec::new();
        print(&[("a/b.ts".into(), vec![line])], &mut text).unwrap();
        assert_eq!(text, b"a/b.ts:12:3 dead-code: Nothing uses it.\n");
    }
}
