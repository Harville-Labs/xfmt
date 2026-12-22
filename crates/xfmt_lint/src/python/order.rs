use std::cmp::{Ordering, Reverse};

use crate::natural::{Zeros, compare};

/// The groups of imports, in the order that they are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Section {
    Future,
    Standard,
    ThirdParty,
    FirstParty,
    Local,
}

/// Something a statement imports, such as `b as c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Name<'a> {
    pub(super) name: &'a str,
    pub(super) alias: Option<&'a str>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Case {
    Constant,
    Class,
    Variable,
}

impl Name<'_> {
    fn case(&self) -> Case {
        let has = |test: fn(char) -> bool| self.name.chars().any(test);
        if self.name.len() > 1 && has(char::is_uppercase) && !has(char::is_lowercase) {
            Case::Constant
        } else if self.name.starts_with(char::is_uppercase) {
            Case::Class
        } else {
            Case::Variable
        }
    }
}

impl Ord for Name<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.case()
            .cmp(&other.case())
            .then_with(|| natural(self.name, other.name))
            .then_with(|| optional(self.alias, other.alias))
    }
}

impl PartialOrd for Name<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// What a statement is sorted by. `import a` has no names and `from a import b` has at least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Key<'a> {
    pub(super) section: Section,
    /// The dots before the module.
    pub(super) level: usize,
    pub(super) module: &'a str,
    pub(super) alias: Option<&'a str>,
    pub(super) first_name: Option<Name<'a>>,
}

impl Key<'_> {
    /// Whether two statements import from the same module, so that they can become one.
    pub(super) fn shares_module(&self, other: &Self) -> bool {
        let is_plain = |key: &Self| key.first_name.is_some_and(|name| name.alias.is_none());
        is_plain(self)
            && is_plain(other)
            && (self.level, self.module) == (other.level, other.module)
    }
}

impl Ord for Key<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        let is_from = |key: &Self| key.first_name.is_some();
        self.section
            .cmp(&other.section)
            .then_with(|| is_from(self).cmp(&is_from(other)))
            .then_with(|| Reverse(self.level).cmp(&Reverse(other.level)))
            .then_with(|| natural(self.module, other.module))
            .then_with(|| self.first_name.cmp(&other.first_name))
            .then_with(|| optional(self.alias, other.alias))
    }
}

impl PartialOrd for Key<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn natural(left: &str, right: &str) -> Ordering {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let lower = |byte: u8| byte.to_ascii_lowercase();
    compare(left, right, Zeros::First, lower)
        .then_with(|| compare(left, right, Zeros::First, |byte| byte))
}

fn optional(left: Option<&str>, right: Option<&str>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => {
            compare(left.as_bytes(), right.as_bytes(), Zeros::First, |byte| byte)
        }
        (left, right) => left.is_some().cmp(&right.is_some()),
    }
}
