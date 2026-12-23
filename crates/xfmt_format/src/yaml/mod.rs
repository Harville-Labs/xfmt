mod event;
mod flow;
mod mistakes;
mod parse;
mod reader;
mod scalar;
mod stream;
mod value;
mod verify;
mod write;

pub(crate) use stream::Stream;

const USUAL_INDENT: usize = 2;
/// The columns that a `-` and the space after it take.
const DASH_WIDTH: usize = 2;
const MAX_DEPTH: usize = 128;
