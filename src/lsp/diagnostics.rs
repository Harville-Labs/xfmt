use lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};

use super::document::Document;
use crate::{config::Mistake, file::Note};

const SOURCE: &str = "xfmt";

pub(crate) fn from_note(document: &Document, note: Note) -> Diagnostic {
    let severity = if note.rule == crate::file::FORMAT {
        DiagnosticSeverity::ERROR
    } else {
        DiagnosticSeverity::WARNING
    };
    Diagnostic {
        range: document.range(note.offset..document.end_of_token(note.offset)),
        severity: Some(severity),
        code: Some(NumberOrString::String(note.rule.into_owned())),
        source: Some(SOURCE.to_owned()),
        message: note.message.into_owned(),
        ..Diagnostic::default()
    }
}

pub(crate) fn from_mistake(document: &Document, mistake: Mistake) -> Diagnostic {
    Diagnostic {
        range: document.range(mistake.range),
        severity: Some(DiagnosticSeverity::ERROR),
        code: Some(NumberOrString::String("configuration".to_owned())),
        source: Some(SOURCE.to_owned()),
        message: mistake.message,
        ..Diagnostic::default()
    }
}
