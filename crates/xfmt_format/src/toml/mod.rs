mod align;
mod class;
mod document;
mod reader;
mod settled;
mod value;
mod verify;

pub(crate) use document::Document;

/// The spaces an item of a broken array is indented by.
const INDENT: usize = 2;
const WIDTH: usize = 100;
const MAX_DEPTH: usize = 128;
