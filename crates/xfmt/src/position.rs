use memchr::{memchr_iter, memrchr};

pub(crate) struct Positions<'a> {
    source: &'a [u8],
    counted_to: usize,
    line: usize,
}

impl<'a> Positions<'a> {
    pub(crate) fn new(source: &'a [u8]) -> Self {
        Self {
            source,
            counted_to: 0,
            line: 1,
        }
    }

    pub(crate) fn locate(&mut self, offset: usize) -> (usize, usize) {
        if offset < self.counted_to {
            *self = Self::new(self.source);
        }
        self.line += memchr_iter(b'\n', &self.source[self.counted_to..offset]).count();
        self.counted_to = offset;
        let before = &self.source[..offset];
        let line_start = memrchr(b'\n', before).map_or(0, |newline| newline + 1);
        let column = before[line_start..]
            .iter()
            .filter(|&&byte| byte & 0xC0 != 0x80)
            .count()
            + 1;
        (self.line, column)
    }
}

#[cfg(test)]
mod tests {
    use super::Positions;

    #[test]
    fn positions_count_lines_and_characters_in_any_order() {
        let source = "a\né # x\nb".as_bytes();
        let mut positions = Positions::new(source);
        assert_eq!(positions.locate(5), (2, 3));
        assert_eq!(positions.locate(9), (3, 1));
        assert_eq!(positions.locate(0), (1, 1));
    }
}
