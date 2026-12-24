//! Answers questions about what an HCL file says.

use xfmt_format::hcl::{File, Item, ItemKind, Kind, Token};

pub(crate) struct Document<'a> {
    source: &'a [u8],
    file: File,
}

impl<'a> Document<'a> {
    /// Reads a file, or returns nothing if xfmt can't read it.
    pub(crate) fn read(source: &'a [u8]) -> Option<Self> {
        let mut file = File::default();
        file.read(source).ok()?;
        Some(Self { source, file })
    }

    pub(crate) fn blocks(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.items()
            .filter(|(_, item)| item.kind == ItemKind::Block)
    }

    pub(crate) fn attributes(&self) -> impl Iterator<Item = (usize, &Item)> {
        let items = self.items();
        items.filter(|(_, item)| item.kind == ItemKind::Attribute)
    }

    fn items(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.file.items.iter().enumerate()
    }

    /// The items directly inside a block.
    pub(crate) fn inside(&self, block: usize) -> impl Iterator<Item = (usize, &Item)> {
        let end = self.file.items[block].end;
        let after = self.items().skip(block + 1);
        after
            .take_while(move |(_, item)| item.name < end)
            .filter(move |(_, item)| item.parent == Some(block))
    }

    pub(crate) fn attribute(&self, block: usize, name: &[u8]) -> Option<&Item> {
        let mut inside = self.inside(block).map(|(_, item)| item);
        inside.find(|item| item.kind == ItemKind::Attribute && self.name(item) == name)
    }

    pub(crate) fn parent(&self, item: &Item) -> Option<&Item> {
        item.parent.map(|parent| &self.file.items[parent])
    }

    pub(crate) fn name(&self, item: &Item) -> &'a [u8] {
        self.text(item.name)
    }

    pub(crate) fn text(&self, token: usize) -> &'a [u8] {
        let token = self.file.tokens.get(token);
        token.map_or(&b""[..], |token| token.text(self.source))
    }

    pub(crate) fn start(&self, token: usize) -> usize {
        self.file.tokens.get(token).map_or(0, Token::start)
    }

    /// The labels of a block without their quotes, and their tokens.
    pub(crate) fn labels(&self, block: &Item) -> impl Iterator<Item = (usize, &'a [u8])> {
        let tokens = block.name + 1..block.open;
        tokens
            .filter(|&at| matches!(self.file.tokens[at].kind, Kind::Text | Kind::Name))
            .map(|at| (at, self.text(at)))
    }

    /// The tokens of a value, without comments and line breaks.
    pub(crate) fn value(&self, item: &Item) -> impl Iterator<Item = (usize, Kind)> {
        let tokens = self.file.tokens.iter().enumerate();
        let tokens = tokens.take(item.end).skip(item.open);
        tokens
            .map(|(at, token)| (at, token.kind))
            .filter(|(_, kind)| !matches!(kind, Kind::Comment | Kind::Newline))
    }

    /// The text of a value that is one string without variables.
    pub(crate) fn string(&self, item: &Item) -> Option<&'a [u8]> {
        let mut value = self.value(item);
        let kinds = [value.next()?, value.next()?, value.next()?];
        let is_string = matches!(
            kinds.map(|(_, kind)| kind),
            [Kind::OpenQuote, Kind::Text, Kind::CloseQuote]
        );
        (is_string && value.next().is_none()).then(|| self.text(kinds[1].0))
    }

    /// The one word or number that a value is.
    pub(crate) fn word(&self, item: &Item) -> Option<&'a [u8]> {
        let mut value = self.value(item);
        let (at, kind) = value.next()?;
        let is_word = matches!(kind, Kind::Name | Kind::Number) && value.next().is_none();
        is_word.then(|| self.text(at))
    }
}
