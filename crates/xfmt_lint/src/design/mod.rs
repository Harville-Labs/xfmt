//! Checks the classes of components against Tailwind and the project's design system.

mod look;
mod markup;
mod pieces;
mod shape;
mod sheet;
mod suggest;
mod table;
mod value;
mod vocabulary;
mod wrapper;

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use xfmt_syntax::Syntax;

use self::{
    look::Look,
    markup::{Import, Parts as FileParts, Site, Value, constants, imports},
    pieces::Lexer,
    value::{Mode, Name, Reader},
    vocabulary::Parts,
};
pub use self::{
    sheet::{FindFile, is_tailwind_entry},
    vocabulary::Vocabulary,
};
use crate::Rule;

/// The starts of classes that are also common words for something else, such as `tab-1`.
const COMMON_WORDS: &[&str] = &[
    "block",
    "content",
    "end",
    "filter",
    "flex",
    "from",
    "grid",
    "inline",
    "list",
    "object",
    "order",
    "row",
    "start",
    "tab",
    "table",
    "to",
    "transition",
];

/// A file with the classes that it may use.
pub struct Styled<'a> {
    pub syntax: &'static Syntax,
    pub source: &'a str,
    /// One for each Tailwind setup that the file can be part of.
    pub vocabularies: &'a [&'a Vocabulary],
    /// More classes that exist, where `*` stands for any ending.
    pub extra: &'a [String],
    /// Whether an import leads to the design system.
    pub is_design: &'a dyn Fn(&str) -> bool,
    /// Whether a name of a module is a component that hands its classes on to the design system.
    pub is_wrapper: &'a dyn Fn(&str, &str) -> bool,
}

/// Something wrong with a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misuse {
    pub rule: Rule,
    pub offset: usize,
    /// The class without its variants, or the start of it. It is fine if other code names it.
    pub class: String,
    pub message: String,
}

/// Finds the wrong classes of one file after the other.
#[derive(Default)]
pub struct ClassLinter {
    lexer: Lexer,
}

impl ClassLinter {
    pub fn check(&mut self, file: &Styled) -> Vec<Misuse> {
        let Some(parts) = FileParts::read(file.syntax, file.source, &mut self.lexer) else {
            return Vec::new();
        };
        let bytes = file.source.as_bytes();
        let scripts = parts.scripts.iter();
        let imports: Vec<_> = scripts
            .clone()
            .flat_map(|code| imports(file.source, code))
            .collect();
        let own = parts.styles.iter();
        let own = own.flat_map(|style| Vocabulary::declared_in(&bytes[style.clone()]));
        let mut check = Check {
            file,
            own: own.collect(),
            found: Vec::new(),
            seen: HashSet::new(),
        };
        let mut reader = Reader::new(bytes, &mut self.lexer);
        for code in scripts.clone() {
            reader.constants.extend(constants(bytes, code));
        }
        for site in &parts.sites {
            read_site(&mut reader, site);
            let restyles = || reader.names.iter().any(|name| check.changes_look(name));
            let component = design_component(site, &imports, file, restyles);
            for name in reader.names.drain(..) {
                check.name(&name, component);
            }
        }
        for code in scripts {
            reader.calls(code);
        }
        for name in reader.names.drain(..) {
            check.name(&name, None);
        }
        check.found.sort_by_key(|misuse| misuse.offset);
        check.found
    }
}

fn read_site(reader: &mut Reader, site: &Site) {
    let is_own = matches!(site.attribute, "class" | "className");
    let mode = if is_own { Mode::Keys } else { Mode::Values };
    match &site.value {
        Value::Name(range) => reader.names.push(Name {
            range: range.clone(),
            is_cut: false,
        }),
        Value::Text(range) => reader.plain(range.clone()),
        Value::Mixed(range) => reader.markup(range.clone(), mode),
        Value::Expression(range) => reader.expression(range.clone(), mode),
        Value::Code(code) => reader.code(code, mode),
    }
}

/// A component that decides about its own look.
#[derive(Debug, Clone, Copy)]
struct Component<'a> {
    element: &'a str,
    /// Whether it only hands its classes on to one of the design system.
    is_wrapper: bool,
}

/// Finds what an element of the design system is called there, or what hands its classes on to one.
fn design_component<'a>(
    site: &Site<'a>,
    imports: &[Import],
    file: &Styled,
    restyles: impl FnOnce() -> bool,
) -> Option<Component<'a>> {
    let element = site.element;
    let found = |is_wrapper| {
        Some(Component {
            element,
            is_wrapper,
        })
    };
    let mut imports = imports.iter().filter(|import| import.is_for(element));
    if imports.clone().any(|import| (file.is_design)(import.from)) {
        return found(false);
    }
    let first = imports.next()?;
    let is_wrapper = matches!(site.attribute, "class" | "className")
        && restyles()
        && (file.is_wrapper)(first.name_in(element), first.from);
    is_wrapper.then(|| found(true)).flatten()
}

struct Check<'a> {
    file: &'a Styled<'a>,
    /// The classes that the file's own styles declare.
    own: HashMap<String, Option<Look>>,
    found: Vec<Misuse>,
    seen: HashSet<(usize, Rule)>,
}

impl Check<'_> {
    fn name(&mut self, name: &Name, component: Option<Component>) {
        let class = &self.file.source[name.range.clone()];
        if name.is_cut {
            self.cut(&name.range, class, component);
            return;
        }
        let base = Parts::of(class).base;
        if self.is_extra(base) {
            return;
        }
        let known = self.known(class, base);
        if known.is_none() {
            self.unknown(&name.range, class, base);
        }
        if let (Some(Some(look)), Some(component)) = (known, component) {
            let owner = if component.is_wrapper {
                "which hands its classes on to the design system"
            } else {
                "which the design system decides"
            };
            let message = format!(
                "`{class}` changes the {} of `<{}>`, {owner}. Use one of its variants, or add one \
                 there.",
                look.name(),
                component.element
            );
            self.report(Rule::RestyledComponent, &name.range, base, message);
        }
    }

    fn changes_look(&self, name: &Name) -> bool {
        let class = &self.file.source[name.range.clone()];
        let base = Parts::of(class).base;
        !name.is_cut && !self.is_extra(base) && matches!(self.known(class, base), Some(Some(_)))
    }

    fn is_extra(&self, base: &str) -> bool {
        let mut extra = self.file.extra.iter();
        extra.any(|pattern| match pattern.strip_suffix('*') {
            Some(start) => base.starts_with(start),
            None => pattern == base,
        })
    }

    /// Finds what a class changes, or `None` if there is no such class.
    fn known(&self, class: &str, base: &str) -> Option<Option<Look>> {
        if let Some(look) = self.own.get(base) {
            return Some(*look);
        }
        let mut vocabularies = self.file.vocabularies.iter();
        let vocabulary = vocabularies.find(|vocabulary| vocabulary.knows(class))?;
        Some(vocabulary.look_of(class))
    }

    fn unknown(&mut self, range: &Range<usize>, class: &str, base: &str) {
        let vocabularies = self.file.vocabularies.iter();
        let mut guesses = vocabularies.filter_map(|vocabulary| vocabulary.suggest(class));
        let is_open = self.file.vocabularies.iter().any(|known| known.is_open);
        let guess = guesses.find(|guess| guess.is_slip || !is_open);
        let message = match guess {
            Some(guess) => format!(
                "Tailwind has no class `{class}`, so it does nothing. Did you mean `{}`?",
                guess.class
            ),
            None if is_open => return,
            None => format!(
                "Tailwind has no class `{class}`, and no style sheet here declares it, so it does \
                 nothing. Correct it, or remove it."
            ),
        };
        self.report(Rule::UnknownClass, range, base, message);
    }

    fn cut(&mut self, range: &Range<usize>, class: &str, component: Option<Component>) {
        let base = Parts::of(class).base;
        let root = base.trim_end_matches(['-', '[', '(', '/']);
        let vocabularies = self.file.vocabularies.iter();
        let is_class = |vocabulary: &&Vocabulary| vocabulary.starts_class(class);
        let is_part = component.is_some_and(|component| !component.is_wrapper);
        let is_ambiguous = !is_part && COMMON_WORDS.contains(&root);
        if is_ambiguous || self.is_extra(base) || !vocabularies.clone().all(is_class) {
            return;
        }
        let message = format!(
            "Tailwind only sees whole names in the source, and code puts this one together from \
             `{class}` and a value. Choose between whole names, such as \
             `isWide ? \"p-4\" : \"p-2\"`."
        );
        self.report(Rule::DynamicClass, range, base, message);
    }

    fn report(&mut self, rule: Rule, range: &Range<usize>, class: &str, message: String) {
        if self.seen.insert((range.start, rule)) {
            self.found.push(Misuse {
                rule,
                offset: range.start,
                class: class.to_owned(),
                message,
            });
        }
    }
}
