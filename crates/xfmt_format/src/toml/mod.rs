mod class;
mod document;
mod mistakes;
mod reader;
mod settled;
mod value;
mod verify;

pub(crate) use document::Document;
pub(crate) use mistakes::find_mistakes;

/// The spaces an item of a broken array is indented by.
const INDENT: usize = 2;
const WIDTH: usize = 100;
const MAX_DEPTH: usize = 128;
