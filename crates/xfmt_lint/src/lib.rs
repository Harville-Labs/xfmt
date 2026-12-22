mod comment;

use memchr::memchr_iter;
use xfmt_syntax::{Kind, Span, Syntax};

const MAX_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Comment,
    Suppression,
    FileLength,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::Suppression => "suppression",
            Self::FileLength => "file-length",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    pub offset: usize,
    pub message: String,
}

pub fn lint(syntax: &Syntax, source: &[u8], spans: &[Span], findings: &mut Vec<Finding>) {
    let mut in_header = true;
    let mut in_script_metadata = false;
    let mut previous_end = 0;
    for span in spans {
        let gap = &source[previous_end..span.start];
        in_header &= gap.iter().all(u8::is_ascii_whitespace);
        previous_end = span.end;
        if span.kind == Kind::String {
            in_header = false;
            continue;
        }
        let text = String::from_utf8_lossy(&source[span.start..span.end]);
        if text.trim_end() == "# /// script" {
            in_script_metadata = true;
            continue;
        }
        if in_script_metadata {
            in_script_metadata = text.trim_end() != "# ///";
            continue;
        }
        let Some((rule, message)) = comment::judge(syntax, &text, in_header, span.start) else {
            continue;
        };
        findings.push(Finding {
            rule,
            offset: span.start,
            message: message.to_owned(),
        });
    }
    if syntax.line_limit_applies {
        let lines = memchr_iter(b'\n', source).count();
        if lines > MAX_LINES {
            findings.push(Finding {
                rule: Rule::FileLength,
                offset: 0,
                message: format!(
                    "{lines} lines, over the limit of {MAX_LINES}. Split the file by responsibility."
                ),
            });
        }
    }
}
