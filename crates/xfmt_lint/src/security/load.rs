use std::ops::Range;

use memchr::memmem;

use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan};

const YAML: &str =
    "This YAML loader can run code that the file names. Use `yaml.safe_load(...)` instead.";
const TORCH: &str = "This checkpoint can run code when it loads. Pass `weights_only=True` and save a `state_dict`, or use `safetensors`.";
const NUMPY: &str = "This array file can run code when it loads. Drop `allow_pickle=True`, and save plain numbers and text.";
const UNPICKLED: &str = "Loading this runs any code that someone put into the data. Save it as JSON or in SQLite instead.";
const PICKLES: &[&[u8]] = &[
    b"pickle",
    b"_pickle",
    b"cPickle",
    b"pkl",
    b"dill",
    b"cloudpickle",
    b"marshal",
];
const PICKLE: &str = "Unpickling data from the network lets the sender run code here. Send JSON and read it with `json.loads(...)`.";
const FROM_NETWORK: &[&[u8]] = &[
    b"requests.get(",
    b"requests.post(",
    b"httpx.get(",
    b"urlopen(",
    b".recv(",
    b"request.data",
    b"request.body",
    b"request.get_data(",
    b"request.files",
    b"request.cookies",
    b"request.form",
];

impl Scan<'_> {
    pub(super) fn check_load(&mut self, index: usize, code: Code) {
        if self.language != Language::Python {
            return;
        }
        match code {
            word::LOAD | word::LOADS => {
                if self.is_in(index, &[b"yaml"]) && self.loads_any_yaml(index + 1) {
                    self.report(Rule::UnsafeLoad, index, YAML);
                }
                if self.is_in(index, PICKLES) && self.code(index + 1).is(b'(') {
                    if self.reads_network(index + 1) {
                        self.report(Rule::UnsafeLoad, index, PICKLE);
                    } else if !self.writes_with(self.text(index - 2)) {
                        self.report(Rule::UnsafeLoad, index, UNPICKLED);
                    }
                }
            }
            word::SHELVE if self.opens_to_read(index) => {
                self.report(Rule::UnsafeLoad, index, UNPICKLED);
            }
            word::UNSAFE_LOAD if self.is_in(index, &[b"yaml"]) => {
                self.report(Rule::UnsafeLoad, index, YAML);
            }
            word::WEIGHTS_ONLY if self.is_set(index, word::FALSE) => {
                self.report_in_call(index, &[b"torch"], TORCH);
            }
            word::ALLOW_PICKLE if self.is_set(index, word::TRUE) => {
                self.report_in_call(index, &[b"np", b"numpy"], NUMPY);
            }
            _ => {}
        }
    }

    pub(super) fn is_set(&self, index: usize, value: Code) -> bool {
        self.code(index + 1).is(b'=') && self.code(index + 2) == value
    }

    fn report_in_call(&mut self, index: usize, modules: &[&[u8]], message: &'static str) {
        let Some(open) = self.enclosing(index) else {
            return;
        };
        if open > 0 && self.code(open - 1) == word::LOAD && self.is_in(open - 1, modules) {
            self.report(Rule::UnsafeLoad, index, message);
        }
    }

    fn loads_any_yaml(&self, open: usize) -> bool {
        if memmem::find(self.source, b"import yaml").is_none() {
            return false;
        }
        let arguments = self.arguments(open);
        let loader = arguments
            .iter()
            .skip(1)
            .find(|argument| {
                argument
                    .name
                    .is_none_or(|name| self.text(name) == b"Loader")
            })
            .map(|argument| &self.source[self.bytes(&argument.value)]);
        match loader {
            None => arguments.len() == 1 && !self.code(open + 1).is(b'*'),
            Some(loader) => matches!(
                loader,
                b"yaml.Loader" | b"yaml.UnsafeLoader" | b"yaml.CLoader" | b"yaml.CUnsafeLoader"
            ),
        }
    }

    /// Whether the file also saves with the module, so that it may well load what it wrote itself.
    fn writes_with(&mut self, module: &[u8]) -> bool {
        let (source, tokens) = (self.source, self.tokens);
        let writers = self.writers.get_or_insert_with(|| {
            let text = |index: usize| tokens.get(index).map_or(&b""[..], |it| it.text(source));
            let dumps = |index: usize| matches!(text(index + 2), b"dump" | b"dumps");
            let modules = PICKLES.iter().copied();
            let is_used = |module: &&[u8]| {
                (0..tokens.len()).any(|index| dumps(index) && text(index) == *module)
            };
            modules.filter(is_used).collect()
        });
        writers.contains(&module)
    }

    /// Whether this is `shelve.open(path, "r")`, which only reads what something else saved.
    fn opens_to_read(&self, index: usize) -> bool {
        self.code(index + 1).is(b'.')
            && self.code(index + 2) == word::OPEN
            && self
                .arguments(index + 3)
                .iter()
                .any(|argument| self.literal(argument.value.start) == Some(b"r"))
    }

    fn reads_network(&self, open: usize) -> bool {
        let Some(argument) = self.first_argument(open) else {
            return false;
        };
        let is_network = |tokens: &Range<usize>| {
            let text = &self.source[self.bytes(tokens)];
            FROM_NETWORK
                .iter()
                .any(|source| memmem::find(text, source).is_some())
        };
        is_network(&argument)
            || (argument.len() == 1
                && self
                    .assigned(argument.start, self.text(argument.start))
                    .is_some_and(|value| is_network(&value)))
    }
}
