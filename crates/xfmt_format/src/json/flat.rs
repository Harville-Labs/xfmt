use xfmt_layout::display_width;

use super::reader::Reader;

/// What the items of an array are. Prettier always breaks one that holds only objects, or only
/// arrays, with more than one item each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Items {
    None,
    Objects,
    Arrays,
    Mixed,
}

#[derive(Debug, Clone, Copy)]
struct Open {
    is_array: bool,
    items: Items,
    count: usize,
}

/// Writes brackets on one line. Its buffer is reused.
#[derive(Default)]
pub(super) struct Flat {
    open: Vec<Open>,
    pub(super) line_width: usize,
}

impl Flat {
    /// Writes the brackets at the reader and moves past them, or returns `false` and changes
    /// nothing if they need several lines. It reads no more than fits on a line.
    pub(super) fn write(
        &mut self,
        reader: &mut Reader,
        column: usize,
        follows_oracle: bool,
        out: &mut Vec<u8>,
    ) -> bool {
        let (start, length) = (reader.at, out.len());
        let is_written = self
            .try_write(reader, column, follows_oracle, out)
            .is_some();
        if !is_written {
            reader.at = start;
            out.truncate(length);
        }
        is_written
    }

    fn try_write(
        &mut self,
        reader: &mut Reader,
        mut column: usize,
        follows_oracle: bool,
        out: &mut Vec<u8>,
    ) -> Option<()> {
        self.open.clear();
        loop {
            let byte = reader.peek()?;
            let length = out.len();
            if matches!(byte, b'{' | b'[') {
                reader.at += 1;
                out.push(byte);
                let newlines = reader.skip_space();
                let is_array = byte == b'[';
                if reader.peek() == Some(if is_array { b']' } else { b'}' }) {
                    reader.at += 1;
                    out.push(if is_array { b']' } else { b'}' });
                } else if newlines > 0 && !(is_array && follows_oracle) {
                    return None;
                } else {
                    self.open.push(Open {
                        is_array,
                        items: Items::None,
                        count: 0,
                    });
                    if !is_array {
                        out.push(b' ');
                        write_key(reader, out)?;
                    }
                    column += out.len() - length;
                    if column > self.line_width {
                        return None;
                    }
                    continue;
                }
                self.add_item(Items::Mixed);
            } else {
                out.extend_from_slice(reader.scalar().ok()?);
                self.add_item(Items::Mixed);
            }
            self.after_item(reader, follows_oracle, out)?;
            column += display_width(&out[length..]);
            if column + usize::from(!self.open.is_empty() || reader.has_item_after_comma())
                > self.line_width
            {
                return None;
            }
            if self.open.is_empty() {
                return Some(());
            }
        }
    }

    /// Closes the brackets that end after an item and starts the next one.
    fn after_item(
        &mut self,
        reader: &mut Reader,
        follows_oracle: bool,
        out: &mut Vec<u8>,
    ) -> Option<()> {
        while let Some(&open) = self.open.last() {
            reader.skip_space();
            let has_comma = reader.peek() == Some(b',');
            if has_comma {
                reader.at += 1;
                reader.skip_space();
            }
            let byte = reader.peek()?;
            if byte == if open.is_array { b']' } else { b'}' } {
                reader.at += 1;
                if !open.is_array {
                    out.push(b' ');
                }
                out.push(byte);
                let has_rows = open.is_array && open.count > 1 && open.items != Items::Mixed;
                if has_rows && follows_oracle {
                    return None;
                }
                self.open.pop();
                self.add_item(match open.is_array {
                    _ if open.count < 2 => Items::Mixed,
                    true => Items::Arrays,
                    false => Items::Objects,
                });
                continue;
            }
            if !has_comma {
                return None;
            }
            out.extend_from_slice(b", ");
            if !open.is_array {
                write_key(reader, out)?;
            }
            break;
        }
        Some(())
    }

    fn add_item(&mut self, kind: Items) {
        if let Some(open) = self.open.last_mut() {
            open.items = if open.count == 0 || open.items == kind {
                kind
            } else {
                Items::Mixed
            };
            open.count += 1;
        }
    }
}

fn write_key(reader: &mut Reader, out: &mut Vec<u8>) -> Option<()> {
    out.extend_from_slice(reader.key().ok()?);
    reader.skip_space();
    if reader.peek() != Some(b':') {
        return None;
    }
    reader.at += 1;
    reader.skip_space();
    out.extend_from_slice(b": ");
    Some(())
}
