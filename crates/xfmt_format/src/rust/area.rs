use super::widths::Page;

/// The code does not fit in the room it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TooWide;

pub(super) type Written<T = ()> = Result<T, TooWide>;

/// The room that some code has, starting where the cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Area {
    pub(super) page: Page,
    /// Columns left on this line.
    pub(super) width: usize,
    /// The indentation of the lines that follow.
    pub(super) indent: usize,
    /// Columns past `indent` where the lines that follow align.
    pub(super) align: usize,
    /// Columns between `indent` and the cursor.
    pub(super) offset: usize,
}

impl Area {
    /// A whole line at some indentation.
    pub(super) fn line(page: Page, indent: usize) -> Self {
        Self {
            page,
            width: page.line().saturating_sub(indent),
            indent,
            align: 0,
            offset: 0,
        }
    }

    /// The line at the indentation this area has.
    pub(super) fn own_line(self) -> Self {
        let width = self.page.line().saturating_sub(self.margin());
        Self {
            width,
            offset: self.align,
            ..self
        }
    }

    /// Where a new line starts.
    pub(super) fn margin(self) -> usize {
        self.indent + self.align
    }

    /// The column of the cursor.
    pub(super) fn used(self) -> usize {
        self.indent + self.offset
    }

    /// Columns kept for what follows on the same line.
    pub(super) fn reserved(self) -> usize {
        self.page.line().saturating_sub(self.used() + self.width)
    }

    pub(super) fn whole_width(self) -> Self {
        Self {
            width: self.page.line().saturating_sub(self.margin()),
            ..self
        }
    }

    pub(super) fn after(self, columns: usize) -> Written<Self> {
        let width = self.width.checked_sub(columns).ok_or(TooWide)?;
        Ok(Self {
            width,
            offset: self.offset + columns,
            ..self
        })
    }

    pub(super) fn before(self, columns: usize) -> Written<Self> {
        let width = self.width.checked_sub(columns).ok_or(TooWide)?;
        Ok(Self { width, ..self })
    }

    /// Aligns the lines that follow with the cursor.
    pub(super) fn aligned(self) -> Self {
        Self {
            align: self.offset,
            ..self
        }
    }

    /// Drops any alignment.
    pub(super) fn block(self) -> Self {
        Self { align: 0, ..self }
    }

    /// One level deeper, with the width unchanged.
    pub(super) fn deeper(self) -> Self {
        if self.align == 0 {
            Self {
                indent: self.indent + self.page.step(),
                offset: 0,
                ..self
            }
        } else {
            Self {
                align: self.align + self.page.step(),
                offset: self.align + self.page.step(),
                ..self
            }
        }
    }

    /// One level deeper, on a line of its own.
    pub(super) fn nested(self) -> Self {
        self.deeper().whole_width()
    }
}
