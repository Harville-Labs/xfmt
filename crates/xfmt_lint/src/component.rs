use std::{
    collections::HashSet,
    hash::{BuildHasherDefault, Hasher},
    ops::Range,
    path::Path,
};

use xfmt_syntax::{ComponentReader, Dialect, Framework, Scanner, Span, Syntax, script};

use crate::{Finding, Linter, Rule, security::check_raw_tags};

/// Reads the scripts of a component, reusing its buffers between files.
#[derive(Default)]
pub(crate) struct Scripts {
    readers: Vec<(Framework, ComponentReader)>,
    scanners: Vec<(Dialect, Scanner)>,
    spans: Vec<Span>,
}

/// Everything in a component except the script that is being read.
pub(crate) struct Surroundings<'a> {
    framework: Framework,
    pub(crate) before: &'a [u8],
    after: &'a [u8],
    has_external_markup: bool,
}

/// A script and what is around it.
pub(crate) struct Embedded<'a> {
    pub(crate) syntax: &'static Syntax,
    pub(crate) code: &'a [u8],
    pub(crate) spans: &'a [Span],
    surroundings: &'a Surroundings<'a>,
}

impl Linter {
    pub(crate) fn scripts(
        &mut self,
        path: &Path,
        framework: Framework,
        source: &[u8],
        findings: &mut Vec<Finding>,
    ) {
        if let Some(most) = self.limits.component_lines {
            let lines = memchr::memchr_iter(b'\n', source).count();
            if lines > most {
                let message = format!(
                    "{lines} lines, over the limit of {most} for a component. Move parts of it into components of their own."
                );
                findings.push(Finding::new(Rule::FileLength, 0, message));
            }
        }
        let scripts = self.each_script(framework, source, |linter, start, script| {
            let first = findings.len();
            let Embedded {
                syntax,
                code,
                spans,
                surroundings,
            } = script;
            linter.code(path, syntax, code, spans, Some(surroundings), findings);
            for finding in &mut findings[first..] {
                finding.offset += start;
                if let Some(fix) = &mut finding.fix {
                    fix.shift(start);
                }
            }
        });
        if framework == Framework::Svelte
            && let Some(scripts) = scripts
        {
            check_raw_tags(path, source, &scripts, findings);
        }
    }

    /// Reads the scripts of a component only to sum it up.
    pub(crate) fn read_scripts(&mut self, path: &Path, framework: Framework, source: &[u8]) {
        self.each_script(framework, source, |linter, _, script| {
            linter.tokens.read(script.syntax, script.code, script.spans);
            linter.summarize(path, script.syntax, script.code, Some(script.surroundings));
        });
    }

    /// Hands over each script with where it starts, and returns where they are, or `None` if the
    /// component can't be read.
    pub(crate) fn each_script(
        &mut self,
        framework: Framework,
        source: &[u8],
        mut visit: impl FnMut(&mut Self, usize, &Embedded),
    ) -> Option<Vec<Range<usize>>> {
        let reader = cached(&mut self.scripts.readers, framework, ComponentReader::new);
        let component = reader.read(source).ok()?;
        let mut scripts = Vec::new();
        for embedded in component.scripts {
            scripts.push(embedded.start..embedded.end);
            let code = &source[embedded.start..embedded.end];
            let syntax = script(embedded.dialect);
            let mut spans = std::mem::take(&mut self.scripts.spans);
            spans.clear();
            cached(&mut self.scripts.scanners, embedded.dialect, |_| {
                Scanner::new(syntax)
            })
            .scan(code, |span| spans.push(span));
            let surroundings = Surroundings {
                framework,
                before: &source[..embedded.start],
                after: &source[embedded.end..],
                has_external_markup: component.has_external_markup,
            };
            let script = Embedded {
                syntax,
                code,
                spans: &spans,
                surroundings: &surroundings,
            };
            visit(self, embedded.start, &script);
            self.scripts.spans = spans;
        }
        self.sum_up_markup(source, &scripts);
        Some(scripts)
    }
}

fn cached<K: Copy + PartialEq, V>(
    entries: &mut Vec<(K, V)>,
    key: K,
    create: impl FnOnce(K) -> V,
) -> &V {
    let index = entries
        .iter()
        .position(|(existing, _)| *existing == key)
        .unwrap_or_else(|| {
            entries.push((key, create(key)));
            entries.len() - 1
        });
    &entries[index].1
}

/// The names that a component uses outside a script. It only answers whether a name may be used:
/// names that a framework treats as equal, such as `MyButton` and `my-button`, count as one.
#[derive(Default)]
pub(crate) struct Mentions {
    names: HashSet<u64, BuildHasherDefault<Hashed>>,
    ignores_case: bool,
    has_unknown: bool,
}

impl Mentions {
    pub(crate) fn clear(&mut self) {
        self.names.clear();
    }

    pub(crate) fn read(&mut self, surroundings: &Surroundings) {
        self.has_unknown = surroundings.has_external_markup;
        self.ignores_case = surroundings.framework == Framework::Vue;
        for text in [surroundings.before, surroundings.after] {
            let is_name = |byte: &u8| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'-') || *byte >= 0x80
            };
            for name in text.split(|byte| !is_name(byte)) {
                if !name.is_empty() {
                    self.add(name);
                }
            }
        }
    }

    pub(crate) fn add(&mut self, name: &[u8]) {
        for part in name.split(|&byte| byte == b'-') {
            let part = self.hash(part);
            self.names.insert(part);
        }
        let whole = self.hash(name);
        self.names.insert(whole);
    }

    pub(crate) fn contains(&self, name: &[u8]) -> bool {
        self.has_unknown || self.names.contains(&self.hash(name))
    }

    /// Hashes a name without the `-` that joins words and the `$` that reads a store.
    fn hash(&self, name: &[u8]) -> u64 {
        let kept = name.iter().filter(|byte| !matches!(byte, b'-' | b'$'));
        kept.fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            let byte = if self.ignores_case {
                byte.to_ascii_lowercase()
            } else {
                *byte
            };
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
        })
    }
}

/// Passes on a number that is a hash already.
#[derive(Default)]
struct Hashed(u64);

impl Hasher for Hashed {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(byte);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}
