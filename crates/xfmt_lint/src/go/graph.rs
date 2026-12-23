use xfmt_format::go::At;

/// Give up on a function whose jumps need more rounds than this.
const MOST_ROUNDS: usize = 32;
/// The variables that one pass can follow, one for each bit of a set.
const MOST_VARIABLES: usize = u64::BITS as usize;
const NONE: u32 = u32::MAX;

/// What a line does with a variable.
#[derive(Debug, Clone, Copy)]
pub(super) enum Use {
    Read(u32),
    /// Sets the variable. The name to report is there if the author wrote the value.
    Set(u32, Option<At>),
}

/// Uses that always happen one after the other.
#[derive(Debug, Clone, Copy)]
struct Block {
    start: usize,
    end: usize,
    /// The last way out, which leads to the others.
    exit: u32,
    /// The variables whose values on the way in are read later.
    wanted: u64,
    /// The variables that this reads before it sets them.
    reads: u64,
    sets: u64,
}

#[derive(Debug, Clone, Copy)]
struct Exit {
    to: u32,
    next: u32,
}

/// The ways through a function.
#[derive(Default)]
pub(super) struct Graph {
    uses: Vec<Use>,
    blocks: Vec<Block>,
    exits: Vec<Exit>,
    current: u32,
    /// The bit of each variable, or 0.
    bits: Vec<u64>,
}

impl Graph {
    pub(super) fn clear(&mut self) {
        self.uses.clear();
        self.blocks.clear();
        self.exits.clear();
        self.current = self.block();
    }

    /// Adds a block that nothing leads to yet.
    pub(super) fn block(&mut self) -> u32 {
        self.blocks.push(Block {
            start: 0,
            end: 0,
            exit: NONE,
            wanted: 0,
            reads: 0,
            sets: 0,
        });
        narrow(self.blocks.len() - 1)
    }

    pub(super) fn current(&self) -> u32 {
        self.current
    }

    pub(super) fn add(&mut self, used: Use) {
        self.uses.push(used);
    }

    pub(super) fn link(&mut self, from: u32, to: u32) {
        let exit = &mut self.blocks[from as usize].exit;
        let next = std::mem::replace(exit, narrow(self.exits.len()));
        self.exits.push(Exit { to, next });
    }

    pub(super) fn leave_for(&mut self, to: u32) {
        self.link(self.current, to);
    }

    /// Goes on in another block. Each block can be started once.
    pub(super) fn start(&mut self, block: u32) {
        let at = self.uses.len();
        self.blocks[self.current as usize].end = at;
        self.blocks[block as usize].start = at;
        self.blocks[block as usize].end = at;
        self.current = block;
    }

    /// Goes on with code that nothing leads to, as after a `return`.
    pub(super) fn start_unreachable(&mut self) {
        let block = self.block();
        self.start(block);
    }

    /// Calls `report` with each value that nothing reads. `is_followed` says which variables can be
    /// judged by these uses alone.
    pub(super) fn find_unread(
        &mut self,
        count: usize,
        is_followed: impl Fn(u32) -> bool,
        mut report: impl FnMut(At),
    ) {
        self.blocks[self.current as usize].end = self.uses.len();
        if !self.give_bits(count, is_followed) {
            return;
        }
        self.sum_up();
        if !self.settle() {
            return;
        }
        let bits = &self.bits;
        for block in &self.blocks {
            let mut wanted = self.wanted_after(block);
            for used in self.uses[block.start..block.end].iter().rev() {
                match *used {
                    Use::Read(variable) => wanted |= bits[variable as usize],
                    Use::Set(variable, at) => {
                        let bit = bits[variable as usize];
                        if let Some(at) = at
                            && bit & !wanted != 0
                        {
                            report(at);
                        }
                        wanted &= !bit;
                    }
                }
            }
        }
    }

    /// Gives a bit to each variable that is worth following, and returns whether there is one.
    fn give_bits(&mut self, variables: usize, is_followed: impl Fn(u32) -> bool) -> bool {
        self.bits.clear();
        self.bits.resize(variables, 0);
        let mut count = 0;
        for used in &self.uses {
            if let Use::Set(variable, Some(_)) = *used
                && count < MOST_VARIABLES
                && self.bits[variable as usize] == 0
                && is_followed(variable)
            {
                self.bits[variable as usize] = 1 << count;
                count += 1;
            }
        }
        count > 0
    }

    fn sum_up(&mut self) {
        let bits = &self.bits;
        for block in &mut self.blocks {
            for used in &self.uses[block.start..block.end] {
                match *used {
                    Use::Read(variable) => block.reads |= bits[variable as usize] & !block.sets,
                    Use::Set(variable, _) => block.sets |= bits[variable as usize],
                }
            }
            block.wanted = block.reads;
        }
    }

    /// Finds what each block wants, and returns whether that came to an end.
    fn settle(&mut self) -> bool {
        for _ in 0..MOST_ROUNDS {
            let mut has_changed = false;
            for index in (0..self.blocks.len()).rev() {
                let block = self.blocks[index];
                let wanted = block.reads | (self.wanted_after(&block) & !block.sets);
                has_changed |= wanted != block.wanted;
                self.blocks[index].wanted = wanted;
            }
            if !has_changed {
                return true;
            }
        }
        false
    }

    fn wanted_after(&self, block: &Block) -> u64 {
        let mut wanted = 0;
        let mut exit = block.exit;
        while let Some(found) = self.exits.get(exit as usize) {
            wanted |= self.blocks[found.to as usize].wanted;
            exit = found.next;
        }
        wanted
    }
}

fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(NONE)
}
