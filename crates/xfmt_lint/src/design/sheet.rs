//! Reads the style sheets of a project for what they add to Tailwind.

use std::fs;

use xfmt_format::css::{End, PieceKind, Sheet};

use super::{
    look::Look,
    table::{ANIMATIONS, TAILWIND},
    vocabulary::Vocabulary,
};

const DEEPEST: usize = 32;
/// Packages whose style sheets have no class for a component to use.
const CLASSLESS: &[&str] = &[
    "@fontsource",
    "fonts.googleapis.com",
    "tailwindcss/preflight",
];

/// Finds the file that an import of a package means, if it is in the repository.
pub type FindFile<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The names of a block that its declarations are about.
#[derive(Clone)]
enum Block {
    Theme,
    Classes(Vec<String>),
    Other,
}

/// What an `@import` asks for.
struct Import<'a> {
    from: &'a str,
    /// What is after the name, such as `layer(base)`.
    rest: &'a str,
}

impl<'a> Import<'a> {
    fn read(text: &'a str) -> Option<Self> {
        let text = text.strip_prefix("@import")?.trim_start();
        let inner = text.strip_prefix("url(").unwrap_or(text).trim_start();
        let quote = inner.chars().next()?;
        if !matches!(quote, '"' | '\'') {
            let (from, rest) = inner.split_once(')')?;
            return Some(Self { from, rest });
        }
        let (from, rest) = inner[1..].split_once(quote)?;
        Some(Self { from, rest })
    }

    /// Whether it is an import of Tailwind 4, and not of the parts that version 3 has.
    fn is_tailwind(&self) -> bool {
        let part = self.from.strip_prefix("tailwindcss");
        part.is_some_and(|part| match part {
            "" | "/index" | "/index.css" | "/theme" | "/theme.css" => true,
            "/utilities" | "/utilities.css" => self.rest.contains("layer("),
            _ => false,
        })
    }

    fn prefix(&self) -> Option<&'a str> {
        let (_, rest) = self.rest.split_once("prefix(")?;
        rest.split_once(')').map(|(prefix, _)| prefix.trim())
    }
}

/// Whether a style sheet is where a project sets up Tailwind 4.
pub fn is_tailwind_entry(source: &[u8]) -> bool {
    let mut sheet = Sheet::new(source);
    while let Ok(Some(piece)) = sheet.next_piece() {
        if piece.text.starts_with(b"@import") {
            let text = String::from_utf8_lossy(piece.text);
            if Import::read(&text).is_some_and(|import| import.is_tailwind()) {
                return true;
            }
        }
    }
    false
}

/// Goes through a style sheet and those that it imports.
pub(super) struct Reader<'a> {
    pub(super) vocabulary: &'a mut Vocabulary,
    pub(super) find: FindFile<'a>,
    pub(super) seen: Vec<String>,
}

impl Reader<'_> {
    pub(super) fn file(&mut self, path: &str) {
        if self.seen.iter().any(|seen| seen == path) {
            return;
        }
        self.seen.push(path.to_owned());
        match fs::read(path) {
            Ok(source) if self.seen.len() <= DEEPEST => self.text(&source, path),
            _ => self.vocabulary.is_open = true,
        }
    }

    pub(super) fn text(&mut self, source: &[u8], path: &str) {
        let mut sheet = Sheet::new(source);
        let mut blocks: Vec<Block> = Vec::new();
        loop {
            let Ok(piece) = sheet.next_piece() else {
                self.vocabulary.is_open = true;
                return;
            };
            let Some(piece) = piece else {
                return;
            };
            match piece.kind {
                PieceKind::Comment => {}
                PieceKind::Close => {
                    blocks.pop();
                }
                PieceKind::Statement(end) => {
                    let text = String::from_utf8_lossy(piece.text);
                    if end == End::Block {
                        let block = self.block(&text, blocks.last());
                        blocks.push(block);
                    } else if text.starts_with('@') {
                        self.rule(&text, path);
                    } else if let Some(block) = blocks.last() {
                        self.declaration(&text, block);
                    }
                }
            }
        }
    }

    fn rule(&mut self, text: &str, path: &str) {
        if let Some(import) = Import::read(text) {
            self.import(&import, path);
        } else if text.starts_with("@plugin") || text.starts_with("@config") {
            self.vocabulary.is_open = true;
        } else if let Some(source) = text.strip_prefix("@source") {
            self.vocabulary.safelist.push(source.to_owned());
        } else if let Some(variant) = text.strip_prefix("@custom-variant") {
            self.variant(variant);
        }
    }

    fn import(&mut self, import: &Import, path: &str) {
        let from = import.from;
        if from.starts_with("tailwindcss") {
            if let Some(prefix) = import.prefix() {
                self.vocabulary.prefix = Some(prefix.to_owned());
            }
            if import.is_tailwind() && !from.contains("utilities") {
                self.vocabulary.add_theme(&TAILWIND);
            }
            return;
        }
        if from == "tw-animate-css" {
            self.vocabulary.add_table(&ANIMATIONS);
            return;
        }
        if CLASSLESS.iter().any(|package| from.contains(package)) {
            return;
        }
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let next = relative(folder, from);
        let is_there = |path: &String| fs::metadata(path).is_ok_and(|data| data.is_file());
        let found = [next.clone(), format!("{next}.css")]
            .into_iter()
            .find(is_there);
        match found.or_else(|| (self.find)(from)) {
            Some(file) => self.file(&file),
            None => self.vocabulary.is_open = true,
        }
    }

    fn variant(&mut self, text: &str) {
        let end = |letter: char| letter.is_whitespace() || matches!(letter, '(' | '{');
        let name = text.trim_start().split(end).next().unwrap_or_default();
        self.vocabulary.variants.push(name.to_owned());
        self.classes(text);
    }

    fn block(&mut self, text: &str, outer: Option<&Block>) -> Block {
        if text.starts_with("@theme") {
            return Block::Theme;
        }
        if let Some(name) = text.strip_prefix("@utility") {
            let name = name.trim().to_owned();
            self.vocabulary.declare(&name);
            return Block::Classes(vec![name]);
        }
        if let Some(variant) = text.strip_prefix("@custom-variant") {
            self.variant(variant);
            return Block::Other;
        }
        let inherited = || outer.cloned().unwrap_or(Block::Other);
        if text.starts_with('@') {
            self.classes(text);
            let is_animation = text.contains("keyframes");
            return if is_animation {
                Block::Other
            } else {
                inherited()
            };
        }
        let classes = self.classes(text);
        if !classes.is_empty() {
            return Block::Classes(classes);
        }
        let is_same_element = text.starts_with('&') && !text.contains(char::is_whitespace);
        if is_same_element {
            inherited()
        } else {
            Block::Other
        }
    }

    /// Declares the classes in a selector, and returns those of the elements that it is about.
    fn classes(&mut self, selector: &str) -> Vec<String> {
        for name in class_names(selector) {
            self.vocabulary.declare(&name);
        }
        let last = |part: &str| {
            let part = part.trim_end();
            let start = part.rfind(|letter: char| letter.is_whitespace() || letter == '>');
            class_names(&part[start.unwrap_or(0)..])
        };
        selector.split(',').flat_map(last).collect()
    }

    fn declaration(&mut self, text: &str, block: &Block) {
        let Some((name, value)) = text.split_once(':') else {
            return;
        };
        let name = name.trim_end();
        match block {
            Block::Theme => {
                if let Some(name) = name.strip_prefix("--") {
                    self.vocabulary.set_theme(name, value.trim());
                }
            }
            Block::Classes(classes) => {
                if let Some(look) = Look::of_property(name) {
                    for class in classes {
                        self.vocabulary.set_look(class, look);
                    }
                }
            }
            Block::Other => {}
        }
    }
}

/// Follows a path from a folder.
fn relative(folder: &str, path: &str) -> String {
    let mut parts: Vec<&str> = folder.split('/').collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// Finds everything in a text that could be a class in a selector.
pub(super) fn class_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(dot) = rest.find('.') {
        rest = &rest[dot + 1..];
        let mut name = String::new();
        let mut letters = rest.chars();
        if letters
            .clone()
            .next()
            .is_some_and(|first| first.is_ascii_digit())
        {
            continue;
        }
        while let Some(letter) = letters.next() {
            if letter == '\\' {
                name.extend(letters.next());
            } else if letter.is_alphanumeric() || matches!(letter, '-' | '_') {
                name.push(letter);
            } else {
                break;
            }
        }
        if !name.is_empty() {
            names.push(name);
        }
    }
    names
}
