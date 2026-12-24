//! Knows the commands that check, build or install a project.

const WRAPPERS: &[&[u8]] = &[
    b"sudo",
    b"env",
    b"time",
    b"exec",
    b"command",
    b"nice",
    b"xvfb-run",
    b"npx",
    b"bunx",
    b"uvx",
    b"cross-env",
    b"dotenv",
    b"--",
];
/// Commands that run the one after them, such as `uv run pytest`.
const RUNNERS: &[(&[u8], &[&[u8]])] = &[
    (b"uv", &[b"run"]),
    (b"poetry", &[b"run"]),
    (b"pipenv", &[b"run"]),
    (b"hatch", &[b"run"]),
    (b"pdm", &[b"run"]),
    (b"pnpm", &[b"exec", b"dlx"]),
    (b"yarn", &[b"exec", b"dlx"]),
    (b"npm", &[b"exec"]),
    (b"bundle", &[b"exec"]),
    (b"python", &[b"-m"]),
    (b"python3", &[b"-m"]),
];
/// Programs that do nothing but check code.
const CHECKERS: &[&[u8]] = &[
    b"actionlint",
    b"ava",
    b"clang-tidy",
    b"ctest",
    b"eslint",
    b"flake8",
    b"golangci-lint",
    b"hadolint",
    b"jest",
    b"mocha",
    b"mypy",
    b"nox",
    b"oxlint",
    b"phpstan",
    b"phpunit",
    b"pylint",
    b"pyright",
    b"pytest",
    b"rspec",
    b"rubocop",
    b"shellcheck",
    b"staticcheck",
    b"stylelint",
    b"svelte-check",
    b"swiftlint",
    b"tflint",
    b"tox",
    b"tsc",
    b"unittest",
    b"vitest",
    b"vue-tsc",
    b"xfmt",
    b"xpt",
    b"yamllint",
];
/// Programs with many uses, and the ones that check, build or install.
const COMMANDS: &[(&[u8], &[&[u8]])] = &[
    (
        b"cargo",
        &[
            b"build", b"check", b"clippy", b"fmt", b"hack", b"nextest", b"t", b"test",
        ],
    ),
    (b"go", &[b"build", b"test", b"vet"]),
    (b"swift", &[b"build", b"test"]),
    (b"xcodebuild", &[b"build", b"test"]),
    (b"dotnet", &[b"build", b"test"]),
    (b"deno", &[b"check", b"lint", b"test"]),
    (b"ruff", &[b"check", b"format"]),
    (b"ty", &[b"check"]),
    (b"black", &[b"--check"]),
    (b"isort", &[b"--check", b"--check-only"]),
    (b"prettier", &[b"--check", b"-c"]),
    (b"biome", &[b"check", b"ci", b"lint"]),
    (b"playwright", &[b"test"]),
    (b"cypress", &[b"run"]),
    (b"turbo", &[b"build", b"lint", b"test"]),
    (b"cmake", &[b"--build"]),
    (b"meson", &[b"compile", b"test"]),
    (b"terraform", &[b"validate"]),
    (b"helm", &[b"lint"]),
    (b"pre-commit", &[b"run"]),
    (b"pip", &[b"install"]),
    (b"pip3", &[b"install"]),
    (b"uv", &[b"sync"]),
    (b"poetry", &[b"install"]),
    (b"bundle", &[b"install"]),
    (b"composer", &[b"install"]),
];
const GOALS: &[&[u8]] = &[
    b"build",
    b"check",
    b"lint",
    b"test",
    b"typecheck",
    b"verify",
];

/// Drops what only runs the command behind it, such as `sudo`, `npx` or `uv run`.
pub(super) fn without_wrappers<'a, 'b>(words: &'b [&'a [u8]]) -> &'b [&'a [u8]] {
    let mut words = words;
    loop {
        let Some((&first, rest)) = words.split_first() else {
            return words;
        };
        let is_assignment = super::assigned(first).is_some();
        let runs_next = |&(name, verbs): &(&[u8], &[&[u8]])| {
            name == first && rest.first().is_some_and(|verb| verbs.contains(verb))
        };
        let only_asks =
            first == b"command" && rest.first().is_some_and(|word| word.starts_with(b"-"));
        if only_asks {
            return words;
        } else if WRAPPERS.contains(&first) || is_assignment {
            let options = rest.iter().take_while(|word| word.starts_with(b"-"));
            words = &rest[options.count()..];
        } else if first == b"uv" && rest.first() == Some(&&b"pip"[..]) {
            return rest;
        } else if RUNNERS.iter().any(runs_next) {
            words = &rest[1..];
        } else if first == b"timeout" {
            let is_option = |word: &&&[u8]| word.starts_with(b"-");
            let options = rest.iter().take_while(is_option).count();
            words = rest.get(options + 1..).unwrap_or_default();
        } else {
            return words;
        }
    }
}

/// Whether a command tests, lints, builds or installs the project, so that its failure matters.
pub(super) fn matters(words: &[&[u8]]) -> bool {
    let words = without_wrappers(words);
    let Some((&name, rest)) = words.split_first() else {
        return false;
    };
    let only_asks = |word: &&[u8]| matches!(*word, b"--version" | b"--help" | b"-V" | b"version");
    if rest.iter().any(only_asks) {
        return false;
    }
    let name = name.rsplit(|&byte| byte == b'/').next().unwrap_or(name);
    if CHECKERS.contains(&name) {
        return true;
    }
    match name {
        b"npm" | b"pnpm" | b"yarn" | b"bun" => is_package_command(name, rest),
        b"make" | b"gmake" | b"just" | b"gradle" | b"gradlew" | b"mvn" | b"mvnw" | b"ninja" => {
            rest.iter().any(|word| names_goal(word))
        }
        _ => {
            let known = COMMANDS.iter().find(|(known, _)| *known == name);
            known.is_some_and(|(_, verbs)| {
                let verb = rest.iter().find(|word| verbs.contains(word));
                let first = rest
                    .iter()
                    .find(|word| !word.starts_with(b"-") && !word.starts_with(b"+"));
                verb.is_some_and(|verb| verb.starts_with(b"-") || first == Some(verb))
            })
        }
    }
}

fn is_package_command(name: &[u8], rest: &[&[u8]]) -> bool {
    let mut words = rest.iter().filter(|word| !word.starts_with(b"-"));
    match words.next() {
        Some(&(b"install" | b"i" | b"ci" | b"test" | b"t")) => true,
        Some(&(b"run" | b"run-script")) => words.next().is_some_and(|script| names_goal(script)),
        Some(script) => name != b"npm" && names_goal(script),
        None => name == b"yarn",
    }
}

/// Whether a script or a target is about checking or building, such as `test:unit` or `lint-js`.
fn names_goal(name: &[u8]) -> bool {
    let is_word = |byte: &u8| byte.is_ascii_alphanumeric();
    name.split(|byte| !is_word(byte))
        .any(|part| GOALS.contains(&part) || part == b"tests")
}
