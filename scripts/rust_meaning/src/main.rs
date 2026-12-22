//! Checks that formatted Rust files mean what they meant before, without using any xfmt code.
//! Reads file names on standard input and compares `BEFORE/name` with `AFTER/name`.

mod canonical;
mod comments;

use std::{
    io::{self, BufRead},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const WORKERS: usize = 2;
const STACK_BYTES: usize = 256 << 20;

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1).map(PathBuf::from);
    let usage = || io::Error::other("usage: rust_meaning BEFORE AFTER");
    let before = arguments.next().ok_or_else(usage)?;
    let after = arguments.next().ok_or_else(usage)?;
    let files: Vec<String> = io::stdin().lock().lines().collect::<Result<_, _>>()?;
    let next = AtomicUsize::new(0);
    let report = Mutex::new(Vec::new());
    std::panic::set_hook(Box::new(|_| {}));
    thread::scope(|scope| {
        for _ in 0..WORKERS {
            let work = || {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let compare = || compare(&before.join(file), &after.join(file));
                    let status = catch_unwind(AssertUnwindSafe(compare))
                        .unwrap_or_else(|_| "checker crashed".to_owned());
                    if let Ok(mut report) = report.lock() {
                        report.push(format!("{status}\t{file}"));
                    }
                }
            };
            let _ = thread::Builder::new()
                .stack_size(STACK_BYTES)
                .spawn_scoped(scope, work);
        }
    });
    println!("{}", report.into_inner().unwrap_or_default().join("\n"));
    Ok(())
}

fn compare(before: &Path, after: &Path) -> String {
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
    match (canonical::parsed(&before), canonical::parsed(&after)) {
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
