mod class;
mod document;
mod mistakes;
mod reader;
mod settled;
mod value;
mod verify;

pub(crate) use document::Document;
pub(crate) use mistakes::find_mistakes;

const USUAL_INDENT: usize = 2;
const MAX_DEPTH: usize = 128;
