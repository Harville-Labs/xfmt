//! Finds the places in the code that the output of a tool names.

use std::{
    borrow::Cow,
    path::{Component, Path, PathBuf},
};

use xfmt_lint::Spot;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// From the root of the repository.
    pub(crate) path: PathBuf,
    pub(crate) spot: Spot,
    pub(crate) message: String,
    /// What rustc and ty say about it below the code.
    pub(crate) detail: String,
    /// Where the tool says that the function is declared.
    pub(crate) declared: Option<(PathBuf, Spot)>,
}

impl Place {
    fn is_same(&self, other: &Self) -> bool {
        (&self.path, self.spot, &self.message) == (&other.path, other.spot, &other.message)
    }

    /// All that the tool says about it.
    pub(crate) fn text(&self) -> Cow<'_, str> {
        if self.detail.is_empty() {
            return Cow::Borrowed(&self.message);
        }
        Cow::Owned(format!("{}: {}", self.message, self.detail))
    }
}

/// Reads what linters, type checkers and compilers print. `folder` is where the tool ran.
pub(crate) fn read(output: &str, root: &Path, folder: &Path) -> Vec<Place> {
    let output = without_colors(output);
    let files = Files::new(root, folder);
    let mut places: Vec<Place> = Vec::new();
    let mut title = None;
    let mut heading: Option<PathBuf> = None;
    let mut lines = output.lines().peekable();
    let mut excerpt = Excerpt::default();
    while let Some(line) = lines.next() {
        let text = line.trim();
        if excerpt.place.is_some() && text.starts_with("::: ") {
            continue;
        }
        if let Some(place) = excerpt.place.and_then(|place| places.get_mut(place)) {
            excerpt.read(line, place, &files);
        }
        let place = if let Some(place) = ["--> ", "┌─ "]
            .iter()
            .find_map(|arrow| text.strip_prefix(arrow))
        {
            let place = title.take().and_then(|title| files.arrow(place, title));
            if let Some(place) = &place {
                let known = places.iter().position(|known| known.is_same(place));
                excerpt = Excerpt::of(known.unwrap_or(places.len()));
            }
            place
        } else if let Some(mut place) = files
            .colons(line)
            .or_else(|| files.colons(line.split_once(": ")?.1))
            .or_else(|| files.brackets(line))
            .or_else(|| files.dashes(text))
            .or_else(|| files.quotes(text))
        {
            if place.message.is_empty()
                && let Some(next) = lines.next_if(|next| is_problem(next))
            {
                next.trim().clone_into(&mut place.message);
            }
            Some(place)
        } else if line.starts_with(char::is_whitespace) {
            heading.as_ref().and_then(|path| below(path, text))
        } else {
            title = is_problem(line).then_some(line);
            heading = files.find(line).or(heading.filter(|_| text.is_empty()));
            None
        };
        places.extend(place.filter(|place| !places.iter().any(|known| known.is_same(place))));
    }
    places
}

/// Whether a line starts what a compiler says about an error or a warning.
fn is_problem(line: &str) -> bool {
    ["error", "warning", "Error:", "Warn:"]
        .iter()
        .any(|word| line.starts_with(word))
}

/// The code that rustc and ty print below a place, and the notes that follow it.
#[derive(Default)]
struct Excerpt {
    place: Option<usize>,
    /// Whether the next arrow points to the declaration of the function.
    is_declaration: bool,
    /// The number in front of the last line of code.
    number: u32,
}

impl Excerpt {
    fn of(place: usize) -> Self {
        Self {
            place: Some(place),
            ..Self::default()
        }
    }

    fn read(&mut self, line: &str, place: &mut Place, files: &Files) {
        let text = line.trim_start();
        if is_problem(line) {
            self.place = None;
        } else if text.starts_with("note: ") || text.starts_with("info: ") {
            self.is_declaration = is_declaration(text);
        } else if let Some(arrow) = text.strip_prefix("--> ") {
            if self.is_declaration {
                let declared = files.colons(arrow);
                place.declared = declared.map(|declared| (declared.path, declared.spot));
                self.is_declaration = false;
            }
        } else if let Some((number, rest)) = read_number(text)
            && rest.trim_start().starts_with('|')
        {
            self.number = number;
        } else if let Some(marks) = text.strip_prefix('|') {
            self.marks(marks, place);
        }
    }

    /// Reads a line with marks below the code.
    fn marks(&self, marks: &str, place: &mut Place) {
        let Some((_, declared)) = &mut place.declared else {
            let label = marks.rsplit_once('^').map_or("", |(_, label)| label.trim());
            let is_type = label.starts_with("expected ") || label.starts_with("Expected ");
            if place.detail.is_empty() && is_type {
                label.clone_into(&mut place.detail);
            }
            return;
        };
        let dash = marks.chars().position(|letter| letter == '-');
        let is_parameter = marks.contains("Parameter declared here")
            || marks.contains('^') && marks.trim_end().ends_with('-');
        let Some(dash) = dash.and_then(|dash| u32::try_from(dash).ok()) else {
            return;
        };
        if is_parameter && self.number >= declared.line {
            *declared = Spot {
                line: self.number,
                column: dash,
            };
        }
    }
}

/// Whether a note says where the function is that a call doesn't fit.
fn is_declaration(note: &str) -> bool {
    let (_, text) = note.split_once(": ").unwrap_or_default();
    let mut words = text.split(' ');
    let kinds = ["function", "method", "parameter", "associated", "tuple"];
    let is_kind = |word: &str| kinds.iter().any(|kind| word.eq_ignore_ascii_case(kind));
    words.next().is_some_and(is_kind) && text.ends_with(" here")
}

struct Files<'a> {
    root: &'a Path,
    /// The root without symbolic links, which some tools print.
    real_root: PathBuf,
    folder: &'a Path,
}

impl<'a> Files<'a> {
    fn new(root: &'a Path, folder: &'a Path) -> Self {
        Self {
            root,
            real_root: root.canonicalize().unwrap_or_else(|_| root.to_owned()),
            folder,
        }
    }

    /// Returns the path from the root of a file that is there.
    fn find(&self, written: &str) -> Option<PathBuf> {
        let written = Path::new(written);
        let absolute = written
            .strip_prefix(self.root)
            .or_else(|_| written.strip_prefix(&self.real_root));
        if let Ok(path) = absolute {
            return self.known(path);
        }
        let folder = self.folder.strip_prefix(self.root).unwrap_or(self.folder);
        self.known(&folder.join(written))
            .or_else(|| self.known(written))
    }

    fn known(&self, path: &Path) -> Option<PathBuf> {
        let mut plain = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::Normal(name) => plain.push(name),
                Component::ParentDir if plain.pop() => {}
                _ => return None,
            }
        }
        self.root.join(&plain).is_file().then_some(plain)
    }

    /// Reads `path:line:column message` or `path:line: message`.
    fn colons(&self, line: &str) -> Option<Place> {
        line.match_indices(':').find_map(|(at, _)| {
            let (spot, message) = read_spot(&line[at + 1..])?;
            place(self.find(&line[..at])?, spot, message)
        })
    }

    /// Reads `path(line,column): message`, as the TypeScript compiler prints it.
    fn brackets(&self, line: &str) -> Option<Place> {
        line.match_indices('(').find_map(|(at, _)| {
            let (number, rest) = read_number(&line[at + 1..])?;
            let (column, rest) = read_number(rest.strip_prefix(',')?)?;
            let message = rest.strip_prefix(')')?;
            let spot = Spot {
                line: number,
                column,
            };
            place(self.find(&line[..at])?, spot, message)
        })
    }

    /// Reads `path:line:column - message`, which Pyright prints below the name of the file.
    fn dashes(&self, text: &str) -> Option<Place> {
        let (place, message) = text.split_once(" - ")?;
        let is_problem = ["error: ", "warning: "]
            .iter()
            .any(|word| message.starts_with(word));
        let mut place = self.colons(place).filter(|_| is_problem)?;
        message.clone_into(&mut place.message);
        Some(place)
    }

    /// Reads `ERROR "path" line:column "message"`, which svelte-check prints for agents.
    fn quotes(&self, line: &str) -> Option<Place> {
        let (_, rest) = line.split_once(" \"")?;
        let (path, rest) = rest.split_once("\" ")?;
        let (spot, message) = read_spot(rest)?;
        let message = message.trim().trim_matches('"').replace("\\n", " ");
        place(self.find(path)?, spot, &message)
    }

    /// Reads the place below a title, as rustc and ty print it.
    fn arrow(&self, text: &str, title: &str) -> Option<Place> {
        let mut place = self.colons(text)?;
        title.trim().clone_into(&mut place.message);
        Some(place)
    }
}

/// Reads `line:column  message` below the name of a file, as ESLint prints it.
fn below(path: &Path, text: &str) -> Option<Place> {
    let (line, rest) = read_number(text)?;
    let (column, message) = read_number(rest.strip_prefix(':')?)?;
    let words: Vec<_> = message.split_whitespace().collect();
    place(path.to_owned(), Spot { line, column }, &words.join(" "))
}

fn place(path: PathBuf, spot: Spot, message: &str) -> Option<Place> {
    let message = message.trim_start_matches(':').trim().to_owned();
    (spot.line > 0).then_some(Place {
        path,
        spot,
        message,
        detail: String::new(),
        declared: None,
    })
}

fn read_spot(text: &str) -> Option<(Spot, &str)> {
    let (line, rest) = read_number(text)?;
    let column = rest.strip_prefix(':').and_then(read_number);
    let (column, rest) = column.unwrap_or((1, rest));
    Some((Spot { line, column }, rest))
}

fn read_number(text: &str) -> Option<(u32, &str)> {
    let end = text.find(|letter: char| !letter.is_ascii_digit());
    let (number, rest) = text.split_at(end.unwrap_or(text.len()));
    Some((number.parse().ok()?, rest))
}

fn without_colors(text: &str) -> Cow<'_, str> {
    let mut parts = text.split("\u{1b}[");
    let first = parts.next().unwrap_or_default();
    if first.len() == text.len() {
        return Cow::Borrowed(text);
    }
    let rest = parts.map(|part| {
        let end = part.find(|letter: char| letter.is_ascii_alphabetic());
        end.map_or("", |end| &part[end + 1..])
    });
    Cow::Owned(std::iter::once(first).chain(rest).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(output: &str) -> Vec<String> {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::create_dir_all(root.join("web/src")).unwrap();
        std::fs::write(root.join("web/src/a.ts"), "").unwrap();
        std::fs::write(root.join("b.py"), "").unwrap();
        let output = output.replace("ROOT", &root.canonicalize().unwrap().to_string_lossy());
        let shown = |place: Place| {
            let Spot { line, column } = place.spot;
            format!("{}:{line}:{column} {}", place.path.display(), place.message)
        };
        read(&output, root, &root.join("web"))
            .into_iter()
            .map(shown)
            .collect()
    }

    #[test]
    fn a_path_is_read_from_the_folder_of_the_tool_then_from_the_root() {
        let output = "src/a.ts:1:2: one\n../b.py:3 two\nb.py:4:1: three\nROOT/web/src/a.ts:5:6: \
                      four\n../../b.py:1:1: outside\nnone.ts:1:1: missing\n";
        let expected = [
            "web/src/a.ts:1:2 one",
            "b.py:3:1 two",
            "b.py:4:1 three",
            "web/src/a.ts:5:6 four",
        ];
        assert_eq!(places(output), expected);
    }

    #[test]
    fn typescript_puts_the_place_in_brackets() {
        let output = "src/a.ts(1,7): error TS2322: Type 'string' is not assignable.\n";
        let expected = ["web/src/a.ts:1:7 error TS2322: Type 'string' is not assignable."];
        assert_eq!(places(output), expected);
    }

    #[test]
    fn rustc_and_ty_put_the_place_below_the_message() {
        let output = "\u{1b}[1;31merror[E0308]\u{1b}[0m: mismatched types\n \u{1b}[34m-->\u{1b}[0m \
                      ../b.py:1:26\n  |\n1 | fn main() {}\n\nnote: defined here\n --> \
                      ../b.py:9:9\nerror: could not compile `t`\n";
        assert_eq!(places(output), ["b.py:1:26 error[E0308]: mismatched types"]);
    }

    #[test]
    fn cargo_deny_draws_an_arrow_and_go_vet_starts_with_its_name() {
        let output = "error[banned]: crate `a` is banned\n   ┌─ ROOT/b.py:16:9\n   │\nvet: ../b.py:172:19: \
                      undefined: l\n";
        let expected = [
            "b.py:16:9 error[banned]: crate `a` is banned",
            "b.py:172:19 undefined: l",
        ];
        assert_eq!(places(output), expected);
    }

    #[test]
    fn eslint_puts_places_below_the_name_of_the_file() {
        let output = "\nROOT/web/src/a.ts\n  5:11  error  Inline style      no-inline\n  5:31  \
                      error  Two  no-two\n\n2 problems\n  7:1  not a place\n";
        let expected = [
            "web/src/a.ts:5:11 error Inline style no-inline",
            "web/src/a.ts:5:31 error Two no-two",
        ];
        assert_eq!(places(output), expected);
    }

    #[test]
    fn svelte_check_prints_one_format_for_people_and_one_for_agents() {
        let people = "ROOT/web/src/a.ts:2:9\nError: Not a number. (ts)\n  const x = 1;\n";
        assert_eq!(
            places(people),
            ["web/src/a.ts:2:9 Error: Not a number. (ts)"]
        );
        let agents = "17980 START \"ROOT/web\"\n17980 WARNING \"src/a.ts\" 29:27 \"Empty \
                      block\\nhttps://svelte.dev\"\n";
        assert_eq!(
            places(agents),
            ["web/src/a.ts:29:27 Empty block https://svelte.dev"]
        );
    }

    #[test]
    fn pyright_indents_places_and_ty_adds_a_second_one_to_some() {
        let output = "ROOT/b.py\n  ROOT/b.py:3:5 - error: \"a\" is not defined (reportX)\n    more\n  \
                      ROOT/b.py:4:5 - note this\n";
        assert_eq!(
            places(output),
            ["b.py:3:5 error: \"a\" is not defined (reportX)"]
        );
        let output = "error[a]: Bad\n  --> ../b.py:3:5\n  |\n  ::: ../b.py:1:2\n";
        assert_eq!(places(output), ["b.py:3:5 error[a]: Bad"]);
    }

    #[test]
    fn a_place_that_a_tool_prints_twice_is_read_once() {
        assert_eq!(places("b.py:1:1: a\nb.py:1:1: a\nb.py:1:1: b\n").len(), 2);
    }
}
