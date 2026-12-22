use super::{
    area::{Area, MAX_WIDTH, STEP, TooWide, Written},
    parse::LIST_WIDTH,
    token::Comment,
    tree::{Id, Node},
    writer::{Piece, Writer},
};

/// How many lines the last call needs before it always starts on the line of the chain.
const LONG_CALL: usize = 5;

/// One link after the root.
#[derive(Clone, Copy)]
enum Link {
    /// A method, field or `.await`, and how many `?` follow it.
    Item(Id, u32),
    /// A comment, and whether it has a line of its own.
    Note(Comment, bool),
}

enum Part {
    Flat(Node),
    Text(Piece),
}

struct Chain {
    links: Vec<Link>,
    parts: Vec<Part>,
    /// How many links the chain has before the root takes any.
    count: usize,
    fits_line: bool,
}

impl Writer<'_> {
    /// Writes calls and fields after one expression, all on one line or each on its own.
    pub(super) fn chain(&mut self, id: Id, area: Area) -> Written {
        let node = self.tree_node(id);
        let kids = self.kids(id);
        let next = |at: usize| {
            kids.get(at)
                .map_or(node.end, |&kid| self.tree_node(kid).first)
        };
        let tries = |at: usize| next(at + 1) - self.tree_node(kids[at]).end;
        let start = self.out.len();
        let root_tries = tries(0);
        if kids.len() == 1 {
            self.node(kids[0], area.before(root_tries as usize)?)?;
            self.tries(root_tries);
            return Ok(());
        }
        let mut links = Vec::with_capacity(kids.len());
        for (at, &kid) in kids.iter().enumerate().skip(1) {
            let first = self.tree_node(kid).first;
            let notes = self.comments_before(first);
            links.extend(notes.iter().map(|&note| Link::Note(note, note.lines > 0)));
            links.push(Link::Item(kid, tries(at)));
        }
        self.node(kids[0], area.before(root_tries as usize)?)?;
        self.tries(root_tries);
        let mut ends_in_block = self.is_block_like(kids[0], start);
        let tab = STEP.saturating_sub(area.offset);
        let count = links.len();
        let mut taken = 0;
        while self.out.len() - start <= tab && !self.is_multiline(start) {
            let Some(&link @ Link::Item(..)) = links.get(taken) else {
                break;
            };
            let area = area.after(self.out.len() - start)?;
            if !self.attempt(|writer| writer.link(link, area)) {
                break;
            }
            ends_in_block = self.ends_in_closers(start);
            taken += 1;
        }
        links.drain(..taken);
        if links.is_empty() {
            return self.stays_inside(start, area);
        }
        let child = if ends_in_block {
            area.own_line()
        } else {
            area.nested()
        };
        let mut chain = Chain {
            links,
            parts: Vec::new(),
            count,
            fits_line: false,
        };
        self.middle_links(&mut chain, child)?;
        self.last_link(&mut chain, start, area, child)?;
        self.join_links(&chain, child)?;
        self.stays_inside(start, area)
    }

    fn tries(&mut self, count: u32) {
        for _ in 0..count {
            self.put(b"?");
        }
    }

    fn link(&mut self, link: Link, area: Area) -> Written {
        match link {
            Link::Item(id, tries) => {
                self.node(id, area.before(tries as usize)?)?;
                self.tries(tries);
            }
            Link::Note(comment, _) => self.comment(comment, area.margin()),
        }
        Ok(())
    }

    fn middle_links(&mut self, chain: &mut Chain, child: Area) -> Written {
        for &link in &chain.links[..chain.links.len() - 1] {
            if let Link::Item(id, tries) = link {
                let node = self.tree_node(id);
                let node = Node {
                    end: node.end + tries,
                    ..node
                };
                if self.fits(node, child) {
                    chain.parts.push(Part::Flat(node));
                    continue;
                }
            }
            let start = self.point();
            if self.link(link, child).is_err() {
                self.back(start);
                let Link::Item(id, tries) = link else {
                    return Err(TooWide);
                };
                let node = self.tree_node(id);
                self.verbatim(node.first, node.end + tries);
            }
            chain.parts.push(Part::Text(self.cut(start)));
        }
        Ok(())
    }

    /// Lays out the last link, both on the line of the chain and on its own, and keeps the
    /// better one.
    fn last_link(&mut self, chain: &mut Chain, root: usize, area: Area, child: Area) -> Written {
        let last = chain.links[chain.links.len() - 1];
        let Link::Item(id, tries) = last else {
            return Err(TooWide);
        };
        let tries = tries as usize;
        let extends = self.ends_in_closers(root);
        let mut is_one_line = !self.is_multiline(root);
        let mut widths = 0;
        for part in &chain.parts {
            widths += match part {
                Part::Flat(node) => self.node_width(*node),
                Part::Text(piece) => {
                    is_one_line &= !piece.is_multiline();
                    self.columns(&piece.text)
                }
            };
        }
        is_one_line &= chain
            .links
            .iter()
            .all(|link| matches!(link, Link::Item(..)));
        let root_width = self.last_width(root);
        let before = tries
            + if extends {
                root_width
            } else {
                root_width + widths
            };
        let limit = if chain.count == 1 {
            area.width
        } else {
            area.width.min(LIST_WIDTH)
        };
        let budget = limit.saturating_sub(before);
        is_one_line &= budget > 0;
        let own_line = child.before(area.reserved() + 2 * tries);
        let node = self.tree_node(id);
        let last_area = if is_one_line {
            area.before(2 * tries)
        } else {
            own_line
        };
        let start = self.point();
        if (is_one_line || extends)
            && let Ok(beside) = last_area.and_then(|area| area.after(before))
            && self.attempt(|writer| writer.node(id, beside))
        {
            let lines = self.breaks(start.at) + 1;
            let fits = self.first_width(start.at) + tries <= budget;
            if fits && lines >= LONG_CALL {
                chain.fits_line = is_one_line;
                chain.parts.push(Part::Text(self.cut(start)));
                return Ok(());
            }
            let overflowed = self.cut(start);
            let is_written = self.attempt(|writer| writer.node(id, own_line?));
            let is_better = is_written && (!fits || self.breaks(start.at) + 1 < lines);
            let own = self.cut(start);
            chain.fits_line = !is_better && fits && is_one_line;
            chain
                .parts
                .push(Part::Text(if is_better { own } else { overflowed }));
            return Ok(());
        }
        let area = if is_one_line || extends {
            area.before(tries)?
        } else {
            own_line?
        };
        if self.fits(node, area) {
            chain.parts.push(Part::Flat(node));
            return Ok(());
        }
        self.node(id, area)?;
        chain.parts.push(Part::Text(self.cut(start)));
        Ok(())
    }

    fn join_links(&mut self, chain: &Chain, child: Area) -> Written {
        if !chain.fits_line && self.one_line_chain {
            return Err(TooWide);
        }
        for (part, &link) in chain.parts.iter().zip(&chain.links) {
            match link {
                Link::Note(_, false) => self.put(b" "),
                _ if !chain.fits_line => self.new_line(child.margin()),
                _ => {}
            }
            match part {
                Part::Flat(node) => self.flat_node(*node),
                Part::Text(piece) => self.paste(piece),
            }
        }
        if let Some(&Link::Item(_, tries)) = chain.links.last() {
            self.tries(tries);
        }
        Ok(())
    }

    /// Fails when a line that was written since `from` is too wide.
    pub(super) fn stays_inside(&mut self, from: usize, area: Area) -> Written {
        if self.first_width(from) > area.width {
            return Err(TooWide);
        }
        if !self.is_multiline(from) {
            return Ok(());
        }
        let lines = self.out[from..].split(|&byte| byte == b'\n').skip(1);
        let is_wide = |line: &[u8]| {
            line.len() > MAX_WIDTH
                && self.columns(line) > MAX_WIDTH
                && !line.trim_ascii_start().starts_with(b"//")
        };
        if lines.into_iter().any(is_wide) {
            return Err(TooWide);
        }
        if self.last_width(from) > area.used() + area.width {
            return Err(TooWide);
        }
        Ok(())
    }
}
