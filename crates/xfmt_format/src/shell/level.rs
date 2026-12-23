/// The indentation level, which grows by one at most between two lines, no matter how much one line
/// opens.
#[derive(Default)]
pub(super) struct Levels {
    current: usize,
    /// The level of the line being written.
    used: usize,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    None,
    Own,
    /// It took over the level that the step below added.
    Borrowed,
}

impl Levels {
    /// Whether a new line would be indented differently than the one being written.
    pub(super) fn is_changed(&self) -> bool {
        self.used != self.current
    }

    /// Returns the level for a new line.
    pub(super) fn use_current(&mut self) -> usize {
        self.used = self.current;
        self.current
    }

    /// Whether the line being written is indented more than a new one would be.
    pub(super) fn is_deeper(&self) -> bool {
        self.used > self.current
    }

    pub(super) fn push(&mut self) {
        let step = match self.steps.last_mut() {
            Some(below) if self.current > self.used => {
                if *below == Step::None {
                    Step::None
                } else {
                    *below = Step::None;
                    Step::Borrowed
                }
            }
            _ => {
                self.current += 1;
                Step::Own
            }
        };
        self.steps.push(step);
    }

    /// Takes back the level that the last step added, before that step ends.
    pub(super) fn give_up(&mut self) {
        self.pop();
        self.steps.push(Step::None);
    }

    pub(super) fn pop(&mut self) {
        let step = self.steps.pop().unwrap_or(Step::None);
        if step == Step::None {
            return;
        }
        if step == Step::Borrowed
            && self.used < self.current
            && let Some(below) = self.steps.last_mut()
        {
            *below = Step::Own;
            return;
        }
        self.current -= 1;
    }
}
