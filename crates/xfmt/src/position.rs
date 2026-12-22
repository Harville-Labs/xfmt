use memchr::{memchr_iter, memrchr};

pub(crate) struct Positions<'a> {
    source: &'a [u8],
    counted_to: usize,
    line: usize,
    column: usize,
}

impl<'a> Positions<'a> {
    pub(crate) fn new(source: &'a [u8]) -> Self {
        Self {
            source,
            counted_to: 0,
            line: 1,
            column: 1,
        }
    }

    pub(crate) fn locate(&mut self, offset: usize) -> (usize, usize) {
        if offset < self.counted_to {
            *self = Self::new(self.source);
        }
        let mut uncounted = &self.source[self.counted_to..offset];
        if let Some(newline) = memrchr(b'\n', uncounted) {
            self.line += memchr_iter(b'\n', uncounted).count();
            self.column = 1;
            uncounted = &uncounted[newline + 1..];
        }
        self.column += uncounted
            .iter()
            .filter(|&&byte| byte & 0xC0 != 0x80)
            .count();
        self.counted_to = offset;
        (self.line, self.column)
    }
}

#[cfg(test)]
mod tests {
    use super::Positions;

    #[test]
    fn positions_count_lines_and_characters_in_any_order() {
        let source = "a\né # x\nb".as_bytes();
        let mut positions = Positions::new(source);
        assert_eq!(positions.locate(2), (2, 1));
        assert_eq!(positions.locate(5), (2, 3));
        assert_eq!(positions.locate(7), (2, 5));
        assert_eq!(positions.locate(9), (3, 1));
        assert_eq!(positions.locate(0), (1, 1));
    }
}
