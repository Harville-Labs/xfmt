//! Formats every Python file listed on standard input and reports what happened to each.
//! `scripts/oracle.py` compares the results with Ruff's.

use std::{
    fs,
    io::{self, BufRead, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use xfmt_format::{Formatter, Style};
use xfmt_syntax::{Scanner, for_path};

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let usage = || io::Error::other("usage: format_tree INPUT OUTPUT hug|oracle");
    let input = PathBuf::from(arguments.next().ok_or_else(usage)?);
    let output = PathBuf::from(arguments.next().ok_or_else(usage)?);
    let hug = arguments.next().ok_or_else(usage)? == "hug";
    let files: Vec<String> = io::stdin().lock().lines().collect::<Result<_, _>>()?;
    let next = AtomicUsize::new(0);
    let report = Mutex::new(Vec::new());
    std::panic::set_hook(Box::new(|_| {}));
    let threads = std::env::var("XFMT_THREADS").ok();
    let threads = threads.and_then(|threads| threads.parse().ok());
    let threads = threads
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, std::num::NonZero::get));
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = format_file(&input.join(file), &output.join(file), hug);
                    let line = match result {
                        Ok(status) => format!("{status}\t{file}"),
                        Err(error) => format!("io {error}\t{file}"),
                    };
                    if let Ok(mut report) = report.lock() {
                        report.push(line);
                    }
                }
            });
        }
    });
    let report = report.into_inner().unwrap_or_default();
    io::stdout().write_all(report.join("\n").as_bytes())
}

fn format_file(input: &Path, output: &Path, hug: bool) -> io::Result<String> {
    let source = fs::read(input)?;
    let (status, formatted) = match format(input, &source, hug) {
        Err(problem) => (problem, source),
        Ok(formatted) => {
            let again = format(input, &formatted, hug);
            let status = if again.is_ok_and(|again| again == formatted) {
                "ok".to_owned()
            } else {
                "unstable".to_owned()
            };
            (status, formatted)
        }
    };
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(output, formatted)?;
    Ok(status)
}

fn format(path: &Path, source: &[u8], hug: bool) -> Result<Vec<u8>, String> {
    let run = || {
        let (_, syntax) = for_path(path).ok_or("no syntax")?;
        let mut spans = Vec::new();
        Scanner::new(syntax).scan(source, |span| spans.push(span));
        let mut formatter = Formatter::new(syntax).ok_or("unsupported language")?;
        formatter.style = Style { hug };
        let mut out = Vec::new();
        formatter
            .format(source, &spans, &mut out)
            .map_err(|problem| {
                let before = &source[..problem.offset.min(source.len())];
                let line = before.iter().filter(|&&byte| byte == b'\n').count() + 1;
                format!("unformattable:{line}: {}", problem.reason)
            })?;
        Ok(out)
    };
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("crashed".to_owned()))
}
