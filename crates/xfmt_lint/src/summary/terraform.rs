//! Which names a Terraform file sets and uses. Files in one folder share them.

use std::collections::HashSet;

use xfmt_format::hcl::{Item, Kind};

use super::{Script, Spot, Spots, cut};
use crate::hcl::Document;

/// Something that a file sets or uses, such as `var.region` or `aws_vpc.main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub name: String,
    pub spot: Spot,
}

#[derive(Debug, Clone, Default)]
pub struct Terraform {
    pub set: Vec<Address>,
    pub used: Vec<Address>,
    /// Whether xfmt can't read the file, so it may set or use anything.
    pub is_unclear: bool,
}

impl Terraform {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.used.is_empty() && !self.is_unclear
    }

    pub(super) fn cut(&mut self) {
        cut(&mut self.set);
        cut(&mut self.used);
    }
}

pub(super) fn read(script: Script, found: &mut Terraform) {
    if script.path.extension().is_none_or(|ending| ending != "tf") {
        return;
    }
    let Some(document) = Document::read(script.source) else {
        found.is_unclear = true;
        return;
    };
    let mut spots = Spots::new(script.source, script.start);
    for (index, block) in document.blocks() {
        if document.name(block) == b"locals" && block.parent.is_none() {
            for (_, item) in document.inside(index) {
                found.set.push(Address {
                    name: join(&[b"local", document.name(item)]),
                    spot: spots.locate(document.start(item.name)),
                });
            }
        } else if let Some(name) = name_set_by(&document, block) {
            let spot = spots.locate(document.start(block.name));
            found.set.push(Address { name, spot });
        }
    }
    let bound = bound_names(&document);
    for (_, item) in document.attributes() {
        if !may_name_others(&document, item) {
            continue;
        }
        let value: Vec<_> = document.value(item).collect();
        for (at, _) in value.iter().enumerate() {
            let is_start = at == 0 || value[at - 1].1 != Kind::Dot;
            if let Some(name) = is_start
                .then(|| reference(&document, &value[at..]))
                .flatten()
                && !bound.contains(document.text(value[at].0))
            {
                let spot = spots.locate(document.start(value[at].0));
                found.used.push(Address { name, spot });
            }
        }
    }
}

/// The address that a block at the top of a file gives a meaning to.
fn name_set_by(document: &Document, block: &Item) -> Option<String> {
    let parent = document.parent(block);
    let kind = document.name(block);
    let is_checked = kind == b"data" && parent.is_some_and(|it| document.name(it) == b"check");
    if parent.is_some() && !is_checked {
        return None;
    }
    let labels: Vec<&[u8]> = document.labels(block).map(|(_, label)| label).collect();
    match (kind, &labels[..]) {
        (b"variable", [name]) => Some(join(&[b"var", name])),
        (b"output" | b"module", [name]) => Some(join(&[kind, name])),
        (b"resource", [kind, name]) => Some(join(&[kind, name])),
        (b"data", [of, name]) => Some(join(&[kind, of, name])),
        _ => None,
    }
}

/// Whether the names in a value have to exist now. `ignore_changes` lists attributes, and `moved`
/// tells of names that are gone.
fn may_name_others(document: &Document, item: &Item) -> bool {
    let block = document.parent(item).map(|block| document.name(block));
    !matches!(block, Some(b"moved" | b"removed" | b"import"))
        && !matches!(
            document.name(item),
            b"ignore_changes" | b"provider" | b"providers"
        )
}

/// The names that a `for` or a `dynamic` block gives a meaning to.
fn bound_names<'a>(document: &Document<'a>) -> HashSet<&'a [u8]> {
    let mut names = HashSet::new();
    for (index, block) in document.blocks() {
        if document.name(block) == b"dynamic" {
            names.extend(document.labels(block).map(|(_, label)| label));
            let iterator = document.attribute(index, b"iterator");
            names.extend(iterator.and_then(|iterator| document.word(iterator)));
        }
    }
    for (_, item) in document.attributes() {
        let mut value = document.value(item);
        while let Some((at, kind)) = value.next() {
            if kind == Kind::Name && document.text(at) == b"for" {
                let named = value
                    .by_ref()
                    .take_while(|(at, _)| document.text(*at) != b"in");
                names.extend(named.map(|(at, _)| document.text(at)));
            }
        }
    }
    names
}

/// Reads an address such as `var.a` or `data.aws_ami.b` at the start of some tokens.
fn reference(document: &Document, tokens: &[(usize, Kind)]) -> Option<String> {
    let part = |index: usize| {
        let is_joined = index == 0 || tokens.get(index * 2 - 1)?.1 == Kind::Dot;
        let &(at, kind) = tokens.get(index * 2)?;
        (is_joined && kind == Kind::Name).then(|| document.text(at))
    };
    let (first, second) = (part(0)?, part(1)?);
    match first {
        b"var" | b"local" | b"module" => Some(join(&[first, second])),
        b"data" => Some(join(&[first, second, part(2)?])),
        _ if first.contains(&b'_') => Some(join(&[first, second])),
        _ => None,
    }
}

fn join(parts: &[&[u8]]) -> String {
    String::from_utf8_lossy(&parts.join(&b'.')).into_owned()
}
