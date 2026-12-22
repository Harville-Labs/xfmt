use std::cmp::Ordering;

/// Whether `01` comes before `1` because of its zero, or after it because it is longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zeros {
    First,
    Counted,
}

/// Compares two names by the weight of each byte, and the numbers in them by value: `a9 < a10`.
pub(crate) fn compare(
    left: &[u8],
    right: &[u8],
    zeros: Zeros,
    weight: impl Fn(u8) -> u8,
) -> Ordering {
    let (mut at, mut other) = (0, 0);
    loop {
        let (first, second) = match (left.get(at), right.get(other)) {
            (Some(&first), Some(&second)) => (first, second),
            (first, second) => return first.is_some().cmp(&second.is_some()),
        };
        if !(first.is_ascii_digit() && second.is_ascii_digit()) {
            match weight(first).cmp(&weight(second)) {
                Ordering::Equal => {}
                order => return order,
            }
            (at, other) = (at + 1, other + 1);
            continue;
        }
        let (number, other_number) = (digits(&left[at..]), digits(&right[other..]));
        let is_fraction = zeros == Zeros::First && (first == b'0' || second == b'0');
        let by_length = if is_fraction {
            Ordering::Equal
        } else {
            number.len().cmp(&other_number.len())
        };
        match by_length.then_with(|| number.cmp(other_number)) {
            Ordering::Equal => {}
            order => return order,
        }
        (at, other) = (at + number.len(), other + other_number.len());
    }
}

fn digits(text: &[u8]) -> &[u8] {
    let end = text.iter().position(|byte| !byte.is_ascii_digit());
    &text[..end.unwrap_or(text.len())]
}

#[cfg(test)]
mod tests {
    use super::{Zeros, compare};

    #[test]
    fn numbers_are_compared_by_value() {
        let sorted = ["a", "a1", "a1b", "a2", "a10", "b"];
        assert!(sorted.is_sorted_by(|left, right| {
            compare(left.as_bytes(), right.as_bytes(), Zeros::First, |byte| byte).is_lt()
        }));
    }

    #[test]
    fn a_leading_zero_comes_first_or_makes_the_number_longer() {
        assert!(compare(b"a01", b"a1", Zeros::First, |byte| byte).is_lt());
        assert!(compare(b"a01", b"a1", Zeros::Counted, |byte| byte).is_gt());
    }
}
