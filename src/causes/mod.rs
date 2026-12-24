//! Shows the errors of a type checker once for each cause that they share.

mod clues;
mod declarations;
mod shapes;
mod source;
mod suspects;
mod verdict;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

use xfmt_lint::Spot;

use self::{
    clues::Language,
    declarations::{Declaration, Proof},
};
use crate::places::Place;

/// Two errors are as quick to read as what a group says about them.
const SMALLEST: usize = 3;

/// Errors about the same declaration.
#[derive(Debug)]
pub(crate) struct Group {
    /// The name that they share.
    pub(crate) name: String,
    pub(crate) declared: Option<(PathBuf, Spot)>,
    /// Whether what the calls pass doesn't fit it.
    pub(crate) is_callee: bool,
    /// By file and line, because some checkers print them in a different order every time.
    pub(crate) errors: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Origin {
    /// The checker says where it is.
    Printed(PathBuf, Spot),
    /// The project has exactly one declaration of the name that fits.
    Declared {
        language: Language,
        owner: Option<String>,
        name: String,
        proof: Proof,
    },
    /// It isn't in the project, or only one file needs it.
    Named(Option<PathBuf>),
}

/// What the errors say about a name. If two causes explain as many errors, the first one counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Role {
    Missing,
    Returned,
    Called,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Cause {
    /// Which kind of error it is.
    code: String,
    /// What the errors have in common, in words.
    name: String,
    role: Role,
    origin: Origin,
}

/// Splits the errors into groups and the rest. Everything without proof of a shared cause is in the
/// rest, in its old order.
pub(crate) fn group(places: Vec<Place>, root: &Path) -> (Vec<Group>, Vec<Place>) {
    let mut sources = Sources::new(root);
    let mut found: HashMap<Cause, Vec<usize>> = HashMap::new();
    for (index, place) in places.iter().enumerate() {
        for cause in suspects::of(place, &mut sources) {
            found.entry(cause).or_default().push(index);
        }
    }
    found.retain(|_, errors| errors.len() >= SMALLEST);
    if found.is_empty() {
        return (Vec::new(), places);
    }
    let names = found.keys().filter_map(|cause| match &cause.origin {
        Origin::Declared { language, name, .. } => Some((*language, name.clone())),
        _ => None,
    });
    let declarations = declarations::find(root, &names.collect());
    let mut found: Vec<_> = found
        .into_iter()
        .filter_map(|(cause, errors)| {
            let files = errors.iter().map(|index| &*places[*index].path);
            let declared = declared(&cause, &declarations, files.collect(), &mut sources)?;
            Some((declared, cause, errors))
        })
        .collect();
    found.sort_by_key(|(_, cause, errors)| (usize::MAX - errors.len(), cause.role, errors[0]));

    let mut places: Vec<Option<Place>> = places.into_iter().map(Some).collect();
    let mut groups = Vec::new();
    for (declared, cause, mut errors) in found {
        errors.retain(|index| places[*index].is_some());
        let still = || errors.iter().filter_map(|index| places[*index].as_ref());
        if errors.len() < SMALLEST
            || cause.role == Role::Called && !verdict::is_against(still(), &cause, &mut sources)
        {
            continue;
        }
        for index in &errors {
            drop_notes(&mut places, *index);
        }
        let mut errors: Vec<Place> = errors
            .iter()
            .filter_map(|index| places[*index].take())
            .collect();
        errors.sort_by(|one, other| (&one.path, one.spot).cmp(&(&other.path, other.spot)));
        groups.push(Group {
            is_callee: cause.role == Role::Called,
            name: cause.name,
            declared,
            errors,
        });
    }
    (groups, places.into_iter().flatten().collect())
}

/// Takes out what mypy adds to an error in lines of their own.
fn drop_notes(places: &mut [Option<Place>], error: usize) {
    let Some(Some(place)) = places.get(error) else {
        return;
    };
    let (path, line) = (place.path.clone(), place.spot.line);
    for next in &mut places[error + 1..] {
        let is_note = |next: &Place| {
            next.path == path && next.spot.line == line && next.message.starts_with("note: ")
        };
        if !next.as_ref().is_some_and(is_note) {
            return;
        }
        *next = None;
    }
}

/// Returns where the cause is declared, if it is, or nothing if that isn't certain.
fn declared(
    cause: &Cause,
    declarations: &[Declaration],
    files: BTreeSet<&Path>,
    sources: &mut Sources,
) -> Option<Option<(PathBuf, Spot)>> {
    match &cause.origin {
        Origin::Named(_) => Some(None),
        Origin::Printed(path, spot) => Some(Some((path.clone(), *spot))),
        Origin::Declared {
            language,
            owner,
            name,
            proof,
        } => {
            let mut fitting = declarations.iter().filter(|declaration| {
                declaration.language == *language
                    && declaration.name == *name
                    && owner.as_ref().is_none_or(|owner| declaration.is_in(owner))
                    && declaration.proves(proof)
            });
            let one = fitting.next()?;
            let is_only = fitting.next().is_none();
            let has_types = matches!(
                proof,
                Proof::Takes(..) | Proof::Returns(_) | Proof::IsType(_)
            );
            let mut files = files.into_iter();
            let is_near = has_types
                || files.all(|path| {
                    let source = sources.read(path);
                    source.is_some_and(|source| one.is_near(path, source))
                });
            (is_only && is_near).then(|| Some((one.path.clone(), one.spot)))
        }
    }
}

/// The files that errors are in, read once.
struct Sources<'a> {
    root: &'a Path,
    read: BTreeMap<PathBuf, Option<String>>,
}

impl<'a> Sources<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            read: BTreeMap::new(),
        }
    }

    fn read(&mut self, path: &Path) -> Option<&str> {
        if !self.read.contains_key(path) {
            let source = fs::read_to_string(self.root.join(path)).ok();
            self.read.insert(path.to_owned(), source);
        }
        self.read.get(path)?.as_deref()
    }
}
