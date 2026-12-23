//! Sorts the imports in a block and drops those that are there twice, like Go's `ast.SortImports`.

use std::{num::NonZeroU32, ops::Range};

use super::{
    lex::Lexed,
    token::Kind,
    tree::{Id, List, Move, Node, Tree},
};

struct Sorter<'a> {
    source: &'a str,
    lexed: &'a mut Lexed,
    tree: &'a mut Tree,
    has_merged: bool,
}

/// What imports are sorted by. A name only matters for the same path, and so on.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key<'a> {
    path: &'a str,
    name: &'a str,
    remark: String,
}

struct Import<'a> {
    id: Id,
    key: Key<'a>,
    is_remarked: bool,
    place: Move,
    /// The groups of comments that go with it, and whether they stand on its left.
    groups: Vec<(usize, bool)>,
}

/// Returns whether that changed anything.
pub(super) fn sort(source: &str, lexed: &mut Lexed, tree: &mut Tree) -> bool {
    let mut sorter = Sorter {
        source,
        lexed,
        tree,
        has_merged: false,
    };
    let declarations = sorter.tree.declarations;
    let mut is_changed = false;
    for index in 0..declarations.len() {
        let id = sorter.tree.items(declarations)[index];
        let keyword = sorter.tree.first(id);
        if sorter.lexed.tokens[keyword.index()].kind != Kind::Import {
            break;
        }
        if let Node::Group {
            open: Some(open),
            specs,
        } = sorter.tree.node(id)
        {
            let sorted = sorter.block(id, specs);
            is_changed |= sorted != specs;
            sorter.tree.entries[id.index()].node = Node::Group {
                open: Some(open),
                specs: sorted,
            };
        }
    }
    is_changed |= sorter.has_merged;
    if sorter.has_merged {
        lexed.update_lines();
    }
    is_changed
}

impl<'a> Sorter<'a> {
    fn place(&self, id: Id) -> Move {
        if let Node::Import {
            moved: Some(moved), ..
        } = self.tree.node(id)
        {
            return self.tree.moved(moved);
        }
        let token = |at: super::tree::At| self.lexed.tokens[at.index()];
        Move {
            start: token(self.tree.first(id)).start,
            end: token(self.tree.last(id)).end,
        }
    }

    /// Merges a line with the next one, as if there were no line break between them.
    fn merge_line(&mut self, line: u32) {
        if (line as usize) < self.lexed.lines.len() {
            self.lexed.lines.remove(line as usize);
            self.has_merged = true;
        }
    }

    fn block(&mut self, block: Id, specs: List) -> List {
        let ids = self.tree.items(specs).to_vec();
        let close = self.lexed.tokens[self.tree.last(block).index()].start;
        let mut sorted = Vec::with_capacity(ids.len());
        let mut start = 0;
        for index in 1..=ids.len() {
            let ends_run = index == ids.len() || {
                let line = self.lexed.line_of(self.place(ids[index]).start);
                line > 1 + self.lexed.line_of(self.place(ids[index - 1]).end)
            };
            if ends_run {
                self.run(&ids[start..index], close, &mut sorted);
                start = index;
            }
        }
        if let Some(&last) = sorted.last() {
            let last_line = self.lexed.line_of(self.place(last).start);
            let mut line = self.lexed.line_of(close);
            while line > last_line + 1 {
                line -= 1;
                self.merge_line(line);
            }
        }
        if sorted == ids {
            return specs;
        }
        self.tree.list(sorted.into_iter())
    }

    fn run(&mut self, ids: &[Id], close: u32, sorted: &mut Vec<Id>) {
        let (Some(&first), Some(&last)) = (ids.first(), ids.last()) else {
            return;
        };
        let groups = self.groups(self.place(first).start, self.place(last).end);
        let mut imports: Vec<Import> = ids.iter().map(|&id| self.import(id)).collect();
        let is_sorted = imports
            .windows(2)
            .all(|pair| pair[0].key.path < pair[1].key.path);
        if ids.len() == 1 || is_sorted && groups.is_empty() {
            sorted.extend(ids);
            return;
        }
        self.assign_groups(&mut imports, groups.clone());
        let places: Vec<Move> = imports.iter().map(|import| import.place).collect();
        imports.sort_by(|left, right| left.key.cmp(&right.key));
        let mut kept: Vec<Import> = Vec::with_capacity(imports.len());
        let mut imports = imports.into_iter().peekable();
        while let Some(import) = imports.next() {
            let is_repeated = imports.peek().is_some_and(|next| {
                next.key.path == import.key.path && next.key.name == import.key.name
            });
            if is_repeated && !import.is_remarked {
                let line = self.lexed.line_of(import.place.start);
                if line != self.lexed.line_of(close) {
                    self.merge_line(line);
                }
            } else {
                kept.push(import);
            }
        }
        for (import, place) in kept.iter().zip(places) {
            self.move_to(import, place);
            sorted.push(import.id);
        }
        let comments = &self.lexed.comments;
        self.lexed.groups[groups].sort_by_key(|group| comments[group.first as usize].offset);
    }

    fn import(&self, id: Id) -> Import<'a> {
        let source: &'a str = self.source;
        let text = |at: super::tree::At| {
            let token = self.lexed.tokens[at.index()];
            &source[token.start as usize..token.end as usize]
        };
        let place = self.place(id);
        let mut key = Key {
            path: "",
            name: "",
            remark: String::new(),
        };
        let mut has_remark = false;
        if let Node::Import {
            name,
            path,
            is_remarked,
            ..
        } = self.tree.node(id)
        {
            let path = text(path);
            key.path = &path[1..path.len() - 1];
            key.name = name.map_or("", text);
            has_remark = is_remarked;
            if is_remarked {
                key.remark = self.remark(place.end);
            }
        }
        Import {
            id,
            key,
            is_remarked: has_remark,
            place,
            groups: Vec::new(),
        }
    }

    /// The text of the comments behind an import that ends at `end`.
    fn remark(&self, end: u32) -> String {
        let comments = &self.lexed.comments;
        let groups = &self.lexed.groups;
        let index = groups.partition_point(|group| comments[group.first as usize].start < end);
        let Some(group) = groups.get(index) else {
            return String::new();
        };
        let mut remark = String::new();
        for comment in &comments[group.first as usize..group.end as usize] {
            let text = &self.source[comment.start as usize + 2..comment.end as usize];
            remark.push_str(text.strip_prefix(' ').unwrap_or(text).trim_end());
            remark.push('\n');
        }
        remark
    }

    /// Returns the groups of comments on the lines of imports from `start` to `end`.
    fn groups(&self, start: u32, end: u32) -> Range<usize> {
        let lines = &self.lexed.lines;
        let begin = lines[self.lexed.line_of(start) as usize - 1];
        let next_line = lines.get(self.lexed.line_of(end) as usize);
        let end = next_line.copied().unwrap_or(end);
        let (groups, comments) = (&self.lexed.groups, &self.lexed.comments);
        let first = groups.partition_point(|group| comments[group.first as usize].offset < begin);
        let count = groups[first..].partition_point(|group| {
            let last = comments[group.end as usize - 1];
            last.offset + (last.end - last.start) < end
        });
        first..first + count
    }

    fn assign_groups(&self, imports: &mut [Import], groups: Range<usize>) {
        let mut index = 0;
        for group in groups {
            let first = self.lexed.groups[group].first as usize;
            let offset = self.lexed.comments[first].offset;
            while index + 1 < imports.len() && imports[index + 1].place.start <= offset {
                index += 1;
            }
            let start = imports[index].place.start;
            let mut is_left = index == 0 && start > offset;
            if !is_left
                && index + 1 < imports.len()
                && self.lexed.line_of(start) + 1 == self.lexed.line_of(offset)
            {
                index += 1;
                is_left = true;
            }
            imports[index].groups.push((group, is_left));
        }
    }

    fn move_to(&mut self, import: &Import, place: Move) {
        self.tree.moves.push(place);
        let count = NonZeroU32::new(self.tree.moves.len() as u32);
        if let Node::Import { moved, .. } = &mut self.tree.entries[import.id.index()].node {
            *moved = count;
        }
        for &(group, is_left) in &import.groups {
            let offset = if is_left { place.start - 1 } else { place.end };
            let line = self.lexed.line_of(offset);
            let group = self.lexed.groups[group];
            for comment in &mut self.lexed.comments[group.first as usize..group.end as usize] {
                comment.offset = offset;
                comment.line = line;
            }
        }
    }
}
