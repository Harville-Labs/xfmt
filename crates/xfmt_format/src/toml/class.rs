/// Can be part of a bare key.
pub(super) const KEY: u8 = 1;
/// Can be part of a number, a date or a boolean.
pub(super) const WORD: u8 = 2;
/// Ends the plain text of a string in double quotes.
pub(super) const ENDS_BASIC: u8 = 4;
/// Ends the plain text of a string in single quotes.
pub(super) const ENDS_LITERAL: u8 = 8;

const fn classify(byte: u8) -> u8 {
    let mut class = 0;
    if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
        class |= KEY | WORD;
    }
    if matches!(byte, b'+' | b'.' | b':') {
        class |= WORD;
    }
    if matches!(byte, b'"' | b'\\' | b'\n') {
        class |= ENDS_BASIC;
    }
    if matches!(byte, b'\'' | b'\n') {
        class |= ENDS_LITERAL;
    }
    class
}

pub(super) static CLASSES: [u8; 256] = {
    let mut classes = [0; 256];
    let mut byte = 0u8;
    loop {
        classes[byte as usize] = classify(byte);
        if byte == u8::MAX {
            break classes;
        }
        byte += 1;
    }
};
