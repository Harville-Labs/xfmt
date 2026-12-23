//! The checks that a repository writes for itself.

mod module;
mod pattern;
mod quoted;
mod search;

use std::{ops::Range, path::Path};

use xfmt_syntax::{Dialect, Grammar, Scanner, Span, Syntax, for_path, script};

use self::{module::Module, pattern::Pattern, search::Text};
use crate::{Linter, Summary, infra, token::Tokens};

/// Languages whose imports a check can read.
const WITH_IMPORTS: &[&str] = &["Python", "TypeScript", "Go", "Svelte", "Vue"];

/// What a check looks for in the languages that it is for.
#[derive(Debug)]
pub struct Forbidden(Vec<(&'static Syntax, Kind)>);

#[derive(Debug)]
enum Kind {
    Code(Vec<Pattern>),
    Modules(Vec<Module>),
}

impl Forbidden {
    /// Reads code patterns for some languages, or says what is wrong with one of them.
    pub fn code(
        linter: &mut Linter,
        patterns: &[&str],
        languages: &[&'static Syntax],
    ) -> Result<Self, String> {
        let mut kinds = Vec::new();
        for &language in languages {
            for &syntax in parts_of(language).iter() {
                let scanner = Scanner::new(syntax);
                let patterns = patterns.iter().map(|text| {
                    let pattern = Pattern::read(text, syntax, &scanner, &mut linter.tokens);
                    pattern.map_err(|problem| format!("`{text}` {problem}."))
                });
                kinds.push((syntax, Kind::Code(patterns.collect::<Result<_, _>>()?)));
            }
        }
        Ok(Self(kinds))
    }

    /// Reads the names of modules for some languages, or says what is wrong with one of them.
    pub fn modules(modules: &[&str], languages: &[&'static Syntax]) -> Result<Self, String> {
        let kinds = languages.iter().map(|&language| {
            if !WITH_IMPORTS.contains(&language.name) {
                return Err(format!(
                    "`forbid-import` reads the imports of Python, TypeScript, JavaScript, Svelte, \
                     Vue and Go. For {}, write the import as a pattern in `forbid`.",
                    language.name
                ));
            }
            let modules = modules.iter().map(|text| {
                let module = Module::read(text, language.name == "Python");
                module.map_err(|problem| format!("`{text}` {problem}."))
            });
            Ok((language, Kind::Modules(modules.collect::<Result<_, _>>()?)))
        });
        kinds.collect::<Result<_, _>>().map(Self)
    }

    /// Whether the check is about files in a language.
    pub fn reads(&self, syntax: &Syntax) -> bool {
        let is_component = matches!(syntax.grammar, Grammar::Component(_));
        self.of(syntax).is_some()
            || (is_component && markup().is_some_and(|markup| self.of(markup).is_some()))
    }

    fn of(&self, syntax: &Syntax) -> Option<&Kind> {
        let mut kinds = self.0.iter();
        let kind = kinds.find(|(own, _)| own.name == syntax.name && own.grammar == syntax.grammar);
        kind.map(|(_, kind)| kind)
    }
}

/// The languages that the code in a file is written in.
fn parts_of(language: &'static Syntax) -> Vec<&'static Syntax> {
    if !matches!(language.grammar, Grammar::Component(_)) {
        return vec![language];
    }
    let dialects = [Dialect::TypeScript, Dialect::Tsx, Dialect::JavaScript];
    dialects.into_iter().map(script).chain(markup()).collect()
}

fn markup() -> Option<&'static Syntax> {
    for_path(Path::new("a.html")).map(|(_, syntax)| syntax)
}

/// A text to check, and where it is in the repository.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub path: &'a Path,
    pub syntax: &'a Syntax,
    pub source: &'a [u8],
    pub spans: &'a [Span],
    /// What the linter knows about the text, if it summed it up.
    pub summary: Option<&'a Summary>,
}

impl Place<'_> {
    fn names(&self) -> Option<&[u32]> {
        self.summary.map(|summary| summary.mentions.as_slice())
    }
}

fn can_match(patterns: &[Pattern], source: &[u8], names: Option<&[u32]>) -> bool {
    let mut patterns = patterns.iter();
    patterns.any(|pattern| pattern.can_be_in(source, names))
}

impl Linter {
    /// Hands over which of the checks a text breaks, and at which offsets.
    pub fn find_forbidden(
        &mut self,
        place: Place,
        checks: &[&Forbidden],
        mut found: impl FnMut(usize, usize),
    ) {
        let Grammar::Component(framework) = place.syntax.grammar else {
            self.find_code(place, checks, &mut found);
            self.find_imports(place, checks, &mut found);
            return;
        };
        let names = place.names();
        let mut kinds = checks.iter().flat_map(|check| &check.0);
        let can_match = kinds.any(|(_, kind)| match kind {
            Kind::Code(patterns) => can_match(patterns, place.source, names),
            Kind::Modules(_) => false,
        });
        self.find_imports(place, checks, &mut found);
        if !can_match {
            return;
        }
        let scripts = self.each_script(framework, place.source, |linter, start, embedded| {
            let script = Place {
                path: place.path,
                syntax: embedded.syntax,
                source: embedded.code,
                spans: embedded.spans,
                summary: None,
            };
            linter.find_code(script, checks, &mut |check, at| found(check, start + at));
        });
        self.find_in_markup(place, &scripts.unwrap_or_default(), checks, &mut found);
    }

    /// Whether an example breaks a check.
    pub fn breaks(
        &mut self,
        path: &Path,
        syntax: &'static Syntax,
        example: &str,
        check: &Forbidden,
    ) -> bool {
        let is_component = matches!(syntax.grammar, Grammar::Component(_));
        let script = format!("<script lang=\"ts\">\n{example}\n</script>\n");
        let texts = std::iter::once(example).chain(is_component.then_some(&*script));
        let scanner = Scanner::new(syntax);
        let mut is_broken = false;
        for text in texts {
            let mut spans = Vec::new();
            scanner.scan(text.as_bytes(), |span| spans.push(span));
            let place = Place {
                path,
                syntax,
                source: text.as_bytes(),
                spans: &spans,
                summary: None,
            };
            self.find_forbidden(place, &[check], |_, _| is_broken = true);
        }
        is_broken
    }

    fn find_code(
        &mut self,
        place: Place,
        checks: &[&Forbidden],
        found: &mut impl FnMut(usize, usize),
    ) {
        let Place {
            path,
            syntax,
            source,
            spans,
            ..
        } = place;
        let names = place.names();
        let kinds = checks.iter().enumerate();
        let kinds = kinds.filter_map(|(index, check)| Some((index, check.of(syntax)?)));
        let patterns = kinds.flat_map(|(index, kind)| {
            let patterns = match kind {
                Kind::Code(patterns) => patterns.as_slice(),
                Kind::Modules(_) => &[],
            };
            patterns.iter().map(move |pattern| (index, pattern))
        });
        let mut patterns = patterns
            .filter(|(_, pattern)| pattern.can_be_in(source, names))
            .peekable();
        if patterns.peek().is_none() {
            return;
        }
        if syntax.name == "YAML" && infra::is_workflow(path) {
            let mut spans = spans.to_vec();
            infra::script_comments(source, &mut self.shell, &mut spans);
            self.tokens.read(syntax, source, &spans);
        } else {
            self.tokens.read(syntax, source, spans);
        }
        let Tokens { list, interner, .. } = &mut self.tokens;
        let text = Text::new(syntax, source, list);
        for (index, pattern) in patterns {
            let first = pattern.first_name().map(|name| interner.intern(name));
            text.find(pattern, first, |at| found(index, at));
        }
    }

    fn find_in_markup(
        &mut self,
        place: Place,
        scripts: &[Range<usize>],
        checks: &[&Forbidden],
        found: &mut impl FnMut(usize, usize),
    ) {
        let Some(syntax) = markup() else {
            return;
        };
        let scanner = Scanner::new(syntax);
        let starts = std::iter::once(0).chain(scripts.iter().map(|script| script.end));
        let ends = scripts.iter().map(|script| script.start);
        for (start, end) in starts.zip(ends.chain([place.source.len()])) {
            let source = &place.source[start..end];
            let mut spans = Vec::new();
            scanner.scan(source, |span| spans.push(span));
            let markup = Place {
                path: place.path,
                syntax,
                source,
                spans: &spans,
                summary: None,
            };
            self.find_code(markup, checks, &mut |check, at| found(check, start + at));
        }
    }

    fn find_imports(
        &mut self,
        place: Place,
        checks: &[&Forbidden],
        found: &mut impl FnMut(usize, usize),
    ) {
        let Place {
            path,
            syntax,
            source,
            spans,
            summary,
        } = place;
        let checks = checks.iter().enumerate();
        let mut lists = checks
            .filter_map(|(index, check)| match check.of(syntax)? {
                Kind::Modules(modules) => Some((index, modules.as_slice())),
                Kind::Code(_) => None,
            })
            .peekable();
        if lists.peek().is_none() {
            return;
        }
        if syntax.name == "Go" {
            let mut lists = lists
                .filter(|(_, modules)| modules.iter().any(|module| module.can_be_in(source)))
                .peekable();
            if lists.peek().is_some() {
                self.tokens.read(syntax, source, spans);
            }
            for (index, modules) in lists {
                module::find_in_go(modules, source, &self.tokens.list, |at| found(index, at));
            }
            return;
        }
        let own = if summary.is_none() {
            self.read(path, syntax, source, spans);
            self.take_summary()
        } else {
            None
        };
        let Some(summary) = summary.or(own.as_ref()) else {
            return;
        };
        for (index, modules) in lists {
            let imports = module::Imports {
                path,
                source,
                links: &summary.links,
                is_python: syntax.name == "Python",
            };
            imports.find(modules, |at| found(index, at));
        }
    }
}
