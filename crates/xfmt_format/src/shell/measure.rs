use super::token::{Kind, Token};

/// Whether the rest of a line fits if the group that a token opens stays on it.
pub(super) fn fits(tokens: &[Token], open: usize, room: usize) -> bool {
    let mut depth = 1usize;
    let mut width = 0;
    for token in &tokens[open + 1..] {
        if depth > 0 && token.has(Token::BROKEN) {
            return false;
        }
        let ends_line = token.is_on_new_line() || (depth == 0 && token.starts_command());
        if ends_line || token.kind == Kind::Comment {
            break;
        }
        let separator = if token.starts_command() { 2 } else { 1 };
        let gap = if token.is_glued() { 0 } else { separator };
        width += token.end() - token.start() + gap;
        if width > room {
            return false;
        }
        match token.kind {
            Kind::BraceOpen
            | Kind::SubshellOpen
            | Kind::SubstitutionOpen
            | Kind::Case
            | Kind::PatternClose => depth += 1,
            Kind::BraceClose
            | Kind::SubshellClose
            | Kind::SubstitutionClose
            | Kind::Esac
            | Kind::BranchEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        if token.has(Token::BROKEN) || token.has(Token::MULTILINE) {
            break;
        }
    }
    true
}
