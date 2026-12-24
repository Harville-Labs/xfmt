//! Names what may have caused an error.

use super::{
    Cause, Origin, Role, Sources,
    clues::{self, Clue, Language, Problem, Subject},
    declarations::Proof,
    source,
};
use crate::places::Place;

/// An error, and the code around it if the file can be read.
struct Scene<'a> {
    place: &'a Place,
    language: Language,
    code: String,
    at: Option<(&'a str, usize)>,
}

impl Scene<'_> {
    fn cause(&self, role: Role, name: String, origin: Origin) -> Cause {
        Cause {
            code: self.code.clone(),
            name,
            role,
            origin,
        }
    }

    fn declared(&self, owner: Option<&str>, name: &str, proof: Proof) -> Origin {
        Origin::Declared {
            language: self.language,
            owner: owner.map(str::to_owned),
            name: name.to_owned(),
            proof,
        }
    }

    /// The function that returned a value of the wrong type.
    fn maker(&self, subject: Subject<'_>, given: &str) -> Option<Cause> {
        let (source, at) = self.at?;
        let name = source::maker(source, at, subject)?;
        let origin = self.declared(None, name, Proof::Returns(given.to_owned()));
        Some(self.cause(Role::Returned, format!("what `{name}` returns"), origin))
    }

    /// The function that a call doesn't fit.
    fn callee(
        &self,
        written: Option<&str>,
        find: fn(&str, usize) -> Option<&str>,
        proof: Proof,
    ) -> Option<Cause> {
        let (owner, name) = match written {
            Some(written) => function(self.language, written),
            None => (None, self.at.and_then(|(source, at)| find(source, at))?),
        };
        let origin = self.declared(owner, name, proof);
        Some(self.cause(Role::Called, format!("`{name}`"), origin))
    }
}

/// Returns the causes that would explain an error, without looking for proof.
pub(super) fn of(place: &Place, sources: &mut Sources) -> Vec<Cause> {
    let Some(language) = Language::of(&place.path) else {
        return Vec::new();
    };
    let text = place.text();
    let clue = clues::read(language, &text);
    let printed = printed(
        place,
        language,
        clue.as_ref().map(|(_, clue)| clue),
        sources,
    );
    let Some((shape, clue)) = clue else {
        return printed.into_iter().collect();
    };
    let source = sources.read(&place.path);
    let scene = Scene {
        place,
        language,
        code: match clue {
            Clue::Value {
                subject: Subject::Variable | Subject::Object,
                ..
            } => "possibly nothing".to_owned(),
            _ => shape.to_string(),
        },
        at: source.and_then(|source| Some((source, source::offset(source, place.spot)?))),
    };
    let found = match clue {
        Clue::Argument {
            function,
            parameter,
            given,
            wanted,
        } => {
            let proof = Proof::Takes(parameter.map(str::to_owned), wanted.to_owned());
            let callee = || scene.callee(function, source::enclosing, proof);
            let has_column = scene.place.spot.column > 1;
            let maker = has_column.then(|| scene.maker(Subject::Whole, given));
            [printed.or_else(callee), maker.flatten()]
        }
        Clue::Call { function, problem } => {
            let proof = match problem {
                Problem::Count => Proof::Exists,
                Problem::Missing(name) => Proof::HasParameter(name.to_owned()),
                Problem::Unexpected(name) => Proof::LacksParameter(name.to_owned()),
            };
            [
                printed.or_else(|| scene.callee(function, source::callee, proof)),
                None,
            ]
        }
        Clue::Value { given, subject } => [scene.maker(subject, given), None],
        Clue::Member { owner, member } => {
            let is_generic = owner.contains('<');
            let owner = type_name(owner);
            let missing = owner.chars().all(source::is_word).then(|| {
                let origin = scene.declared(None, owner, Proof::IsType(is_generic));
                scene.cause(Role::Missing, format!("`{member}` of `{owner}`"), origin)
            });
            [missing, scene.maker(Subject::Of(member), owner)]
        }
        Clue::Module(name) => {
            let origin = Origin::Named(None);
            let is_relative = name.starts_with('.');
            let cause = || scene.cause(Role::Missing, format!("`{name}`"), origin);
            [(!is_relative).then(cause), None]
        }
        Clue::Name(name) => {
            let origin = Origin::Named(Some(place.path.clone()));
            [
                Some(scene.cause(Role::Missing, format!("`{name}`"), origin)),
                None,
            ]
        }
    };
    found.into_iter().flatten().collect()
}

/// The declaration that the checker itself points to.
fn printed(
    place: &Place,
    language: Language,
    clue: Option<&Clue<'_>>,
    sources: &mut Sources,
) -> Option<Cause> {
    let (path, spot) = place.declared.as_ref()?;
    let source = sources.read(path)?;
    let name = source::words(&source[source::offset(source, *spot)?..]).next()?;
    let function = match clue {
        Some(Clue::Argument { function, .. }) => {
            function.map(|name| self::function(language, name).1)
        }
        _ => None,
    };
    Some(Cause {
        code: place.message.clone(),
        name: match function.filter(|function| *function != name) {
            Some(function) => format!("`{name}` of `{function}`"),
            None => format!("`{name}`"),
        },
        role: Role::Called,
        origin: Origin::Printed(path.clone(), *spot),
    })
}

/// Reads the name of a function as a checker writes it, with the type that it belongs to.
fn function(language: Language, written: &str) -> (Option<&str>, &str) {
    if let Some((name, owner)) = written.split_once("\" of \"") {
        return (Some(owner), name);
    }
    let name = written.split('`').nth(1).unwrap_or(written);
    match name.rsplit_once('.') {
        Some((_, name)) if language == Language::Go => (None, name),
        Some((owner, name)) => (owner.rsplit('.').next(), name),
        None => (None, name),
    }
}

/// Reads the name of a type without what is around it, such as `Row` in `&mut lib::Row<T>`.
fn type_name(written: &str) -> &str {
    let name = written.trim_start_matches(['&', '*']);
    let name = name
        .trim_start_matches("mut ")
        .trim_start_matches("typeof ");
    let name = name.strip_prefix("type[").unwrap_or(name);
    let name = name.split(['<', '[', ']']).next().unwrap_or(name);
    name.rsplit(['.', ':']).next().unwrap_or(name)
}
