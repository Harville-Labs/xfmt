mod atom;
mod document;
mod lex;
mod params;
mod selector;
mod statement;
mod value;
mod verify;
mod words;

pub(crate) use document::Document;

const INDENT: usize = 2;
const WIDTH: usize = 100;
const MAX_DEPTH: usize = 64;
const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();
