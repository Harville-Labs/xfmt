//! Measures one-core formatting speed over every file listed on standard input. The
//! files are read before the clock starts, and nothing is written.

use std::{
    fs,
    hint::black_box,
    io::{self, BufRead},
    path::PathBuf,
    time::Instant,
};

use xfmt_format::Formatter;
use xfmt_syntax::{LANGUAGES, Scanner, for_path};

struct Run {
    megabytes_per_second: f64,
    failed: usize,
    written: usize,
}

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let usage = || io::Error::other("usage: throughput INPUT RUNS");
    let input = PathBuf::from(arguments.next().ok_or_else(usage)?);
    let runs = arguments.next().and_then(|runs| runs.parse().ok());
    let runs: usize = runs.ok_or_else(usage)?;
    let mut sources = Vec::new();
    for file in io::stdin().lock().lines() {
        let path = input.join(file?);
        let unsupported = || io::Error::other("this extension has no formatter");
        let (index, _) = for_path(&path).ok_or_else(unsupported)?;
        sources.push((index, fs::read(path)?));
    }
    let scanned = (0..runs).map(|_| run(&sources, false));
    let scanned = scanned.collect::<io::Result<Vec<_>>>()?;
    let formatted = (0..runs).map(|_| run(&sources, true));
    let formatted = formatted.collect::<io::Result<Vec<_>>>()?;
    let bytes: usize = sources.iter().map(|(_, source)| source.len()).sum();
    println!("files: {}, bytes: {bytes}", sources.len());
    report("find strings and comments", scanned);
    report("format, that included", formatted);
    Ok(())
}

fn report(name: &str, mut runs: Vec<Run>) {
    runs.sort_by(|a, b| a.megabytes_per_second.total_cmp(&b.megabytes_per_second));
    let speed = |at: usize| runs[at].megabytes_per_second;
    println!(
        "{name}: median {:.0} MB/s, range {:.0} to {:.0}, {} runs, {} files failed, {} bytes out",
        speed(runs.len() / 2),
        speed(0),
        speed(runs.len() - 1),
        runs.len(),
        runs[0].failed,
        runs[0].written,
    );
}

fn run(sources: &[(usize, Vec<u8>)], formats: bool) -> io::Result<Run> {
    let scanners: Vec<Scanner> = LANGUAGES.iter().map(Scanner::new).collect();
    let mut formatters: Vec<_> = LANGUAGES.iter().map(Formatter::new).collect();
    let mut spans = Vec::new();
    let mut out = Vec::new();
    let (mut bytes, mut failed, mut written) = (0, 0, 0);
    let start = Instant::now();
    for (index, source) in sources {
        spans.clear();
        scanners[*index].scan(source, |span| spans.push(span));
        black_box(&spans);
        if formats && let Some(formatter) = &mut formatters[*index] {
            failed += usize::from(formatter.format(source, &spans, &mut out).is_err());
            written += black_box(&out).len();
        }
        bytes += source.len();
    }
    Ok(Run {
        megabytes_per_second: bytes as f64 / 1e6 / start.elapsed().as_secs_f64(),
        failed,
        written,
    })
}
