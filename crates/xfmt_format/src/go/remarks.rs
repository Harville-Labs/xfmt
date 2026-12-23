use super::{constraint, verify::Side};

/// Whether this can differ, since the marks of lists, headings and quotes are written anew.
fn is_ignored(letter: char) -> bool {
    letter.is_whitespace()
        || matches!(letter, '•' | '*' | '+' | '-' | '.' | ')' | '#')
        || matches!(letter, '`' | '\'' | '“' | '”')
}

fn letters(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(|letter| !is_ignored(*letter))
}

fn is_build_line(text: &str) -> bool {
    constraint::new_style(text).is_some() || constraint::old_style(text).is_some()
}

impl<'a> Side<'a> {
    fn comments(self) -> impl Iterator<Item = &'a str> {
        let comments = self.file.comments().iter();
        comments.map(move |comment| &self.source[comment.start as usize..comment.end as usize])
    }

    /// Whether both have the same comments. Only build conditions, directives, links and the
    /// comments of imports may stand in another order.
    pub(super) fn has_same_comments(self, other: Side) -> bool {
        if self
            .comments()
            .flat_map(letters)
            .eq(other.comments().flat_map(letters))
        {
            return true;
        }
        self.condition() == other.condition() && self.sorted_lines() == other.sorted_lines()
    }

    /// The condition of the file, or its lines if they aren't valid.
    fn condition(self) -> Result<constraint::Condition, Vec<&'a str>> {
        let new = self
            .comments()
            .filter(|text| constraint::new_style(text).is_some());
        let old = self
            .comments()
            .filter(|text| constraint::old_style(text).is_some());
        constraint::combine(new, old)
            .ok_or_else(|| self.comments().filter(|text| is_build_line(text)).collect())
    }

    fn sorted_lines(self) -> Vec<String> {
        let comments = self.comments().filter(|text| !is_build_line(text));
        let lines = comments.flat_map(str::lines);
        let texts = lines.map(|line| letters(line).collect::<String>());
        let mut texts: Vec<_> = texts
            .map(|text| text.trim_start_matches('/').to_owned())
            .filter(|text| !text.is_empty())
            .collect();
        texts.sort_unstable();
        texts
    }
}
