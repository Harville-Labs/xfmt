use crate::Widths;

/// The width that rustfmt's other widths are meant for.
const USUAL_LINE: usize = 100;

/// The two settings that every `Area` carries along, in half the space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Page {
    line: u32,
    step: u32,
}

impl Page {
    /// The widest line.
    pub(super) fn line(self) -> usize {
        self.line as usize
    }

    /// How far one level is indented.
    pub(super) fn step(self) -> usize {
        self.step as usize
    }
}

/// The widest that each kind of code may be on one line. Like rustfmt, it grows with the line, but
/// stays the same when the line is narrower than usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Limits {
    pub(super) page: Page,
    /// The arguments of a call, the items of an array, and a chain.
    pub(super) list: usize,
    /// The fields of a struct literal or pattern.
    pub(super) fields: usize,
    /// The fields of an enum variant.
    pub(super) variant: usize,
    /// `if a { b } else { c }`
    pub(super) if_else: usize,
    /// `let a = b else { c };`
    pub(super) let_else: usize,
    /// The arguments in an attribute.
    pub(super) attribute: usize,
}

impl Limits {
    pub(super) fn new(widths: Widths) -> Self {
        let tenths = ((widths.line * 10 + USUAL_LINE / 2) / USUAL_LINE).max(10);
        let scaled = |usual: usize| (usual * tenths + 5) / 10;
        Self {
            page: Page {
                line: widths.line as u32,
                step: widths.indent as u32,
            },
            list: scaled(60),
            fields: scaled(18),
            variant: scaled(35),
            if_else: scaled(50),
            let_else: scaled(50),
            attribute: scaled(70),
        }
    }
}
