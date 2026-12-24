/// How an element takes part in the lines around it, as browsers have it without any styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Display {
    #[default]
    Inline,
    InlineBlock,
    Block,
    /// A part of a table other than a cell.
    Table,
    /// Nothing in it shows.
    Hidden,
}

impl Display {
    pub(super) fn of(name: &[u8]) -> Self {
        match name {
            b"area" | b"base" | b"basefont" | b"datalist" | b"head" | b"link" | b"meta"
            | b"noembed" | b"noframes" | b"rp" | b"style" | b"title" => Self::Hidden,
            b"address" | b"article" | b"aside" | b"blockquote" | b"body" | b"center" | b"dd"
            | b"details" | b"dialog" | b"dir" | b"div" | b"dl" | b"dt" | b"fieldset"
            | b"figcaption" | b"figure" | b"footer" | b"form" | b"h1" | b"h2" | b"h3" | b"h4"
            | b"h5" | b"h6" | b"header" | b"hgroup" | b"hr" | b"html" | b"legend" | b"li"
            | b"listing" | b"main" | b"menu" | b"nav" | b"ol" | b"optgroup" | b"option" | b"p"
            | b"param" | b"plaintext" | b"pre" | b"script" | b"search" | b"section" | b"source"
            | b"summary" | b"td" | b"th" | b"track" | b"ul" | b"xmp" => Self::Block,
            b"caption" | b"col" | b"colgroup" | b"table" | b"tbody" | b"tfoot" | b"thead"
            | b"tr" => Self::Table,
            b"audio" | b"button" | b"input" | b"marquee" | b"meter" | b"object" | b"progress"
            | b"select" | b"video" => Self::InlineBlock,
            _ => Self::Inline,
        }
    }

    /// Whether space next to the element doesn't show.
    pub(super) fn is_block(self) -> bool {
        matches!(self, Self::Block | Self::Table)
    }

    /// Whether space at the ends of its content doesn't show.
    pub(super) fn trims_content(self) -> bool {
        self.is_block() || self == Self::InlineBlock
    }
}
