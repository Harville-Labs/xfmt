use memchr::memchr;

const SHELLS: &[(&[u8], Dialect)] = &[
    (b"bash", Dialect::Bash),
    (b"sh", Dialect::Posix),
    (b"dash", Dialect::Posix),
    (b"ash", Dialect::Posix),
    (b"zsh", Dialect::Other),
    (b"ksh", Dialect::Other),
    (b"mksh", Dialect::Other),
    (b"fish", Dialect::Other),
    (b"csh", Dialect::Other),
    (b"tcsh", Dialect::Other),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Bash,
    Posix,
    /// A shell whose syntax xfmt doesn't read, such as zsh or fish.
    Other,
}

/// Returns the shell that the `#!` line of a script names.
pub fn of(source: &[u8]) -> Option<Dialect> {
    let line = source.strip_prefix(b"#!")?;
    let line = &line[..memchr(b'\n', line).unwrap_or(line.len())];
    line.split(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'/'))
        .find_map(|word| {
            let shell = SHELLS.iter().find(|(name, _)| *name == word)?;
            Some(shell.1)
        })
}
