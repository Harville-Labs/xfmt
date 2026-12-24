//! Checks Dockerfiles.

mod command;
mod image;
mod names;
mod secret;
mod stage;

use xfmt_format::dockerfile::{File, Instruction, is_list, words};

use self::{image::Images, names::Names, stage::Stages};
use super::Pins;
use crate::{Finding, Rule, shell::Shell};

const DOWNLOAD: &str = "Nothing checks what this address sends, so the image changes when the file there does. Add `--checksum=sha256:<64 digits>` after `ADD`.";

/// An instruction with its lines put together.
struct Line<'a> {
    instruction: &'a Instruction,
    source: &'a [u8],
    text: Vec<u8>,
}

impl<'a> Line<'a> {
    fn new(instruction: &'a Instruction, source: &'a [u8]) -> Self {
        Self {
            instruction,
            source,
            text: instruction.joined(source),
        }
    }

    fn keyword(&self) -> &'static [u8] {
        self.instruction.keyword
    }

    fn words(&self) -> impl Iterator<Item = &[u8]> {
        words(&self.text)
    }

    /// The options in front, such as `--from=build`.
    fn flags(&self) -> impl Iterator<Item = &[u8]> {
        self.words().take_while(|word| word.starts_with(b"--"))
    }

    /// The words after the options.
    fn arguments(&self) -> impl Iterator<Item = &[u8]> {
        self.words().skip_while(|word| word.starts_with(b"--"))
    }

    /// Where a part of `text` is in the file.
    fn locate(&self, part: &[u8]) -> usize {
        let start = part.as_ptr() as usize - self.text.as_ptr() as usize;
        self.instruction.locate(start)
    }

    fn report(&self, rule: Rule, part: &[u8], message: impl Into<crate::Message>) -> Finding {
        Finding::new(rule, self.locate(part), message)
    }

    /// The commands of a `RUN`, and where they start in the file if they follow in a heredoc.
    fn script(&self) -> Option<(&[u8], Option<usize>)> {
        let body = self.instruction.body.of(self.source);
        if self.is_list() {
            return None;
        }
        if body.is_empty() {
            return Some((self.after_flags(), None));
        }
        let is_script = !body.starts_with(b"#!") && self.arguments().count() == 1;
        let end = memchr::memrchr(b'\n', body).unwrap_or(0);
        is_script.then_some((&body[..end], Some(self.instruction.body.start)))
    }

    fn is_list(&self) -> bool {
        is_list(self.after_flags())
    }

    fn after_flags(&self) -> &[u8] {
        let Some(first) = self.arguments().next() else {
            return &[];
        };
        let start = first.as_ptr() as usize - self.text.as_ptr() as usize;
        &self.text[start..]
    }
}

pub(super) fn check(source: &[u8], pins: Pins, shell: &mut Shell, findings: &mut Vec<Finding>) {
    let mut file = File::default();
    if file.read(source).is_err() {
        return;
    }
    let lines: Vec<Line> = file
        .instructions()
        .map(|instruction| Line::new(instruction, source))
        .collect();
    let mut stages = Stages::of(&lines);
    let images = Images::new(&lines, pins);
    let mut names = Names::default();
    let mut commands = command::Commands::new(source);
    for line in &lines {
        stages.enter(line, findings);
        images.check(line, &stages, findings);
        names.check(line, &stages, findings);
        match line.keyword() {
            b"FROM" => commands.enter_stage(),
            b"ENV" | b"ARG" => secret::check(line, findings),
            b"RUN" => commands.check(line, shell, findings),
            b"CMD" | b"ENTRYPOINT" => stages.check_start(line, findings),
            b"ADD" => check_download(line, findings),
            _ => {}
        }
    }
}

fn check_download(line: &Line, findings: &mut Vec<Finding>) {
    let is_checked = line.flags().any(|flag| flag.starts_with(b"--checksum="));
    let address = line.arguments().find(|word| {
        [&b"http://"[..], b"https://"]
            .iter()
            .any(|scheme| word.starts_with(scheme))
    });
    let is_repository = |address: &[u8]| {
        let path = address.split(|byte| matches!(byte, b'#' | b'?')).next();
        path.is_some_and(|path| path.ends_with(b".git"))
    };
    if let Some(address) = address.filter(|address| !is_checked && !is_repository(address)) {
        findings.push(line.report(Rule::UnverifiedDownload, address, DOWNLOAD));
    }
}
