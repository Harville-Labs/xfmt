use std::env;

use xfmt_format::Formatter;
use xfmt_syntax::{LANGUAGES, Scanner};

use crate::{
    file::{Job, Mode, Note, Worker},
    project::Assignment,
};

/// What a run would leave behind for one text.
pub(crate) struct Examined {
    pub(crate) text: Vec<u8>,
    pub(crate) notes: Vec<Note>,
}

pub(crate) struct Engine {
    scanners: Vec<Scanner>,
    formatters: Vec<Option<Formatter>>,
    worker: Worker,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            scanners: LANGUAGES.iter().map(Scanner::new).collect(),
            formatters: LANGUAGES.iter().map(Formatter::new).collect(),
            worker: Worker::default(),
        }
    }
}

impl Engine {
    /// Treats the text as a run in the file's project would.
    pub(crate) fn examine(&mut self, file: &Assignment, text: &str, mode: Mode) -> Examined {
        if let Err(error) = env::set_current_dir(&file.folder) {
            eprintln!("xfmt: {}: {error}", file.folder.display());
        }
        self.worker.source.clear();
        self.worker.source.extend_from_slice(text.as_bytes());
        let job = Job {
            path: &file.path,
            place: &file.path,
            syntax: file.syntax,
            scanner: &self.scanners[file.language],
            allowed: &file.allowed,
            checks: &file.checks.iter().collect::<Vec<_>>(),
            keeps_safety_comments: file.keeps_safety_comments,
            settings: file.settings,
            ending: None,
        };
        let formatter = self.formatters[file.language].as_mut();
        self.worker.examine(&job, formatter, mode);
        Examined {
            text: std::mem::take(&mut self.worker.source),
            notes: std::mem::take(&mut self.worker.notes),
        }
    }
}
