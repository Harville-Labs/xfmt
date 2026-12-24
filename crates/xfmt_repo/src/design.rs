//! Checks the classes of components in the projects that use Tailwind.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use memchr::memchr_iter;
use serde_json::Value;
use xfmt_lint::{
    Rule, Spot,
    design::{ClassLinter, Misuse, Styled, Vocabulary, is_tailwind_entry},
};
use xfmt_syntax::for_path;

use crate::{
    Problem,
    manifest::Manifests,
    parallel::{Work, in_parallel},
    script::{Destination, Resolver},
    tree::{Tree, ancestors, join},
};

const LANGUAGES: &[&str] = &["TypeScript", "Svelte", "Vue"];
const PARTS_LIST: &str = "components.json";
/// How many files a class is followed through.
const MOST_WRAPPERS: usize = 20;

/// What a repository says about its classes, and the style sheets in it.
#[derive(Debug, Default)]
pub struct Styles {
    /// The CSS files, by their paths from the root of the disk. Those that can't be a setup of
    /// Tailwind have `false`.
    pub sheets: Vec<(String, bool)>,
    /// Files with styles in a language that xfmt doesn't read.
    pub others: Vec<String>,
    pub settings: DesignSettings,
}

/// What a project says about its design that nothing else in it does.
#[derive(Debug, Clone, Default)]
pub struct DesignSettings {
    /// Folders from the root of the repository, and packages, with the design system.
    pub components: Vec<String>,
    /// Classes from somewhere that xfmt can't read.
    pub classes: Vec<String>,
}

/// A folder with a `package.json` and Tailwind.
#[derive(Default)]
struct Project {
    vocabularies: Vec<Vocabulary>,
    /// The folder of the design system.
    folders: Vec<String>,
    /// What imports of the design system start with.
    modules: Vec<String>,
    /// The start of an alias that only a bundler knows, and the folder that it means.
    alias: Option<(String, String)>,
}

pub(crate) struct Design<'a> {
    pub(crate) tree: &'a Tree<'a>,
    pub(crate) manifests: &'a Manifests,
    pub(crate) styles: &'a Styles,
    /// The root of the repository.
    pub(crate) root: &'a str,
}

/// Something wrong with a class, and the file that it is in.
type Found = (usize, Spot, Misuse);

impl Design<'_> {
    pub(crate) fn check(&self, problems: &mut Vec<Problem>) {
        let projects = self.projects();
        if projects.is_empty() {
            return;
        }
        let files: Vec<_> = (0..self.tree.files.len())
            .filter_map(|file| Some((file, self.project_of(file, &projects)?)))
            .collect();
        let found = in_parallel(files.len(), Work::Reads, |range| {
            let mut linter = ClassLinter::default();
            let mut found = Vec::new();
            for &(file, project) in &files[range] {
                self.check_file(file, project, &mut linter, &mut found);
            }
            found
        });
        let mut found: Vec<Found> = found.into_iter().flatten().collect();
        self.keep_unused(&mut found, &projects);
        problems.extend(found.into_iter().map(|(file, spot, misuse)| Problem {
            file,
            spot,
            rule: misuse.rule,
            subject: misuse.class,
            message: misuse.message,
        }));
    }

    /// Finds the setups of Tailwind that have a checked component near them.
    fn projects(&self) -> HashMap<String, Project> {
        let mut projects: HashMap<String, Project> = HashMap::new();
        for (path, may_be_setup) in &self.styles.sheets {
            if !may_be_setup {
                continue;
            }
            let has_package = |folder: &&str| Path::new(folder).join("package.json").exists();
            let Some(folder) = ancestors(path).find(has_package) else {
                continue;
            };
            let is_checked = |known: &crate::Known| {
                known.is_checked && is_component(&known.path) && is_in(&known.path, folder)
            };
            let is_setup = || fs::read(path).is_ok_and(|text| is_tailwind_entry(&text));
            if !self.tree.files.iter().any(is_checked) || !is_setup() {
                continue;
            }
            let project = projects
                .entry(folder.to_owned())
                .or_insert_with(|| self.with_design_system(folder));
            let find = |from: &str| self.manifests.file_of(from);
            let mut vocabulary = Vocabulary::read(path, &find);
            vocabulary.is_open |= self.has_foreign_styles(folder);
            project.vocabularies.push(vocabulary);
        }
        projects
    }

    /// Whether the code in a folder imports the styles of a package, which can declare classes.
    fn has_foreign_styles(&self, folder: &str) -> bool {
        let files = self.tree.files.iter();
        let (read, unread): (Vec<_>, Vec<_>) = files
            .filter(|file| is_in(&file.path, folder) && is_component(&file.path))
            .partition(|file| file.is_read);
        let is_found = read.iter().any(|file| {
            let links = &file.summary.links;
            let mut froms = links.links.iter().map(|link| links.from(link));
            froms.any(|from| self.is_foreign_style(from))
        });
        let found = in_parallel(unread.len(), Work::Reads, |range| {
            unread[range].iter().any(|file| {
                let text = fs::read_to_string(&file.path).unwrap_or_default();
                let mut quoted = text.split(['"', '\'']);
                quoted.any(|text| self.is_foreign_style(text))
            })
        });
        is_found || found.contains(&true)
    }

    fn is_foreign_style(&self, from: &str) -> bool {
        let starts = [".", "/", "$", "~", "#", "@/", "@fontsource", "tailwindcss"];
        from.ends_with(".css")
            && !from.contains(char::is_whitespace)
            && !starts.iter().any(|start| from.starts_with(start))
            && self.manifests.file_of(from).is_none()
    }

    /// Finds the design system that shadcn's settings and those of the repository name.
    fn with_design_system(&self, folder: &str) -> Project {
        let mut project = Project::default();
        for entry in &self.styles.settings.components {
            match entry.strip_prefix('/') {
                Some(path) => project.folders.push(join(self.root, path)),
                None => project.modules.push(entry.trim_end_matches('/').to_owned()),
            }
        }
        let list = fs::read_to_string(format!("{folder}/{PARTS_LIST}")).ok();
        let list: Option<Value> = list.and_then(|text| serde_json::from_str(&text).ok());
        let Some(alias) = list.as_ref().and_then(design_alias) else {
            return project;
        };
        let file = format!("{folder}/{PARTS_LIST}");
        let paths = self.manifests.follow_alias(&file, &alias);
        let is_there = |path: &String| self.tree.has_folder(path);
        let known = paths.into_iter().find(is_there);
        let found = known.or_else(|| self.folder_like(folder, &alias));
        project.alias = found.as_ref().map(|folder| start_of_alias(&alias, folder));
        project.folders.extend(found);
        project.modules.push(alias);
        project
    }

    /// Finds the folder that an alias means, if just a bundler knows where it leads. A deeper one,
    /// such as that of the tests, can have the same name.
    fn folder_like(&self, package: &str, alias: &str) -> Option<String> {
        let (_, below) = alias.split_once('/')?;
        let named = alias.trim_start_matches(|letter: char| !letter.is_alphanumeric());
        for ending in [format!("/{named}"), format!("/{below}")] {
            let folders = self.tree.folders();
            let mut found: Vec<_> = folders
                .filter(|folder| is_in(folder, package) && folder.ends_with(&ending))
                .map(|folder| (folder.matches('/').count(), folder))
                .collect();
            found.sort_unstable();
            if let Some(&(depth, folder)) = found.first() {
                let is_only = found.get(1).is_none_or(|(other, _)| *other > depth);
                return is_only.then(|| folder.to_owned());
            }
        }
        None
    }

    fn project_of<'p>(
        &self,
        file: usize,
        projects: &'p HashMap<String, Project>,
    ) -> Option<&'p Project> {
        let known = &self.tree.files[file];
        if !known.is_checked || !is_component(&known.path) {
            return None;
        }
        match self.manifests.around(&known.path).next() {
            Some((folder, _)) => projects.get(folder),
            None => ancestors(&known.path).find_map(|folder| projects.get(folder)),
        }
    }

    fn check_file(
        &self,
        file: usize,
        project: &Project,
        linter: &mut ClassLinter,
        found: &mut Vec<Found>,
    ) {
        let path = &self.tree.files[file].path;
        let Some((_, syntax)) = for_path(Path::new(path)) else {
            return;
        };
        let Ok(source) = fs::read_to_string(path) else {
            return;
        };
        let is_wrapper = |name: &str, from: &str| {
            let mut wrappers = ClassLinter::default();
            self.is_wrapper(path, project, (name, from), &mut wrappers, &mut Vec::new())
        };
        let is_part = project.folders.iter().any(|folder| is_in(path, folder));
        let vocabularies: Vec<_> = project.vocabularies.iter().collect();
        let styled = Styled {
            syntax,
            source: &source,
            vocabularies: &vocabularies,
            extra: &self.styles.settings.classes,
            is_design: &|from| !is_part && self.is_design(path, project, from),
            is_wrapper: &|name, from| !is_part && is_wrapper(name, from),
        };
        let misuses = linter.check(&styled).into_iter();
        found.extend(misuses.map(|misuse| {
            let spot = Spot::after(&source.as_bytes()[..misuse.offset]);
            (file, spot, misuse)
        }));
    }

    fn is_design(&self, file: &str, project: &Project, from: &str) -> bool {
        let is_module = |module: &String| is_in(from, module);
        if project.modules.iter().any(is_module) {
            return true;
        }
        if project.folders.is_empty() {
            return false;
        }
        let resolver = Resolver {
            tree: self.tree,
            manifests: self.manifests,
        };
        let mut folders = project.folders.iter();
        match resolver.follow(file, from) {
            Destination::File(target) => {
                folders.any(|folder| is_in(&self.tree.files[target].path, folder))
            }
            _ => folders.any(|folder| ends_in(folder, from)),
        }
    }

    /// Whether a component hands its classes on to one of the design system.
    fn is_wrapper(
        &self,
        file: &str,
        project: &Project,
        (name, from): (&str, &str),
        linter: &mut ClassLinter,
        seen: &mut Vec<(usize, String)>,
    ) -> bool {
        let Some(target) = self.target_of(file, project, from) else {
            return false;
        };
        let step = (target, name.to_owned());
        if seen.len() == MOST_WRAPPERS || seen.contains(&step) {
            return false;
        }
        seen.push(step);
        let path = &self.tree.files[target].path;
        let Some((_, syntax)) = for_path(Path::new(path)) else {
            return false;
        };
        let source = fs::read_to_string(path).unwrap_or_default();
        let places = linter.follow_classes(syntax, &source, name);
        places.iter().any(|(name, from)| {
            self.is_design(path, project, from)
                || self.is_wrapper(path, project, (name, from), linter, seen)
        })
    }

    fn target_of(&self, file: &str, project: &Project, from: &str) -> Option<usize> {
        let resolver = Resolver {
            tree: self.tree,
            manifests: self.manifests,
        };
        if let Destination::File(target) = resolver.follow(file, from) {
            return Some(target);
        }
        let (alias, folder) = project.alias.as_ref()?;
        let rest = from.strip_prefix(alias.as_str())?.strip_prefix('/')?;
        match resolver.path(&join(folder, rest)) {
            Destination::File(target) => Some(target),
            _ => None,
        }
    }

    /// Takes out the classes that other code names, such as a style sheet or a test.
    fn keep_unused(&self, found: &mut Vec<Found>, projects: &HashMap<String, Project>) {
        let is_about = |rule: Rule| rule != Rule::RestyledComponent;
        let of = |wanted: Rule| {
            let found = found
                .iter()
                .filter(move |(_, _, misuse)| misuse.rule == wanted);
            found.map(|(_, _, misuse)| misuse.class.as_str())
        };
        let vocabularies: Vec<_> = projects
            .values()
            .flat_map(|project| &project.vocabularies)
            .collect();
        let wanted = Wanted {
            vocabularies: &vocabularies,
            whole: of(Rule::UnknownClass).collect(),
            starts: of(Rule::DynamicClass).collect(),
        };
        if wanted.whole.is_empty() && wanted.starts.is_empty() {
            return;
        }
        let known = self.tree.files.iter().map(|file| file.path.as_str());
        let sheets = self.styles.sheets.iter().map(|(path, _)| path.as_str());
        let others = self.styles.others.iter().map(String::as_str);
        let paths: Vec<_> = known.chain(sheets).chain(others).collect();
        let mentions = in_parallel(paths.len(), Work::Reads, |range| {
            let mut mentions = HashSet::new();
            for path in &paths[range] {
                let text = fs::read(path).unwrap_or_default();
                wanted.find(&text, &mut mentions);
            }
            mentions
        });
        let mentions: HashSet<String> = mentions.into_iter().flatten().collect();
        found.retain(|(_, _, misuse)| !is_about(misuse.rule) || !mentions.contains(&misuse.class));
    }
}

/// Classes to look for in selectors.
struct Wanted<'a> {
    vocabularies: &'a [&'a Vocabulary],
    whole: HashSet<&'a str>,
    /// Those that code finishes.
    starts: HashSet<&'a str>,
}

impl Wanted<'_> {
    fn find(&self, text: &[u8], found: &mut HashSet<String>) {
        let is_part = |byte: &&u8| byte.is_ascii_alphanumeric() || matches!(**byte, b'-' | b'_');
        for dot in memchr_iter(b'.', text) {
            let rest = &text[dot + 1..];
            let length = rest.iter().take_while(is_part).count();
            let Ok(name) = std::str::from_utf8(&rest[..length]) else {
                continue;
            };
            if self.whole.contains(name) {
                found.insert(name.to_owned());
            }
            let is_own = |start: &&&str| {
                let mut vocabularies = self.vocabularies.iter();
                name.starts_with(**start) && !vocabularies.any(|known| known.has_in_tailwind(name))
            };
            let starts = self.starts.iter().filter(is_own);
            found.extend(starts.map(|start| (*start).to_owned()));
        }
    }
}

fn is_component(path: &str) -> bool {
    let syntax = for_path(Path::new(path)).map(|(_, syntax)| syntax);
    syntax.is_some_and(|syntax| LANGUAGES.contains(&syntax.name))
}

/// Takes the folders off an alias that it shares with the folder it means, such as `/ui`.
fn start_of_alias(alias: &str, folder: &str) -> (String, String) {
    let (mut alias, mut folder) = (alias, folder);
    while let (Some((alias_start, alias_end)), Some((folder_start, folder_end))) =
        (alias.rsplit_once('/'), folder.rsplit_once('/'))
        && alias_end == folder_end
    {
        (alias, folder) = (alias_start, folder_start);
    }
    (alias.to_owned(), folder.to_owned())
}

/// The alias of the folder with the components, from shadcn's settings.
fn design_alias(list: &Value) -> Option<String> {
    let aliases = list.get("aliases")?;
    let alias = |name| aliases.get(name).and_then(Value::as_str);
    let own = alias("ui").map(str::to_owned);
    own.or_else(|| Some(format!("{}/ui", alias("components")?)))
}

/// Whether a path is a folder or something in it.
fn is_in(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether an import with an unknown alias, such as `$components/ui/button`, can lead to a folder.
fn ends_in(folder: &str, from: &str) -> bool {
    let is_alias = from.starts_with(['$', '@', '~', '#']);
    let below = from.split_once('/').map(|(_, below)| below);
    let named = from.trim_start_matches(['$', '@', '~', '#', '/']);
    let starts = |from: &str| {
        let mut ends = from.match_indices('/').map(|(slash, _)| &from[..slash]);
        ends.any(|start| start.contains('/') && folder.ends_with(&format!("/{start}")))
    };
    is_alias && (starts(named) || below.is_some_and(starts))
}

#[cfg(test)]
mod tests {
    use super::ends_in;

    #[test]
    fn an_import_with_an_unknown_alias_is_matched_by_the_end_of_the_folder() {
        assert!(ends_in("/a/src/components/ui", "$components/ui/button"));
        assert!(ends_in("/a/src/components/ui", "@/components/ui/button"));
        assert!(!ends_in("/a/src/components/ui", "@/components/form/input"));
        assert!(!ends_in("/a/src/components/ui", "@acme/ui/button"));
    }
}
