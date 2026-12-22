use std::iter;

#[derive(Debug, PartialEq, Eq)]
struct Comment {
    text: String,
    moves: bool,
}

pub fn compare(before: &str, after: &str) -> &'static str {
    let (before, after) = (comments(before), comments(after));
    let texts = |comments: &[Comment]| -> Vec<String> {
        let texts = comments.iter().map(|comment| comment.text.clone());
        texts.collect()
    };
    let sorted = |comments: &[Comment]| {
        let mut texts = texts(comments);
        texts.sort();
        texts
    };
    let fixed = |comments: &[Comment]| -> Vec<String> {
        let fixed = comments.iter().filter(|comment| !comment.moves);
        fixed.map(|comment| comment.text.clone()).collect()
    };
    if sorted(&before) != sorted(&after) {
        "comments lost"
    } else if texts(&before) != texts(&after) && fixed(&before) != fixed(&after) {
        "comments reordered"
    } else {
        "same"
    }
}

fn comments(source: &str) -> Vec<Comment> {
    let bytes = source.as_bytes();
    let mut found: Vec<Comment> = Vec::new();
    let mut waiting = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    let mut moves = false;
    let mut starts_item = true;
    let mut at = 0;
    let mut attribute_end = 0;
    while at < bytes.len() {
        let rest = &source[at..];
        if rest.starts_with("//") || rest.starts_with("/*") {
            let length = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else {
                block_length(rest)
            };
            let line = source[..at].rsplit('\n').next().unwrap_or("").trim();
            let follows_attribute = source[attribute_end..at].trim().is_empty();
            let is_doc = rest.starts_with("///") || rest.starts_with("/**");
            let same_line = !line.is_empty() && !follows_attribute && !is_doc;
            if starts_item && !same_line {
                waiting.push(found.len());
            }
            found.push(Comment {
                text: plain(&rest[..length]),
                moves,
            });
            at += length;
            continue;
        }
        let length = token_length(rest);
        let token = &rest[..length];
        at += length;
        if token.trim().is_empty() {
            continue;
        }
        if starts_item && token == "#" {
            let open = at + source[at..].find('[').unwrap_or(0);
            at = open + bracket_length(&source[open..]);
            attribute_end = at;
            continue;
        }
        if starts_item {
            if token == "pub" || (words.last() == Some(&"pub") && token == "(") {
                if token == "(" {
                    at += source[at..].find(')').map_or(0, |end| end + 1);
                }
                words.push(token);
                continue;
            }
            starts_item = false;
            moves = matches!(token, "use" | "mod" | "extern");
            for index in waiting.drain(..) {
                let comment: &mut Comment = &mut found[index];
                comment.moves = moves;
            }
        }
        words.clear();
        let ends = matches!(token, ";") || (!moves && matches!(token, "{" | "}"));
        if ends || (moves && token == "{" && !source[..at].trim_end_matches('{').ends_with("::")) {
            starts_item = true;
            words.clear();
        }
    }
    found
}

fn plain(comment: &str) -> String {
    let lines = comment
        .lines()
        .map(|line| line.trim().trim_start_matches('*'));
    lines.flat_map(str::split_whitespace).collect()
}

fn block_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut depth, mut at) = (0, 0);
    while at < bytes.len() {
        match bytes.get(at..at + 2) {
            Some(b"/*") => {
                depth += 1;
                at += 2;
            }
            Some(b"*/") => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return at;
                }
            }
            _ => at += 1,
        }
    }
    text.len()
}

fn bracket_length(text: &str) -> usize {
    let (mut depth, mut at) = (0, 0);
    while at < text.len() {
        let length = token_length(&text[at..]);
        match &text[at..at + length] {
            "[" => depth += 1,
            "]" => depth -= 1,
            _ => {}
        }
        at += length;
        if depth == 0 {
            break;
        }
    }
    at
}

fn token_length(text: &str) -> usize {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let first = text.chars().next().unwrap_or(' ');
    let word = text
        .find(|character| !is_word(character))
        .unwrap_or(text.len());
    if first == '"' {
        return quoted_length(text, '"');
    }
    if first == '\'' {
        let mut characters = text[1..].chars();
        let second = characters.next().unwrap_or(' ');
        let is_character = second == '\\' || characters.next() == Some('\'');
        return if is_character {
            quoted_length(text, '\'')
        } else {
            1
        };
    }
    if matches!(&text[..word], "r" | "br" | "cr") {
        let hashes = text[word..]
            .bytes()
            .take_while(|&byte| byte == b'#')
            .count();
        if text[word + hashes..].starts_with('"') {
            let close: String = iter::once('"').chain(iter::repeat_n('#', hashes)).collect();
            let body = word + hashes + 1;
            return text[body..]
                .find(&close)
                .map_or(text.len(), |end| body + end + close.len());
        }
    }
    if matches!(&text[..word], "b" | "c") && text[word..].starts_with(['"', '\'']) {
        let quote = if text[word..].starts_with('"') {
            '"'
        } else {
            '\''
        };
        return word + quoted_length(&text[word..], quote);
    }
    word.max(first.len_utf8())
}

fn quoted_length(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, character) in text.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == quote {
            return at + 1;
        }
    }
    text.len()
}
