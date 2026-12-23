use xfmt_format::go::Id;

/// Give up on a function that has more names than this at one place, as each search goes through
/// all of them.
const MOST_NAMES: usize = 256;

/// What is known about the type of a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Type {
    Unknown,
    /// The source names it here.
    Written(Id),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Variable {
    pub(super) of: Type,
    /// Whether more than the lines that name it can read it, because a function captures it or
    /// something holds its address.
    pub(super) is_shared: bool,
    function: u32,
}

/// The variables of a function, and the names that they have at one place.
#[derive(Default)]
pub(super) struct Scopes<'a> {
    pub(super) variables: Vec<Variable>,
    /// The names, from the outermost scope to the innermost, with their variables.
    names: Vec<(&'a str, u32)>,
    /// The start of each name as a number, which is quick to compare.
    keys: Vec<u64>,
    /// The bits of the names so far. Most names in the code are of something else, and this tells
    /// so at once.
    bits: u128,
    /// Where the innermost scope starts in the names.
    start: usize,
    /// The function that holds the current place.
    function: u32,
    functions: u32,
    pub(super) has_too_many: bool,
}

impl<'a> Scopes<'a> {
    pub(super) fn clear(&mut self) {
        self.variables.clear();
        self.names.clear();
        self.keys.clear();
        self.bits = 0;
        self.start = 0;
        self.function = 0;
        self.functions = 0;
        self.has_too_many = false;
    }

    /// Goes into a new function, and returns the one around it.
    pub(super) fn enter_function(&mut self) -> u32 {
        self.functions += 1;
        std::mem::replace(&mut self.function, self.functions)
    }

    pub(super) fn return_to(&mut self, function: u32) {
        self.function = function;
    }

    /// Opens a scope, and returns the start of the one around it.
    pub(super) fn open(&mut self) -> usize {
        std::mem::replace(&mut self.start, self.names.len())
    }

    pub(super) fn close(&mut self, outer: usize) {
        self.names.truncate(self.start);
        self.keys.truncate(self.start);
        self.start = outer;
    }

    pub(super) fn declare(&mut self, name: &'a str, of: Type) -> u32 {
        let variable = u32::try_from(self.variables.len()).unwrap_or(u32::MAX);
        self.variables.push(Variable {
            of,
            is_shared: name == "_",
            function: self.function,
        });
        if self.names.len() == MOST_NAMES {
            self.has_too_many = true;
        } else if name != "_" {
            self.names.push((name, variable));
            self.keys.push(key(name));
            self.bits |= bit(name);
        }
        variable
    }

    /// Declares something that isn't a variable, so that its name stands for nothing else.
    pub(super) fn cover(&mut self, name: &'a str) {
        let covered = self.declare(name, Type::Unknown);
        self.share(covered);
    }

    fn position(&self, name: &str) -> Option<usize> {
        if self.bits & bit(name) == 0 {
            return None;
        }
        let wanted = key(name);
        let keys = self.keys.iter().enumerate().rev();
        let mut found = keys.filter(|&(_, &key)| key == wanted);
        found
            .find(|&(at, _)| self.names[at].0 == name)
            .map(|(at, _)| at)
    }

    /// Whether `:=` gives a variable another value instead of declaring a new one.
    pub(super) fn is_declared_here(&self, name: &str) -> bool {
        self.position(name).is_some_and(|at| at >= self.start)
    }

    /// Finds a variable that the current place reads or sets.
    pub(super) fn find(&mut self, name: &str) -> Option<u32> {
        let (_, variable) = self.names[self.position(name)?];
        let found = &mut self.variables[variable as usize];
        found.is_shared |= found.function != self.function;
        Some(variable)
    }

    pub(super) fn share(&mut self, variable: u32) {
        self.variables[variable as usize].is_shared = true;
    }
}

fn key(name: &str) -> u64 {
    let bytes = name.as_bytes();
    bytes.first_chunk().map_or_else(
        || {
            bytes
                .iter()
                .fold(0, |key, &byte| key << 8 | u64::from(byte))
        },
        |start| u64::from_be_bytes(*start),
    )
}

/// A bit for a name, which others can share.
pub(super) fn bit(name: &str) -> u128 {
    match name.as_bytes() {
        [] | [b'_'] => 0,
        [first, .., last] => {
            1 << ((usize::from(*first) * 5 + usize::from(*last) * 11 + name.len() * 17) % 128)
        }
        [only] => 1 << (only % 128),
    }
}
