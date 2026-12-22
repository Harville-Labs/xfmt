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

const INDENT: usize = 2;
const WIDTH: usize = 100;
const MAX_DEPTH: usize = 128;
