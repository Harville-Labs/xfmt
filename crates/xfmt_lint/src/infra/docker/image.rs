use memchr::memmem;

use super::{Line, stage::Stages};
use crate::{Finding, Rule, infra::Pins};

const HIDDEN: &str = "A variable decides which image this pulls, so no digest fixes it. Write the image out with its digest, or give the variable a default that has one.";

/// Checks the images that a Dockerfile starts from or copies files out of.
pub(super) struct Images {
    pins: Pins,
    /// The names of the arguments that have a default with a digest.
    fixed: Vec<Vec<u8>>,
}

impl Images {
    pub(super) fn new(lines: &[Line], pins: Pins) -> Self {
        let arguments = lines.iter().filter(|line| line.keyword() == b"ARG");
        let fixed = arguments.flat_map(Line::words).filter_map(|word| {
            let equal = memchr::memchr(b'=', word)?;
            has_digest(&word[equal..]).then(|| word[..equal].to_vec())
        });
        Self {
            pins,
            fixed: fixed.collect(),
        }
    }

    pub(super) fn check(&self, line: &Line, stages: &Stages, findings: &mut Vec<Finding>) {
        let image = match line.keyword() {
            b"FROM" => line.arguments().next(),
            b"COPY" => line.flags().find_map(|flag| flag.strip_prefix(b"--from=")),
            b"RUN" => {
                for flag in line.flags() {
                    if let Some(options) = flag.strip_prefix(b"--mount=") {
                        let options = options.split(|&byte| byte == b',');
                        let mut images = options.filter_map(|option| option.strip_prefix(b"from="));
                        self.check_image(line, images.next_back(), stages, findings);
                    }
                }
                None
            }
            _ => None,
        };
        self.check_image(line, image, stages, findings);
    }

    fn check_image(
        &self,
        line: &Line,
        image: Option<&[u8]>,
        stages: &Stages,
        findings: &mut Vec<Finding>,
    ) {
        let Some(image) = image.filter(|image| !image.is_empty()) else {
            return;
        };
        if stages.contain(image) {
            return;
        }
        if line.keyword() != b"FROM"
            && let Some(message) = stages.explain_missing(image)
        {
            findings.push(line.report(Rule::UndefinedName, image, message));
        } else if self.pins.by_hash && self.hides(image, stages) {
            findings.push(line.report(Rule::UnpinnedVersion, image, HIDDEN));
        } else {
            self.pins.check_image(image, line.locate(image), findings);
        }
    }

    /// Whether a variable in the name of an image can lead to any build of it. It can also choose
    /// between the stages above, as in `FROM tool-${TARGETARCH}`, or have a default with a digest.
    fn hides(&self, image: &[u8], stages: &Stages) -> bool {
        let Some(at) = memchr::memchr(b'$', image) else {
            return false;
        };
        let (before, variable) = image.split_at(at);
        let name = variable[1..].strip_prefix(b"{").unwrap_or(&variable[1..]);
        let is_part = |byte: &&u8| byte.is_ascii_alphanumeric() || **byte == b'_';
        let name = &name[..name.iter().take_while(is_part).count()];
        !stages.have_one_that_starts_with(before)
            && !has_digest(image)
            && !self.fixed.iter().any(|fixed| fixed == name)
    }
}

fn has_digest(text: &[u8]) -> bool {
    memmem::find(text, b"@sha256:").is_some()
}
