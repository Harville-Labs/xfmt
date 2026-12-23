mod atom;
mod document;
mod lex;
mod mistakes;
mod params;
mod selector;
mod statement;
mod value;
mod verify;
mod words;

pub(crate) use document::Document;
pub(crate) use mistakes::find_mistakes;
pub use statement::{End, Piece, PieceKind, Sheet};

const USUAL_INDENT: usize = 2;
const MAX_DEPTH: usize = 64;
const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();
