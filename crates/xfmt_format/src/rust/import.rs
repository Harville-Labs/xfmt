use std::cmp::Ordering;

use super::{
    area::{Area, MAX_WIDTH, TooWide, Written},
    order::{Path, Segment, by_version},
    token::Kind,
    tree::{IN_MACRO, Id, NONE, Node, Shape},
    writer::Writer,
};

impl<'a> Writer<'a> {
    /// How many items from the first on are sorted together.
    pub(super) fn run_length(&self, items: &[Id]) -> usize {
        let first = self.tree_node(items[0]);
        if !self.is_sortable(first) {
            return 1;
        }
        let mut count = 1;
        for &id in &items[1..] {
            let node = self.tree_node(id);
            let is_joined = self.token(node.first).lines <= 1
                && self.comments_before(node.first).iter().all(|comment| {
                    comment.lines == 0 && !comment.text(self.source).contains(&b'\n')
                });
            if node.shape != first.shape || !is_joined || !self.is_sortable(node) {
                break;
            }
            count += 1;
        }
        count
    }

    fn is_sortable(&self, node: Node) -> bool {
        let is_kind = match node.shape {
            Shape::Import | Shape::ExternCrate => true,
            Shape::Module => node.op == NONE,
            _ => false,
        };
        let is_fixed =
            |at: u32| matches!(self.text(at), b"macro_use" | b"rustfmt" | b"rustfmt_skip");
        is_kind && !node.has(IN_MACRO) && !(node.first..node.head).any(is_fixed)
    }

    /// Writes items in order, each with the comments at the end of its line.
    pub(super) fn sorted_run(&mut self, items: &[Id], indent: usize) {
        let shape = self.tree_node(items[0]).shape;
        let mut order: Vec<Id> = items.to_vec();
        if shape == Shape::Import {
            let mut keyed = Vec::with_capacity(items.len());
            for &id in items {
                let Some(path) = self.import_path(id) else {
                    keyed.clear();
                    break;
                };
                keyed.push((path, id));
            }
            keyed.sort_by(|a, b| a.0.compare(&b.0));
            if !keyed.is_empty() {
                order = keyed.into_iter().map(|(_, id)| id).collect();
            }
        } else {
            order.sort_by(|&a, &b| self.compare_names(a, b));
        }
        if order != items {
            let last = self.tree_node(items[items.len() - 1]);
            self.moved
                .push((self.tree_node(items[0]).first, last.end, items.len() as u32));
        }
        let mut written = self.comment_index(self.tree_node(items[0]).first);
        for (index, &id) in order.iter().enumerate() {
            if index > 0 {
                self.new_line(indent);
            }
            self.item(id, indent);
            let node = self.tree_node(id);
            let from = self.token(node.end - 1).comments;
            for &comment in self.comments_before(node.end) {
                if comment.lines > 0 || self.is_joined_to_next(node.end) {
                    break;
                }
                self.put(b" ");
                self.comment(comment, indent);
                written = written.max(from + 1);
            }
        }
        let last = self.tree_node(items[items.len() - 1]);
        let from = self.token(last.end - 1).comments;
        let trailing = self
            .comments_before(last.end)
            .iter()
            .take_while(|note| note.lines == 0);
        if !self.is_joined_to_next(last.end) {
            self.attached = self.attached.max(from + trailing.count() as u32);
        }
    }

    /// Whether only comments on the same line separate a token from the one before it.
    fn is_joined_to_next(&self, at: u32) -> bool {
        let token = self.token(at);
        token.lines == 0
            && token.kind != Kind::End
            && self
                .comments_before(at)
                .iter()
                .all(|comment| comment.lines == 0)
    }

    fn compare_names(&self, a: Id, b: Id) -> Ordering {
        let name = |id: Id| {
            let node = self.tree_node(id);
            let mut at = node.head;
            while !matches!(self.token(at).kind, Kind::Mod | Kind::Extern) {
                at += 1;
            }
            at += if self.token(at).kind == Kind::Extern {
                2
            } else {
                1
            };
            let has_alias = self.token(at + 1).kind == Kind::As;
            (self.text(at), has_alias.then(|| self.text(at + 2)))
        };
        let (a, b) = (name(a), name(b));
        a.0.cmp(b.0).then_with(|| match (a.1, b.1) {
            (Some(a), Some(b)) => by_version(a, b),
            (a, b) => a.is_some().cmp(&b.is_some()),
        })
    }

    fn import_path(&self, id: Id) -> Option<Path<'a>> {
        let node = self.tree_node(id);
        let mut at = self.import_start(node);
        let mut path = self.import_tree(&mut at)?;
        normalize(&mut path);
        Some(path)
    }

    fn import_start(&self, node: Node) -> u32 {
        let mut at = node.head;
        while self.token(at).kind != Kind::Use {
            at += 1;
        }
        at + 1
    }

    /// Reads a path and everything in the braces it ends with.
    pub(super) fn import_tree(&self, at: &mut u32) -> Option<Path<'a>> {
        let mut path = Path::default();
        if self.token(*at).kind == Kind::PathSep {
            path.is_global = true;
            path.segments.push(Segment::Name(b"", None));
            *at += 1;
        }
        loop {
            let kind = self.token(*at).kind;
            let text = self.text(*at);
            *at += 1;
            let mut alias = None;
            if self.token(*at).kind == Kind::As {
                alias = Some(self.text(*at + 1));
                *at += 2;
            }
            path.segments.push(match kind {
                Kind::Star => Segment::Glob,
                Kind::SelfValue => Segment::SelfValue(alias),
                Kind::Super => Segment::Super,
                Kind::Crate if alias.is_none() => Segment::Crate,
                Kind::Name | Kind::SelfType => Segment::Name(text, alias),
                Kind::OpenBrace => Segment::List(self.import_list_items(at)?),
                _ => return None,
            });
            if self.token(*at).kind != Kind::PathSep {
                return Some(path);
            }
            *at += 1;
        }
    }

    fn import_list_items(&self, at: &mut u32) -> Option<Vec<Path<'a>>> {
        let mut list = Vec::new();
        while self.token(*at).kind != Kind::CloseBrace {
            list.push(self.import_tree(at)?);
            if self.token(*at).kind == Kind::Comma {
                *at += 1;
            }
        }
        *at += 1;
        Some(list)
    }

    pub(super) fn import(&mut self, id: Id, indent: usize) -> Written {
        let node = self.tree_node(id);
        if self.comments_within(node.head, node.end) > 0 {
            return Err(TooWide);
        }
        let start = self.import_start(node);
        if node.has(super::tree::FLAT) || !self.has_list(start, node.end) {
            self.flat(node.head, node.end);
            return Ok(());
        }
        let mut path = self.import_path(id).ok_or(TooWide)?;
        if has_empty_list(&path) {
            return Err(TooWide);
        }
        let mut at = start;
        let original = self.import_tree(&mut at);
        if original.as_ref() != Some(&path) {
            self.moved.push((node.first, node.end, 1));
        }
        self.flat(node.head, start);
        self.put(b" ");
        let area = Area::line(indent).after(4)?.before(1)?;
        self.import_segments(&mut path, area)?;
        self.put(b";");
        Ok(())
    }

    fn has_list(&self, first: u32, end: u32) -> bool {
        (first..end).any(|at| self.token(at).kind == Kind::OpenBrace)
    }

    fn import_segments(&mut self, path: &mut Path, area: Area) -> Written {
        let start = self.out.len();
        for (index, segment) in path.segments.iter_mut().enumerate() {
            if index > 0 {
                self.put(b"::");
            }
            let alias = match segment {
                Segment::SelfValue(alias) => {
                    self.put(b"self");
                    *alias
                }
                Segment::Super => {
                    self.put(b"super");
                    None
                }
                Segment::Crate => {
                    self.put(b"crate");
                    None
                }
                Segment::Glob => {
                    self.put(b"*");
                    None
                }
                Segment::Name(name, alias) => {
                    self.put(name);
                    *alias
                }
                Segment::List(list) => {
                    let used = self.advance(start, area);
                    self.import_list(list, area.after(used)?)?;
                    None
                }
            };
            if let Some(alias) = alias {
                self.put(b" as ");
                self.put(alias);
            }
        }
        Ok(())
    }

    fn import_list(&mut self, list: &mut [Path], area: Area) -> Written {
        let nested = area.nested().before(1)?;
        let has_nested = list
            .iter()
            .any(|path| matches!(path.segments.last(), Some(Segment::List(_))));
        let start = self.point();
        self.put(b"{");
        if !has_nested {
            for (index, path) in list.iter_mut().enumerate() {
                if index > 0 {
                    self.put(b", ");
                }
                self.import_segments(path, nested)?;
            }
            if self.last_width(0) < MAX_WIDTH - 3 {
                self.put(b"}");
                return Ok(());
            }
            self.back(start);
            self.put(b"{");
        }
        self.new_line(nested.margin());
        let mut row = self.out.len();
        let mut was_path = false;
        let last = list.len() - 1;
        for (index, path) in list.iter_mut().enumerate() {
            let is_path = path.segments.len() > 1;
            let from = self.point();
            if index > 0 {
                self.put(b" ");
            }
            self.import_segments(path, nested)?;
            self.put(b",");
            let breaks = index > 0
                && (has_nested && (is_path || was_path)
                    || self.is_multiline(row)
                    || self.columns(&self.out[row..]) > nested.width + usize::from(index == last));
            if breaks {
                self.back(from);
                self.new_line(nested.margin());
                row = self.out.len();
                self.import_segments(path, nested)?;
                self.put(b",");
            }
            was_path = is_path;
        }
        self.new_line(area.margin());
        self.put(b"}");
        Ok(())
    }
}

/// Takes braces away from lone names, and sorts every list.
fn normalize(path: &mut Path) {
    while let Some(Segment::List(list)) = path.segments.last_mut() {
        let is_lone = list.len() == 1
            && !list[0].is_global
            && !matches!(list[0].segments[..], [Segment::SelfValue(_)]);
        if !is_lone {
            for inner in list.iter_mut() {
                normalize(inner);
            }
            list.sort_by(Path::compare);
            return;
        }
        let inner = std::mem::take(&mut list[0].segments);
        path.segments.pop();
        path.segments.extend(inner);
    }
}

fn has_empty_list(path: &Path) -> bool {
    path.segments.iter().any(|segment| match segment {
        Segment::List(list) => list.is_empty() || list.iter().any(has_empty_list),
        _ => false,
    })
}
