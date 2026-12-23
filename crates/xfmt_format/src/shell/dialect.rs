use memchr::memchr;

const SHELLS: &[(&[u8], Dialect)] = &[
    (b"bash", Dialect::Bash),
    (b"sh", Dialect::Posix),
    (b"dash", Dialect::Posix),
    (b"ash", Dialect::Posix),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Bash,
    Posix,
    /// A program that xfmt doesn't write scripts for, such as zsh, fish or bats.
    Other,
}

/// Returns the program that the `#!` line of a script names.
pub fn of(source: &[u8]) -> Option<Dialect> {
    let line = source.strip_prefix(b"#!")?;
    let line = &line[..memchr(b'\n', line).unwrap_or(line.len())];
    let dialect = line
        .split(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'/'))
        .find_map(|word| SHELLS.iter().find(|(name, _)| *name == word))
        .map_or(Dialect::Other, |shell| shell.1);
    let hides_a_program = source[line.len() + 2..].starts_with(b"\n'''");
    Some(if hides_a_program {
        Dialect::Other
    } else {
        dialect
    })
}
