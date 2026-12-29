use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};

use annotate_snippets::Renderer;
use clap::ValueEnum;

use crate::{config::read_variable, file::Line, print, readable};

/// Variables that coding agents set for the commands they run.
const AGENTS: &[&str] = &[
    "AI_AGENT",
    "ANTIGRAVITY_AGENT",
    "CLAUDECODE",
    "CODEX_CI",
    "COPILOT_CLI",
    "CURSOR_AGENT",
    "GEMINI_CLI",
    "OPENCODE",
];

/// How to print the findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Output {
    /// The code of each finding, and a count, for people
    Human,
    /// One line for each finding, for agents and programs
    Plain,
}

impl Output {
    /// Chooses what suits the reader: people read in a terminal, and nobody else does.
    pub(crate) fn for_reader() -> Self {
        Self::choose(io::stdout().is_terminal(), read_variable)
    }

    fn choose(is_terminal: bool, variable: impl Fn(&str) -> Option<String>) -> Self {
        let is_agent = AGENTS.iter().any(|name| variable(name).is_some());
        let is_dumb = variable("TERM").is_some_and(|terminal| terminal == "dumb");
        if is_terminal && !is_agent && !is_dumb {
            Self::Human
        } else {
            Self::Plain
        }
    }

    pub(crate) fn print(
        self,
        files: &[(PathBuf, Vec<Line>)],
        to: &mut impl Write,
    ) -> io::Result<()> {
        match self {
            Self::Human => readable::print(files, &renderer(), to),
            Self::Plain => print::print(files, to),
        }
    }
}

fn renderer() -> Renderer {
    let refuses_color = read_variable("NO_COLOR").is_some();
    if refuses_color || !io::stdout().is_terminal() {
        Renderer::plain()
    } else {
        Renderer::styled()
    }
}

#[cfg(test)]
mod tests {
    use super::Output;

    #[test]
    fn people_get_the_code_and_everything_else_gets_lines() {
        let choose = |is_terminal, set: &[(&str, &str)]| {
            let find = |name: &str| set.iter().find(|(other, _)| *other == name);
            Output::choose(is_terminal, |name| {
                find(name).map(|(_, value)| (*value).to_owned())
            })
        };
        let terminal = ("TERM", "xterm-256color");
        assert_eq!(choose(true, &[terminal]), Output::Human);
        assert_eq!(choose(false, &[terminal]), Output::Plain);
        assert_eq!(choose(true, &[("TERM", "dumb")]), Output::Plain);
        assert_eq!(
            choose(true, &[terminal, ("CLAUDECODE", "1")]),
            Output::Plain
        );
        assert_eq!(choose(true, &[terminal, ("AI_AGENT", "x")]), Output::Plain);
    }
}
