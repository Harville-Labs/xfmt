use memchr::memmem;
use xfmt_syntax::{Attribute, Markup, NodeKind};

use super::layout::Space;

const KEEPING_VALUES: [&[u8]; 3] = [b"pre", b"break-spaces", b"preserve"];

/// What becomes of the space in an element, whatever is around it.
pub(super) fn space_in(source: &[u8], markup: &Markup, names: &[Vec<u8>], id: u32) -> Space {
    let node = &markup.nodes[id as usize];
    let name = &source[node.name.clone()];
    if matches!(name, b"pre" | b"textarea" | b"listing") {
        return Space::Exact;
    }
    let keeps = |attribute: &Attribute| {
        let value = attribute.value.clone().unwrap_or(0..0);
        let value = &source[value];
        match &source[attribute.name.clone()] {
            b"class" | b":class" | b"className" => {
                value.split(|&byte| !is_class_byte(byte)).any(|class| {
                    let has_name = |name: &Vec<u8>| name.strip_prefix(b".") == Some(class);
                    is_keeping_class(class) || names.iter().any(has_name)
                })
            }
            b"style" => style_keeps_space(value),
            name => {
                name.strip_prefix(b"class:").is_some_and(is_keeping_class)
                    || name == b"style:white-space"
            }
        }
    };
    if names.iter().any(|keeping| keeping == name) || markup.attributes_of(node).iter().any(keeps) {
        Space::Styled
    } else {
        Space::Joined
    }
}

fn is_class_byte(byte: u8) -> bool {
    !byte.is_ascii_whitespace() && !matches!(byte, b'"' | b'\'' | b'`' | b'{' | b'}' | b',')
}

/// Whether a class of Tailwind keeps space, as in `md:whitespace-pre-wrap`.
fn is_keeping_class(class: &[u8]) -> bool {
    if style_keeps_space(class) {
        return true;
    }
    let start = class
        .iter()
        .rposition(|&byte| byte == b':')
        .map_or(0, |at| at + 1);
    let class = &class[start..];
    let utility = class.strip_prefix(b"!").unwrap_or(class);
    utility
        .strip_prefix(b"whitespace-")
        .is_some_and(is_keeping_value)
}

fn is_keeping_value(value: &[u8]) -> bool {
    KEEPING_VALUES
        .iter()
        .any(|keeping| value.trim_ascii().starts_with(keeping))
}

/// Whether some declarations set `white-space` to a value that keeps it.
fn style_keeps_space(style: &[u8]) -> bool {
    memmem::find_iter(style, b"white-space").any(|at| {
        let rest = &style[at + b"white-space".len()..];
        let value = rest
            .strip_prefix(b"-collapse")
            .unwrap_or(rest)
            .trim_ascii_start();
        value.strip_prefix(b":").is_some_and(is_keeping_value)
    })
}

/// The classes and elements that the styles of the file itself make keep their space, with a `.`
/// before the classes.
pub(super) fn keeping_names(source: &[u8], markup: &Markup) -> Vec<Vec<u8>> {
    let mut names = Vec::new();
    for id in markup.children(0) {
        let node = &markup.nodes[id as usize];
        if node.kind != NodeKind::Element || &source[node.name.clone()] != b"style" {
            continue;
        }
        let style = &source[node.inner.clone()];
        for at in memmem::find_iter(style, b"white-space") {
            if !style_keeps_space(&style[at..]) {
                continue;
            }
            let Some(open) = style[..at].iter().rposition(|&byte| byte == b'{') else {
                continue;
            };
            let start = style[..open]
                .iter()
                .rposition(|&byte| matches!(byte, b'}' | b';' | b'{'))
                .map_or(0, |at| at + 1);
            for selector in style[start..open].split(|&byte| byte == b',') {
                names.extend(last_names(selector));
            }
        }
    }
    names
}

/// The names in the last part of a selector, which is what it applies to.
fn last_names(selector: &[u8]) -> Vec<Vec<u8>> {
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    let selector = selector.trim_ascii();
    let start = selector
        .iter()
        .rposition(|&byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'+' | b'~'))
        .map_or(0, |at| at + 1);
    let mut names = Vec::new();
    let part = &selector[start..];
    let mut at = 0;
    while at < part.len() {
        let mark = matches!(part[at], b'.' | b':' | b'#' | b'[').then_some(part[at]);
        let from = at + usize::from(mark.is_some());
        let length = part[from..].iter().take_while(|byte| is_name(byte)).count();
        let name = &part[from..from + length];
        match mark {
            Some(b'.') if length > 0 => names.push([b".", name].concat()),
            None if length > 0 => names.push(name.to_vec()),
            _ => {}
        }
        at = from + length.max(1);
    }
    names
}
