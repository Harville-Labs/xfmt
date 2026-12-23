//! Checks that formatted Rust files mean what they meant before, without using any xfmt code.
//! Reads file names on standard input and compares `BEFORE/name` with `AFTER/name`.
//! With `--fixes`, a last `return`, a field named twice and `&'static` may also be shortened.

mod canonical;
mod comments;
mod fixes;

use std::{
    io::{self, BufRead},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    thread,
};

const STACK_BYTES: usize = 256 << 20;

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1).map(PathBuf::from);
    let usage = || io::Error::other("usage: rust_meaning BEFORE AFTER [--fixes]");
    let before = arguments.next().ok_or_else(usage)?;
    let after = arguments.next().ok_or_else(usage)?;
    let accepts_fixes = arguments
        .next()
        .is_some_and(|flag| flag == Path::new("--fixes"));
    let files: Vec<String> = io::stdin().lock().lines().collect::<Result<_, _>>()?;
    std::panic::set_hook(Box::new(|_| {}));
    let check = move || {
        for file in files {
            let compare = || compare(&before.join(&file), &after.join(&file), accepts_fixes);
            let status = catch_unwind(AssertUnwindSafe(compare))
                .unwrap_or_else(|_| "checker crashed".to_owned());
            println!("{status}\t{file}");
        }
    };
    let checker = thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(check)?;
    if checker.join().is_err() {
        return Err(io::Error::other("the checker stopped early"));
    }
    Ok(())
}

fn compare(before: &Path, after: &Path, accepts_fixes: bool) -> String {
    let read = |path| {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|text| text.replace("\r\n", "\n"))
    };
    let (Some(before), Some(after)) = (read(before), read(after)) else {
        return "not UTF-8".to_owned();
    };
    if before == after {
        return "same".to_owned();
    }
    let parsed = |source: &str| canonical::parsed(source, accepts_fixes);
    match (parsed(&before), parsed(&after)) {
        (Some(before), Some(after)) if before == after => {}
        (Some(before), Some(after)) => {
            let at = before
                .iter()
                .zip(&after)
                .take_while(|(a, b)| a == b)
                .count();
            let near = |words: &[String]| {
                let from = at.saturating_sub(6);
                let until = (at + 6).min(words.len());
                words[from..until].join(" ").replace(['\n', '\t'], " ")
            };
            if std::env::var_os("SHOW").is_some() {
                eprintln!("before: {}\nafter:  {}\n", near(&before), near(&after));
            }
            return "meaning changed".to_owned();
        }
        (Some(_), None) => return "meaning changed".to_owned(),
        (None, _) => match (canonical::tokens(&before), canonical::tokens(&after)) {
            (Some(before), Some(after)) if before == after => {}
            (None, _) => return "unparseable".to_owned(),
            _ => return "tokens changed where syn cannot parse".to_owned(),
        },
    }
    comments::compare(&before, &after).to_owned()
}
