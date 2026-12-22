use xfmt_syntax::{Kind, Span};

pub(crate) fn clean(source: &[u8], spans: &[Span]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(source.len() + 1);
    let mut strings = spans
        .iter()
        .filter(|span| span.kind == Kind::String)
        .peekable();
    let mut start = 0;
    while start < source.len() {
        let newline = memchr::memchr(b'\n', &source[start..]).map(|n| start + n);
        let end = newline.unwrap_or(source.len());
        while strings.next_if(|string| string.end <= end).is_some() {}
        if strings.peek().is_some_and(|string| string.start < end) {
            output.extend_from_slice(&source[start..end]);
        } else {
            let line = &source[start..end];
            let kept = line
                .iter()
                .rposition(|byte| !matches!(byte, b' ' | b'\t' | b'\r'))
                .map_or(0, |last| last + 1);
            output.extend_from_slice(&line[..kept]);
        }
        output.push(b'\n');
        start = end + 1;
    }
    (output != source).then_some(output)
}
