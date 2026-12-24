use xfmt_format::shell::{Kind, Script, Token};

/// Part of a command, with its quotes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Word {
    pub(super) start: usize,
    pub(super) end: usize,
    /// A redirection reads or writes it, so the command doesn't get it.
    pub(super) is_target: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    Simple,
    /// `[[ ... ]]`.
    Test,
    /// `((...))`.
    Arithmetic,
    /// The name and the list of a `for` or `select`.
    Loop,
    /// The value that a `case` looks at.
    Case,
    /// The patterns of one branch of a `case`.
    Pattern,
    /// The name of a function.
    Function,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    None,
    And,
    Or,
    Pipe,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Body,
    If,
    Loop,
    /// What `while` or `until` does again and again.
    Repeated,
    Branches,
    Array,
}

#[derive(Debug, Clone)]
pub(super) struct Command {
    pub(super) form: Form,
    pub(super) start: usize,
    pub(super) words: std::ops::Range<usize>,
    pub(super) before: Link,
    pub(super) after: Link,
    pub(super) is_negated: bool,
    pub(super) place: Place,
    /// The list of commands that this one is in.
    pub(super) block: usize,
    /// Its place in that list. The parts of `a && b` share one.
    pub(super) statement: usize,
}

#[derive(Default)]
pub(super) struct Commands {
    pub(super) list: Vec<Command>,
    pub(super) words: Vec<Word>,
    /// The last statement of each block.
    pub(super) ends: Vec<usize>,
    frames: Vec<Frame>,
}

struct Frame {
    place: Place,
    block: usize,
    statement: usize,
    form: Option<Form>,
    start: usize,
    before: Link,
    is_negated: bool,
    next_is_target: bool,
    is_in_test: bool,
    words: Vec<Word>,
}

impl Commands {
    pub(super) fn read(&mut self, script: &Script) {
        self.list.clear();
        self.words.clear();
        self.ends.clear();
        for tokens in [&script.tokens, &script.quoted] {
            self.frames.clear();
            self.open(Place::Body);
            for token in tokens {
                self.token(token);
            }
            while !self.frames.is_empty() {
                self.close();
            }
        }
        self.list.sort_by_key(|command| command.start);
    }

    fn token(&mut self, token: &Token) {
        if token.starts_command() && token.kind != Kind::Comment {
            self.finish(Link::None);
            self.next_statement();
        }
        match token.kind {
            Kind::Word | Kind::ArithmeticExpansion => self.word(token),
            Kind::Arithmetic => self.arithmetic(token),
            Kind::Redirect | Kind::HeredocRedirect => {
                self.begin(Form::Simple, token);
                self.expect_target();
            }
            Kind::And => self.link(Link::And),
            Kind::Or => self.link(Link::Or),
            Kind::Pipe => self.link(Link::Pipe),
            Kind::Background => self.link(Link::Background),
            Kind::Not => self.negate(),
            Kind::If => self.open(Place::If),
            Kind::While | Kind::Until => self.open(Place::Loop),
            Kind::Then | Kind::Do => {
                self.finish(Link::None);
                let is_loop = self
                    .frames
                    .last()
                    .is_some_and(|frame| frame.place == Place::Loop);
                self.close_if(&[Place::If, Place::Loop]);
                self.open(if is_loop {
                    Place::Repeated
                } else {
                    Place::Body
                });
            }
            Kind::Elif => {
                self.close();
                self.open(Place::If);
            }
            Kind::Else => {
                self.close();
                self.open(Place::Body);
            }
            Kind::PatternClose => {
                self.finish(Link::None);
                self.open(Place::Body);
            }
            Kind::BraceOpen | Kind::SubshellOpen => {
                self.finish(Link::None);
                self.open(Place::Body);
            }
            Kind::Fi
            | Kind::Done
            | Kind::BraceClose
            | Kind::SubshellClose
            | Kind::BranchEnd
            | Kind::Esac => self.close(),
            Kind::SubstitutionOpen => {
                self.word(token);
                self.open(Place::Body);
            }
            Kind::ArrayOpen => self.open(Place::Array),
            Kind::SubstitutionClose | Kind::ArrayClose => {
                self.close();
                self.extend(token.end());
            }
            Kind::For | Kind::Select => self.begin(Form::Loop, token),
            Kind::Case => self.begin(Form::Case, token),
            Kind::In => self.start_of_list(),
            Kind::TestOpen => {
                self.begin(Form::Test, token);
                self.set_in_test(true);
            }
            Kind::TestClose => self.set_in_test(false),
            Kind::Function => self.begin(Form::Function, token),
            Kind::Parentheses => self.name_function(),
            Kind::Comment
            | Kind::HeredocBody
            | Kind::PatternOpen
            | Kind::PatternOr
            | Kind::TestParenthesisOpen
            | Kind::TestParenthesisClose => {}
        }
    }

    fn open(&mut self, place: Place) {
        self.frames.push(Frame {
            place,
            block: self.ends.len(),
            statement: 0,
            form: None,
            start: 0,
            before: Link::None,
            is_negated: false,
            next_is_target: false,
            is_in_test: false,
            words: Vec::new(),
        });
        self.ends.push(0);
    }

    fn close(&mut self) {
        self.finish(Link::None);
        if let Some(frame) = self.frames.pop() {
            self.ends[frame.block] = frame.statement;
        }
    }

    fn close_if(&mut self, places: &[Place]) {
        if self
            .frames
            .last()
            .is_some_and(|frame| places.contains(&frame.place))
        {
            self.close();
        }
    }

    fn begin(&mut self, form: Form, token: &Token) {
        if let Some(frame) = self.frames.last_mut()
            && frame.form.is_none()
        {
            let is_pattern = frame.place == Place::Branches && form == Form::Simple;
            frame.form = Some(if is_pattern { Form::Pattern } else { form });
            frame.start = token.start();
        }
    }

    fn word(&mut self, token: &Token) {
        self.begin(Form::Simple, token);
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        if token.is_glued()
            && let Some(last) = frame.words.last_mut()
        {
            last.end = token.end();
            return;
        }
        while frame
            .words
            .last()
            .is_some_and(|last| last.start >= token.start())
        {
            frame.words.pop();
        }
        frame.start = frame.start.min(token.start());
        frame.words.push(Word {
            start: token.start(),
            end: token.end(),
            is_target: std::mem::take(&mut frame.next_is_target),
        });
    }

    fn arithmetic(&mut self, token: &Token) {
        self.begin(Form::Arithmetic, token);
        self.word(token);
    }

    fn extend(&mut self, end: usize) {
        if let Some(last) = self
            .frames
            .last_mut()
            .and_then(|frame| frame.words.last_mut())
        {
            last.end = end;
        }
    }

    fn expect_target(&mut self) {
        if let Some(frame) = self.frames.last_mut() {
            frame.next_is_target = true;
        }
    }

    fn set_in_test(&mut self, is_in_test: bool) {
        if let Some(frame) = self.frames.last_mut() {
            frame.is_in_test = is_in_test;
        }
    }

    fn negate(&mut self) {
        if let Some(frame) = self.frames.last_mut()
            && frame.form.is_none()
        {
            frame.is_negated = true;
        }
    }

    fn next_statement(&mut self) {
        if let Some(frame) = self.frames.last_mut() {
            frame.statement += 1;
            frame.before = Link::None;
            frame.is_negated = false;
        }
    }

    fn start_of_list(&mut self) {
        let form = self.frames.last().and_then(|frame| frame.form);
        if form == Some(Form::Case) {
            self.finish(Link::None);
            self.open(Place::Branches);
        }
    }

    fn name_function(&mut self) {
        if let Some(frame) = self.frames.last_mut() {
            frame.form = Some(Form::Function);
        }
        self.finish(Link::None);
    }

    fn link(&mut self, link: Link) {
        if self.frames.last().is_some_and(|frame| frame.is_in_test) {
            return;
        }
        self.finish(link);
        if let Some(frame) = self.frames.last_mut() {
            frame.before = link;
            frame.is_negated = false;
        }
    }

    fn finish(&mut self, after: Link) {
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        let Some(form) = frame.form.take() else {
            return;
        };
        frame.next_is_target = false;
        let first = self.words.len();
        self.words.append(&mut frame.words);
        self.list.push(Command {
            form,
            start: frame.start,
            words: first..self.words.len(),
            before: frame.before,
            after,
            is_negated: frame.is_negated,
            place: frame.place,
            block: frame.block,
            statement: frame.statement,
        });
    }
}
