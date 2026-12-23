use xfmt_format::go::{At, Id, Node};

use super::{Call, Check, paths::Paths, scopes::Type};
use crate::{
    Finding, Rule,
    summary::{Dropped, Holder, name_hash},
};

const PURE: &str = "This only returns a new value, and nothing takes it, so the line does nothing. Assign the result, or delete the line.";

/// Functions that do nothing but return a value.
const RETURNS_ONLY: &[(&str, &[&str])] = &[
    ("errors", &["Is", "Join", "New", "Unwrap"]),
    (
        "fmt",
        &[
            "Append", "Appendf", "Appendln", "Errorf", "Sprint", "Sprintf", "Sprintln",
        ],
    ),
    ("maps", &["All", "Clone", "Keys", "Values"]),
    (
        "slices",
        &[
            "All", "Clip", "Clone", "Compact", "Concat", "Contains", "Delete", "Equal", "Grow",
            "Index", "Insert", "Max", "Min", "Repeat", "Replace", "Sorted", "Values",
        ],
    ),
];

/// Functions of `strings` and `bytes` that call a function or return something to work with.
const MAY_ACT: &[&str] = &[
    "Map",
    "NewBuffer",
    "NewBufferString",
    "NewReader",
    "NewReplacer",
];

fn returns_only(call: &Call) -> bool {
    if matches!(call.package, "strings" | "bytes") {
        return !MAY_ACT.contains(&call.name) && !call.name.contains("Func");
    }
    let mut packages = RETURNS_ONLY.iter();
    packages.any(|(package, names)| *package == call.package && names.contains(&call.name))
}

/// Whether the error of a function with this name hardly ever matters, as for `Close` and `Printf`.
pub(super) fn is_often_dropped(name: &str) -> bool {
    let printer = name.trim_end_matches("ln").trim_end_matches('f');
    name.eq_ignore_ascii_case("close") || printer.ends_with("Print") || printer.ends_with("print")
}

pub(super) fn is_exported(name: &str) -> bool {
    name.starts_with(|first: char| first.is_uppercase())
}

/// Whether a package is from the standard library, going by a short path such as `fmt`.
pub(super) fn is_standard(package: &str) -> bool {
    !package.contains(['/', '.'])
}

impl Check<'_> {
    pub(super) fn check_dropped_result(&mut self, value: Id, call: &Call) {
        if returns_only(call) {
            self.report(Rule::UselessExpression, value, PURE);
        }
    }

    pub(super) fn report_unread(&mut self, at: At) {
        let name = self.text(at);
        let message = format!(
            "Nothing reads this value of `{name}`, because it is replaced or the function ends first. Use it, and check it if it is an error, or delete the assignment."
        );
        let start = self.file.tokens()[at.index()].start as usize;
        self.findings
            .push(Finding::new(Rule::UnreadAssignment, start, message));
    }
}

impl<'a> Paths<'a> {
    /// Notes a call whose result nothing takes. It leaves out an exported method of a value whose
    /// type isn't clear, because it can be from anywhere.
    pub(super) fn note_dropped(&mut self, value: Id, is_waiting: bool) {
        if self.dropped.is_none() || self.scopes.has_too_many {
            return;
        }
        let Some((on, name)) = self.callee(value) else {
            return;
        };
        if is_often_dropped(name) || (is_exported(name) && on == Holder::Unknown) {
            return;
        }
        let start = self.file.tokens()[self.tree().first(value).index()].start;
        let found = Dropped {
            spot: self.spots.locate(start as usize),
            on,
            name: name_hash(name.as_bytes()),
            is_waiting,
        };
        self.dropped.get_or_insert_default().push(found);
    }

    /// Where the function or method that a value calls is declared, and its name.
    fn callee(&mut self, value: Id) -> Option<(Holder, &'a str)> {
        let Node::Call { function, .. } = self.tree().node(self.tree().bare(value)) else {
            return None;
        };
        let function = self.without_generics(function);
        if let Some(name) = self.name(function) {
            let is_function = self.scopes.find(name).is_none();
            return is_function.then_some((Holder::Package, name));
        }
        let Node::Selector { target, name } = self.tree().node(function) else {
            return None;
        };
        let name = self.text(name);
        let Some(target) = self.name(self.tree().bare(target)) else {
            return Some((Holder::Unknown, name));
        };
        if let Some(variable) = self.scopes.find(target) {
            return match self.scopes.variables[variable as usize].of {
                Type::Unknown => Some((Holder::Unknown, name)),
                Type::Written(of) => Some((self.holder_of(of)?, name)),
            };
        }
        match self.names.package(target) {
            Some(path) if is_standard(path) => None,
            Some(path) => Some((Holder::Import(hash(path)), name)),
            None => Some((Holder::Unknown, name)),
        }
    }

    /// The type that has the methods of a value, or `None` if it isn't one with a name.
    fn holder_of(&mut self, of: Id) -> Option<Holder> {
        let mut of = self.tree().bare(of);
        if let Node::Star(inner) = self.tree().node(of) {
            of = inner;
        }
        of = self.without_generics(of);
        if let Some(name) = self.name(of) {
            let is_type = self.scopes.find(name).is_none();
            return is_type.then(|| Holder::Type(hash(name)));
        }
        let Node::Selector { target, name } = self.tree().node(of) else {
            return None;
        };
        let package = self.names.package(self.name(target)?)?;
        (!is_standard(package)).then(|| Holder::ImportedType(hash(package), hash(self.text(name))))
    }

    /// The function or type in `a[T]`.
    fn without_generics(&self, id: Id) -> Id {
        let id = self.tree().bare(id);
        match self.tree().node(id) {
            Node::Index { target, .. } => target,
            _ => id,
        }
    }
}

fn hash(text: &str) -> u32 {
    name_hash(text.as_bytes())
}
