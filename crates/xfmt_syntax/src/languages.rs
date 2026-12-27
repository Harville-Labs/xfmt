use std::path::Path;

use crate::{Block, Dialect, Framework, Grammar, LuaDialect, Notation, Quote, Syntax};

const fn line(delimiter: &'static str) -> Quote {
    Quote {
        delimiter,
        escapes: true,
        multiline: false,
    }
}

const fn multiline(delimiter: &'static str) -> Quote {
    Quote {
        delimiter,
        escapes: true,
        multiline: true,
    }
}

const fn raw(delimiter: &'static str) -> Quote {
    Quote {
        delimiter,
        escapes: false,
        multiline: true,
    }
}

const fn block(open: &'static str, close: &'static str) -> Block {
    Block {
        open,
        close,
        nests: false,
    }
}

const fn nested(open: &'static str, close: &'static str) -> Block {
    Block {
        open,
        close,
        nests: true,
    }
}

const C_BLOCK: &[Block] = &[block("/*", "*/")];
const C_NESTED: &[Block] = &[nested("/*", "*/")];
const C_QUOTES: &[Quote] = &[line("\""), line("'")];
const JSON_QUOTES: &[Quote] = &[line("\"")];
const TRIPLE_QUOTES: &[Quote] = &[multiline("\"\"\""), line("\""), line("'")];
const SCRIPT_QUOTES: &[Quote] = &[line("\""), line("'"), multiline("`")];
const SHELL_QUOTES: &[Quote] = &[multiline("\""), raw("'")];

const BASE: Syntax = Syntax {
    name: "",
    extensions: &[],
    filenames: &[],
    beginnings: &[],
    endings: &[],
    line_comments: &[],
    blocks: &[],
    quotes: &[],
    grammar: Grammar::Plain,
    line_limit_applies: true,
    trims_whitespace: true,
};

const fn c_like(
    name: &'static str,
    extensions: &'static [&'static str],
    grammar: Grammar,
) -> Syntax {
    Syntax {
        name,
        extensions,
        line_comments: &["//"],
        blocks: C_BLOCK,
        quotes: C_QUOTES,
        grammar,
        ..BASE
    }
}

const fn ecmascript(extensions: &'static [&'static str], dialect: Dialect) -> Syntax {
    Syntax {
        quotes: SCRIPT_QUOTES,
        ..c_like("TypeScript", extensions, Grammar::EcmaScript(dialect))
    }
}

const fn component(
    name: &'static str,
    extensions: &'static [&'static str],
    framework: Framework,
) -> Syntax {
    Syntax {
        name,
        extensions,
        grammar: Grammar::Component(framework),
        line_limit_applies: false,
        trims_whitespace: false,
        ..BASE
    }
}

const fn json(notation: Notation) -> Syntax {
    Syntax {
        name: "JSON",
        line_comments: &["//"],
        blocks: C_BLOCK,
        quotes: JSON_QUOTES,
        grammar: Grammar::Json(notation),
        line_limit_applies: false,
        trims_whitespace: false,
        ..BASE
    }
}

const TERRAFORM: Syntax = Syntax {
    name: "Terraform",
    extensions: &["tf", "tfvars"],
    line_comments: &["#", "//"],
    blocks: C_BLOCK,
    quotes: &[line("\"")],
    grammar: Grammar::Hcl,
    ..BASE
};

const LUAU: Syntax = Syntax {
    name: "Luau",
    extensions: &["luau"],
    line_comments: &["--"],
    blocks: &[block("--[[", "]]")],
    quotes: C_QUOTES,
    grammar: Grammar::Lua(LuaDialect::Luau),
    trims_whitespace: false,
    ..BASE
};

const TYPESCRIPT: Syntax = ecmascript(&["ts", "mts", "cts"], Dialect::TypeScript);
const TSX: Syntax = ecmascript(&["tsx"], Dialect::Tsx);
const JAVASCRIPT: Syntax = ecmascript(&["js", "jsx", "mjs", "cjs"], Dialect::JavaScript);

pub static LANGUAGES: &[Syntax] = &[
    Syntax {
        name: "Python",
        extensions: &["py", "pyi", "pyw"],
        line_comments: &["#"],
        quotes: &[multiline("\"\"\""), multiline("'''"), line("\""), line("'")],
        grammar: Grammar::Python,
        ..BASE
    },
    Syntax {
        name: "Rust",
        extensions: &["rs"],
        line_comments: &["//"],
        blocks: C_NESTED,
        quotes: &[multiline("\"")],
        grammar: Grammar::Rust,
        ..BASE
    },
    c_like("C", &["c"], Grammar::C),
    c_like(
        "C++",
        &["cc", "cpp", "cxx", "h", "hh", "hpp", "hxx", "ipp"],
        Grammar::C,
    ),
    TYPESCRIPT,
    TSX,
    JAVASCRIPT,
    Syntax {
        quotes: &[line("\""), line("'"), raw("`")],
        ..c_like("Go", &["go"], Grammar::Plain)
    },
    Syntax {
        quotes: TRIPLE_QUOTES,
        ..c_like("Java", &["java"], Grammar::Plain)
    },
    Syntax {
        blocks: C_NESTED,
        quotes: TRIPLE_QUOTES,
        ..c_like("Kotlin", &["kt", "kts"], Grammar::Plain)
    },
    Syntax {
        blocks: C_NESTED,
        quotes: &[multiline("\"\"\""), line("\"")],
        ..c_like("Swift", &["swift"], Grammar::Plain)
    },
    Syntax {
        quotes: TRIPLE_QUOTES,
        ..c_like("C#", &["cs"], Grammar::Plain)
    },
    c_like("Protocol Buffers", &["proto"], Grammar::Plain),
    c_like("Zig", &["zig"], Grammar::Plain),
    Syntax {
        blocks: C_BLOCK,
        quotes: C_QUOTES,
        name: "CSS",
        extensions: &["css"],
        ..BASE
    },
    Syntax {
        name: "Shell",
        trims_whitespace: false,
        extensions: &["sh", "bash"],
        filenames: &[
            ".bashrc",
            ".bash_aliases",
            ".bash_login",
            ".bash_logout",
            ".bash_profile",
            ".profile",
        ],
        line_comments: &["#"],
        quotes: SHELL_QUOTES,
        grammar: Grammar::WordStartComments,
        ..BASE
    },
    Syntax {
        name: "YAML",
        line_limit_applies: false,
        trims_whitespace: false,
        extensions: &["yaml", "yml"],
        line_comments: &["#"],
        grammar: Grammar::Yaml,
        ..BASE
    },
    Syntax {
        name: "TOML",
        line_limit_applies: false,
        extensions: &["toml"],
        line_comments: &["#"],
        quotes: &[
            multiline("\"\"\""),
            raw("'''"),
            line("\""),
            Quote {
                delimiter: "'",
                escapes: false,
                multiline: false,
            },
        ],
        ..BASE
    },
    Syntax {
        name: "Dockerfile",
        trims_whitespace: false,
        extensions: &["dockerfile", "Dockerfile", "containerfile", "Containerfile"],
        filenames: &["Dockerfile", "Containerfile"],
        beginnings: &["Dockerfile.", "Containerfile."],
        line_comments: &["#"],
        quotes: SHELL_QUOTES,
        grammar: Grammar::WordStartComments,
        ..BASE
    },
    Syntax {
        endings: &[".tftest.hcl", ".tfmock.hcl", ".tfquery.hcl"],
        ..TERRAFORM
    },
    Syntax {
        name: "HCL",
        extensions: &["hcl"],
        ..TERRAFORM
    },
    Syntax {
        name: "SQL",
        extensions: &["sql"],
        line_comments: &["--"],
        blocks: C_NESTED,
        quotes: &[raw("'"), raw("\"")],
        ..BASE
    },
    Syntax {
        name: "Lua",
        extensions: &["lua"],
        grammar: Grammar::Lua(LuaDialect::Lua),
        ..LUAU
    },
    LUAU,
    Syntax {
        name: "HTML",
        line_limit_applies: false,
        trims_whitespace: false,
        extensions: &["html", "htm", "xml", "svg"],
        blocks: &[block("<!--", "-->")],
        ..BASE
    },
    component("Svelte", &["svelte"], Framework::Svelte),
    component("Vue", &["vue"], Framework::Vue),
    Syntax {
        name: "Zsh",
        trims_whitespace: false,
        extensions: &["zsh"],
        filenames: &[".zprofile", ".zshenv", ".zshrc"],
        line_comments: &["#"],
        quotes: SHELL_QUOTES,
        grammar: Grammar::WordStartComments,
        ..BASE
    },
    Syntax {
        filenames: &["package.json", "composer.json"],
        ..json(Notation::Manifest)
    },
    Syntax {
        extensions: &["json", "jsonc", "webmanifest", "code-workspace"],
        filenames: &[
            ".babelrc",
            ".eslintrc",
            ".htmlhintrc",
            ".jscsrc",
            ".jshintrc",
            ".nycrc",
            ".prettierrc",
            ".stylelintrc",
            ".swcrc",
            ".watchmanconfig",
        ],
        ..json(Notation::Json)
    },
    Syntax {
        extensions: &["json5"],
        quotes: C_QUOTES,
        ..json(Notation::Json5)
    },
];

/// Extensions of files such as `Dockerfile.j2` and `Dockerfile.dockerignore`, which are templates,
/// notes or copies.
const NOT_THE_LANGUAGE: &[&str] = &[
    "bak",
    "dockerignore",
    "erb",
    "gotmpl",
    "hbs",
    "in",
    "j2",
    "jinja",
    "jinja2",
    "md",
    "mustache",
    "orig",
    "template",
    "tmpl",
    "tpl",
    "txt",
];

pub fn script(dialect: Dialect) -> &'static Syntax {
    match dialect {
        Dialect::TypeScript => &TYPESCRIPT,
        Dialect::Tsx => &TSX,
        Dialect::JavaScript => &JAVASCRIPT,
    }
}

/// Returns the language of scripts for `sh` and Bash.
pub fn shell() -> Option<(usize, &'static Syntax)> {
    LANGUAGES
        .iter()
        .enumerate()
        .find(|(_, syntax)| syntax.name == "Shell")
}

pub fn for_path(path: &Path) -> Option<(usize, &'static Syntax)> {
    let name = path.file_name()?.to_str()?;
    let extension = path.extension().and_then(|extension| extension.to_str());
    let named = LANGUAGES.iter().enumerate().find(|(_, syntax)| {
        syntax.filenames.contains(&name)
            || extension.is_some_and(|extension| syntax.extensions.contains(&extension))
            || syntax.endings.iter().any(|ending| name.ends_with(ending))
    });
    named.or_else(|| {
        let is_other = extension.is_none_or(|extension| NOT_THE_LANGUAGE.contains(&extension));
        let mut languages = LANGUAGES.iter().enumerate().filter(|_| !is_other);
        languages.find(|(_, syntax)| {
            let mut beginnings = syntax.beginnings.iter();
            beginnings.any(|beginning| name.starts_with(beginning))
        })
    })
}
