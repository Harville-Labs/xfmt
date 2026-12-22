use super::token::{Kind, Role, Token};

/// Decides whether the token at `at` has a space before it when it stays on the line.
pub(super) fn space_before(source: &[u8], tokens: &[Token], at: usize, first: usize) -> bool {
    let (left, right) = (&tokens[at - 1], &tokens[at]);
    let earlier = (at >= first + 2).then(|| &tokens[at - 2]);
    if right.is_comment() {
        return !matches!(left.kind, Kind::OpenParen | Kind::OpenSquare)
            && (left.kind != Kind::OpenBrace || left.role != Role::ListBrace);
    }
    if left.is_comment() {
        if left.text(source).ends_with(b"=*/") {
            return false;
        }
        return !matches!(
            right.kind,
            Kind::CloseParen | Kind::CloseSquare | Kind::Comma | Kind::Semicolon
        );
    }
    match (left.kind, right.kind) {
        (_, Kind::Semicolon) => return false,
        (_, Kind::Comma | Kind::CloseParen | Kind::CloseSquare) => return false,
        (Kind::OpenParen | Kind::OpenSquare, _) => return false,
        (Kind::OpenBrace, Kind::CloseBrace) => return false,
        (Kind::OpenBrace, _) => return left.role != Role::ListBrace,
        (_, Kind::CloseBrace) => {
            return !matches!(tokens[right.mate as usize].role, Role::ListBrace);
        }
        (Kind::Comma | Kind::Semicolon, _) => return true,
        (_, Kind::OpenParen) => return before_paren(source, left, right, earlier),
        (_, Kind::OpenSquare) => return before_square(source, left, right),
        (_, Kind::OpenBrace) => return before_brace(left, right),
        _ => {}
    }
    let joins_shift =
        matches!(left.kind, Kind::Arrow | Kind::Greater) && right.kind == Kind::Greater;
    if joins_shift && left.end == right.start {
        return false;
    }
    if let Some(space) = around_operator(left, right, earlier) {
        return space;
    }
    around_name(left, right, earlier)
}

fn before_paren(source: &[u8], left: &Token, right: &Token, earlier: Option<&Token>) -> bool {
    if right.role == Role::OperatorName || left.role == Role::OperatorName {
        return false;
    }
    let is_type = right.role == Role::FunctionTypeOpen;
    match left.kind {
        Kind::Name
        | Kind::Constant
        | Kind::CloseSquare
        | Kind::Sizeof
        | Kind::Attribute
        | Kind::Alignas
        | Kind::Typeof
        | Kind::Asm
        | Kind::Requires
        | Kind::Operator
        | Kind::StaticAssert
        | Kind::Noexcept
        | Kind::String
        | Kind::Access
        | Kind::Default
        | Kind::Scope
        | Kind::Dot
        | Kind::Arrow
        | Kind::PointerToMember
        | Kind::Type
        | Kind::Ellipsis
        | Kind::Increment => is_type,
        Kind::Static => is_type || left.text(source) != b"explicit",
        Kind::Qualifier => is_type || earlier.is_none_or(|earlier| earlier.kind != Kind::Asm),
        Kind::CloseBrace => false,
        Kind::CloseParen => left.role == Role::AttributeClose && is_type,
        Kind::Star | Kind::And | Kind::AndAnd => left.role == Role::Binary,
        Kind::Greater => left.role != Role::TemplateClose || is_type,
        _ => left.role != Role::Unary,
    }
}

fn before_square(source: &[u8], left: &Token, right: &Token) -> bool {
    match right.role {
        Role::LambdaOpen => left.role != Role::Unary,
        Role::AttributeOpen => true,
        _ => match left.kind {
            Kind::Type => left.text(source) == b"auto",
            Kind::Star | Kind::And | Kind::AndAnd => left.role == Role::Binary,
            Kind::Return | Kind::Equal | Kind::Case => true,
            _ => left.role == Role::Binary,
        },
    }
}

fn before_brace(left: &Token, right: &Token) -> bool {
    if right.role != Role::ListBrace {
        return true;
    }
    let is_lambda = left.role == Role::LambdaClose;
    is_lambda
        || !matches!(
            left.kind,
            Kind::Name
                | Kind::Type
                | Kind::CloseParen
                | Kind::CloseSquare
                | Kind::Greater
                | Kind::Constant
                | Kind::OpenBrace
                | Kind::Typeof
        )
        || left.role == Role::Binary
}

fn around_operator(left: &Token, right: &Token, earlier: Option<&Token>) -> Option<bool> {
    let space = match (left.role, right.role) {
        (_, Role::OperatorName) => matches!(right.kind, Kind::New | Kind::Delete),
        (Role::ShiftRight, Role::ShiftTail) => false,
        (_, Role::TemplateOpen) => left.kind == Kind::Template || left.role == Role::OperatorName,
        (Role::TemplateClose, Role::TemplateClose) => left.end != right.start,
        (Role::TemplateOpen, _) | (_, Role::TemplateClose) => false,
        (_, Role::Binary | Role::ShiftRight) => true,
        (Role::Binary | Role::ShiftTail, _) if left.kind == Kind::Question => {
            right.kind != Kind::Colon
        }
        (Role::Binary | Role::ShiftTail, _) => true,
        (Role::Unary, _) => {
            let repeats = matches!(left.kind, Kind::Plus | Kind::Minus | Kind::And);
            repeats && (left.kind == right.kind || right.kind == Kind::Increment)
        }
        (_, Role::Pointer) => return Some(before_pointer(left)),
        (Role::Pointer, _) => false,
        (Role::TrailingArrow, _) | (_, Role::TrailingArrow) => true,
        (Role::CastClose, _) => {
            let is_type = |token: &Token| token.role == Role::Pointer || token.kind == Kind::Type;
            right.kind == Kind::String && !earlier.is_some_and(is_type)
        }
        (_, Role::CaseColon) => false,
        (_, Role::DesignatorDot) => true,
        _ => return None,
    };
    Some(space)
}

fn before_pointer(left: &Token) -> bool {
    left.role != Role::Pointer && left.kind != Kind::Scope
}

fn around_name(left: &Token, right: &Token, earlier: Option<&Token>) -> bool {
    match (left.kind, right.kind) {
        (Kind::Scope, Kind::Colon) => false,
        (Kind::String, Kind::Scope) => true,
        (Kind::Scope, _) => right.kind == Kind::String,
        (_, Kind::Scope) => !matches!(
            left.kind,
            Kind::Name | Kind::Greater | Kind::Typeof | Kind::CloseParen | Kind::Not
        ),
        (Kind::Dot | Kind::Arrow | Kind::PointerToMember, _) => false,
        (_, Kind::Dot | Kind::Arrow | Kind::PointerToMember) => false,
        (_, Kind::Colon) => right.role != Role::Plain,
        (_, Kind::Increment) => right.role == Role::Unary,
        (Kind::Increment, _) => left.role != Role::Unary,
        (Kind::Number | Kind::Char, Kind::Ellipsis) => true,
        (_, Kind::Ellipsis) => false,
        (Kind::Ellipsis, Kind::Name) => {
            !earlier.is_some_and(|earlier| earlier.role == Role::Pointer)
        }
        (Kind::Tilde | Kind::Not, _) => false,
        _ => true,
    }
}
