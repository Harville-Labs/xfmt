mod document;
mod flat;
mod mistakes;
mod reader;
mod verify;

pub(crate) use document::Document;
pub(crate) use mistakes::find_mistakes;

const USUAL_INDENT: usize = 2;
const MAX_DEPTH: usize = 256;
const BYTE_ORDER_MARK: &[u8] = "\u{feff}".as_bytes();
