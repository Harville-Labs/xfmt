const BLOCKS: [&[u8]; 34] = [
    b"address",
    b"article",
    b"aside",
    b"blockquote",
    b"details",
    b"dialog",
    b"dd",
    b"div",
    b"dl",
    b"dt",
    b"fieldset",
    b"figcaption",
    b"figure",
    b"footer",
    b"form",
    b"h1",
    b"h2",
    b"h3",
    b"h4",
    b"h5",
    b"h6",
    b"header",
    b"hgroup",
    b"hr",
    b"li",
    b"main",
    b"menu",
    b"nav",
    b"ol",
    b"p",
    b"pre",
    b"section",
    b"table",
    b"ul",
];

/// Whether an element starts on a line of its own, so that space around it doesn't show.
pub(super) fn is_block(name: &[u8]) -> bool {
    BLOCKS.contains(&name)
}

/// Whether a tag stands for an HTML element, not for a component or a part of Svelte.
pub(super) fn is_html(name: &[u8]) -> bool {
    !is_component(name) && !name.contains(&b':') && name != b"slot"
}

pub(super) fn is_component(name: &[u8]) -> bool {
    name.first().is_some_and(u8::is_ascii_uppercase) || name.contains(&b'.')
}
