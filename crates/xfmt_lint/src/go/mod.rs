//! Checks Go files with the tree that the formatter reads.

mod built;
mod calls;
mod conditions;
mod errors;
mod flow;
mod formats;
mod locks;
mod names;
mod security;
mod sizes;
mod tests;

use std::path::Path;

use memchr::memmem;
use xfmt_format::go::{At, File, Id, Kind, List, Node};

use self::names::Names;
use crate::{Finding, Limits, Message, Rule, interner::WordMap, place::Place};

#[derive(Default)]
pub(crate) struct Go {
    file: File,
    waiting: Vec<Step>,
    children: Vec<Id>,
}

/// A node to look at, with where it is.
#[derive(Clone, Copy)]
struct Step {
    id: Id,
    /// Whether a loop in the same function runs this again and again.
    in_loop: bool,
    /// Whether the function around this returns an error.
    returns_error: bool,
}

/// What the text of the whole file says, read once.
struct Traits {
    /// It has a build constraint, so it may be the half for other systems.
    is_for_some_systems: bool,
    /// It is a program that a person runs by hand, such as a generator.
    is_script: bool,
    /// It limits its requests with a context.
    limits_requests: bool,
    /// It checks certificates with its own function.
    checks_certificates: bool,
}

struct Check<'a> {
    source: &'a str,
    file: &'a File,
    names: Names<'a>,
    place: Place,
    is_test_file: bool,
    traits: Traits,
    /// The function that holds the current node.
    function: &'a str,
    /// What each name in the current function was last set to.
    values: WordMap<'a, Id>,
    findings: &'a mut Vec<Finding>,
}

impl Go {
    pub(crate) fn check(
        &mut self,
        path: &Path,
        source: &[u8],
        read: Option<&File>,
        limits: Limits,
        findings: &mut Vec<Finding>,
    ) {
        let Ok(source) = std::str::from_utf8(source) else {
            return;
        };
        if read.is_none() && self.file.read(source).is_err() {
            return;
        }
        let file = read.unwrap_or(&self.file);
        let has = |text: &str| memmem::find(source.as_bytes(), text.as_bytes()).is_some();
        let is_for_some_systems = has("//go:build");
        let mut place = Place::of(path);
        place.holds_test_code |= is_test_helper(path);
        let mut check = Check {
            source,
            file,
            names: Names::read(source, file),
            place,
            is_test_file: is_test_file(path),
            traits: Traits {
                is_for_some_systems,
                is_script: is_for_some_systems && has("//go:build ignore"),
                limits_requests: has("WithContext("),
                checks_certificates: has("VerifyPeerCertificate") || has("VerifyConnection"),
            },
            function: "",
            values: WordMap::default(),
            findings,
        };
        for &declaration in file.tree.items(file.tree.declarations) {
            check.enter(declaration, limits);
            self.waiting.push(Step {
                id: declaration,
                in_loop: false,
                returns_error: false,
            });
            while let Some(step) = self.waiting.pop() {
                check.node(step);
                self.children.clear();
                file.tree.children(step.id, &mut self.children);
                let inner = check.inside(step);
                let children = self.children.iter().rev();
                self.waiting
                    .extend(children.map(|&id| Step { id, ..inner }));
            }
        }
    }
}

/// Whether `go test` runs this file, which it doesn't below `testdata`.
fn is_test_file(path: &Path) -> bool {
    let is_data = || path.components().any(|part| part.as_os_str() == "testdata");
    path.to_str().is_some_and(|path| path.ends_with("_test.go")) && !is_data()
}

/// Whether this is in a package such as `httptest`, which by custom helps other packages' tests.
fn is_test_helper(path: &Path) -> bool {
    let folder = path.parent().and_then(Path::file_name);
    folder.is_some_and(|name| name.to_string_lossy().ends_with("test"))
}

impl<'a> Check<'a> {
    fn enter(&mut self, declaration: Id, limits: Limits) {
        self.function = "";
        self.values.clear();
        let Node::Method {
            name,
            receiver,
            signature,
            body,
        } = self.tree().node(declaration)
        else {
            return;
        };
        self.function = self.text(name);
        if let Some(body) = body {
            self.check_size(name, signature, body, limits);
            if self.is_test_file && receiver.is_none() {
                self.check_test(name, signature, body);
            }
        }
    }

    /// Where the parts of a node are.
    fn inside(&self, step: Step) -> Step {
        match self.tree().node(step.id) {
            Node::For { .. } | Node::Range { .. } => Step {
                in_loop: true,
                ..step
            },
            Node::Function { signature, .. } | Node::Method { signature, .. } => Step {
                in_loop: false,
                returns_error: self.names.returns_error(signature),
                ..step
            },
            _ => step,
        }
    }

    fn node(&mut self, step: Step) {
        let id = step.id;
        match self.tree().node(id) {
            Node::Name | Node::Literal | Node::Selector { .. } => {}
            Node::Call { .. } => {
                if let Some(call) = self.call(id) {
                    self.check_call(id, &call);
                    self.check_printing(id, &call);
                    self.check_commands(&call);
                    self.check_panic(step, &call);
                }
            }
            Node::Assign { left, right, .. } => {
                self.check_self_assignment(id, left, right);
                self.check_tls_field(id, left, right);
                self.note_values(left, right);
            }
            Node::Go(call) => self.check_wait_group(call),
            Node::Binary {
                left,
                operator,
                right,
                ..
            } => self.check_operands(id, left, operator, right),
            Node::If { .. } => self.check_if(id),
            Node::Block(list) => self.check_block(step, list),
            Node::Case { body, .. } | Node::Communication { body, .. } => {
                self.check_block(step, body);
            }
            Node::Switch { body, .. } => self.check_switch(body),
            Node::For { body, .. } => self.check_single_iteration(id, body),
            Node::Composite { .. } => self.check_literal(id),
            Node::Method {
                receiver,
                signature,
                ..
            } => self.check_copied_locks(receiver, signature),
            Node::Function { signature, .. } => self.check_copied_locks(None, signature),
            _ => {}
        }
    }

    fn note_values(&mut self, left: List, right: List) {
        if left.len() != right.len() {
            return;
        }
        for (&name, &value) in self.items(left).iter().zip(self.items(right)) {
            if let Some(name) = self.name(name) {
                self.values.insert(name, value);
            }
        }
    }

    fn tree(&self) -> &'a xfmt_format::go::Tree {
        &self.file.tree
    }

    fn items(&self, list: List) -> &'a [Id] {
        self.tree().items(list)
    }

    fn text(&self, at: At) -> &'a str {
        names::text(self.source, self.file, at)
    }

    fn kind(&self, at: At) -> Kind {
        self.file.tokens()[at.index()].kind
    }

    fn start(&self, id: Id) -> usize {
        self.file.tokens()[self.tree().first(id).index()].start as usize
    }

    /// Returns the source of a node.
    fn source_of(&self, id: Id) -> &'a str {
        let end = self.file.tokens()[self.tree().last(id).index()].end as usize;
        &self.source[self.start(id)..end]
    }

    /// Returns the text of a lone name.
    fn name(&self, id: Id) -> Option<&'a str> {
        (self.tree().node(id) == Node::Name).then(|| self.text(self.tree().first(id)))
    }

    /// Returns what a string says between its quotes.
    fn string(&self, id: Id) -> Option<&'a str> {
        let at = self.tree().first(id);
        let is_text = self.tree().node(id) == Node::Literal && self.kind(at) == Kind::Text;
        let text = self.text(at);
        is_text.then(|| &text[1..text.len() - 1])
    }

    /// Returns the path of the package and the name of the function in `os.Open(...)`, along with
    /// the arguments. The path is empty for a function or method that isn't from a package.
    fn call(&self, id: Id) -> Option<Call<'a>> {
        let Node::Call {
            function,
            arguments,
            ellipsis,
            ..
        } = self.tree().node(id)
        else {
            return None;
        };
        let mut function = self.tree().bare(function);
        if let Node::Index { target, .. } = self.tree().node(function) {
            function = target;
        }
        let (target, name) = match self.tree().node(function) {
            Node::Name => (None, self.tree().first(function)),
            Node::Selector { target, name } => (Some(target), name),
            _ => return None,
        };
        let package = target
            .and_then(|target| self.name(target))
            .and_then(|target| self.names.package(target));
        Some(Call {
            package: package.unwrap_or_default(),
            target,
            name: self.text(name),
            arguments: self.items(arguments),
            has_ellipsis: ellipsis.is_some(),
        })
    }

    /// Whether two parts of the file have the same tokens.
    fn is_same(&self, left: Id, right: Id) -> bool {
        let tokens = |id: Id| {
            let (first, last) = (self.tree().first(id).index(), self.tree().last(id).index());
            &self.file.tokens()[first..=last]
        };
        let (left, right) = (tokens(left), tokens(right));
        let text = |token: &xfmt_format::go::Token| {
            &self.source.as_bytes()[token.start as usize..token.end as usize]
        };
        left.len() == right.len()
            && left.iter().zip(right).all(|(left, right)| {
                left.kind == right.kind && (left.kind == Kind::Newline || text(left) == text(right))
            })
    }

    /// Whether running this twice could give two results, because it calls or receives something.
    fn has_effects(&self, id: Id) -> bool {
        let (first, last) = (self.tree().first(id).index(), self.tree().last(id).index());
        let tokens = &self.file.tokens()[first..=last];
        tokens
            .iter()
            .any(|token| matches!(token.kind, Kind::OpenParenthesis | Kind::Arrow))
    }

    fn report(&mut self, rule: Rule, id: Id, message: impl Into<Message>) {
        self.findings
            .push(Finding::new(rule, self.start(id), message));
    }
}

struct Call<'a> {
    package: &'a str,
    target: Option<Id>,
    name: &'a str,
    arguments: &'a [Id],
    has_ellipsis: bool,
}

impl Call<'_> {
    fn is(&self, package: &str, name: &str) -> bool {
        self.package == package && self.name == name
    }
}
