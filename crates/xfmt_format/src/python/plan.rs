use super::{
    head::Head,
    lex::Unit,
    node::{Links, NONE, Shape, Tree},
    parse::Parser,
    precedence::Precedence,
    token::Kind,
};
use crate::Unformattable;

/// The expressions of one unit, by the role each plays in its statement.
#[derive(Debug, Clone, Copy)]
pub(super) enum Plan {
    /// Tokens that only need spaces between them.
    Words,
    Expression(u32),
    /// Targets are linked through `next`.
    Assign {
        targets: u32,
        value: u32,
    },
    Annotate {
        target: u32,
        annotation: u32,
        value: u32,
    },
    Augment {
        target: u32,
        value: u32,
    },
    /// A keyword, an expression, and perhaps a second one after a comma, `from` or `as`.
    Clause {
        first: u32,
        second: u32,
    },
    For {
        target: u32,
        iterable: u32,
    },
    /// Items are linked through `next`. `open` is the parenthesis around all of them.
    With {
        items: u32,
        open: u32,
    },
    /// Names start at a token, after the parenthesis if there is one.
    From {
        names: u32,
    },
    Definition {
        types: u32,
        open: u32,
        items: u32,
        returns: u32,
    },
    TypeAlias {
        value: u32,
    },
}

pub(super) fn plan(unit: &Unit, tree: &mut Tree) -> Result<Plan, Unformattable> {
    tree.nodes.clear();
    let is_async = usize::from(unit.kind(0) == Kind::Async);
    let start = match unit.head {
        Head::Expression => 0,
        _ => 1 + is_async,
    };
    let mut parser = Parser::new(&unit.tokens, tree, start);
    let plan = match unit.head {
        Head::Else | Head::Try | Head::Finally | Head::Word | Head::Import | Head::Global => {
            return Ok(Plan::Words);
        }
        Head::Expression => expression_statement(&mut parser)?,
        Head::Decorator => Plan::Expression(parser.named()?),
        Head::Return | Head::Del if parser.kind() == Kind::End => return Ok(Plan::Words),
        Head::Return | Head::Del => Plan::Clause {
            first: parser.expressions()?,
            second: NONE,
        },
        Head::If | Head::Elif | Head::While | Head::Match => Plan::Clause {
            first: parser.expressions()?,
            second: NONE,
        },
        Head::Raise | Head::Assert | Head::Except => {
            if matches!(parser.kind(), Kind::End | Kind::Colon) {
                return Ok(Plan::Words);
            }
            parser.at += usize::from(parser.kind() == Kind::Star);
            clause(&mut parser, unit.head)?
        }
        Head::Case => {
            parser.in_pattern = true;
            let first = parser.expressions()?;
            parser.in_pattern = false;
            let second = if parser.kind() == Kind::If {
                parser.at += 1;
                parser.named()?
            } else {
                NONE
            };
            Plan::Clause { first, second }
        }
        Head::For => {
            let target = parser.targets()?;
            parser.expect(Kind::In)?;
            let iterable = parser.expressions()?;
            Plan::For { target, iterable }
        }
        Head::With => with_items(&mut parser)?,
        Head::From => from_import(&mut parser)?,
        Head::Class | Head::Def => definition(&mut parser, unit.head)?,
        Head::TypeAlias => {
            parser.expect(Kind::Name)?;
            if parser.kind() == Kind::OpenBracket {
                parser.at = parser.tokens[parser.at].pair as usize + 1;
            }
            parser.expect(Kind::Assign)?;
            Plan::TypeAlias {
                value: parser.expressions()?,
            }
        }
        Head::Async => return parser.fail("`async` starts no statement here"),
    };
    if unit.head.is_compound() {
        parser.expect(Kind::Colon)?;
    }
    if parser.kind() == Kind::End {
        Ok(plan)
    } else {
        parser.fail("this token does not fit the statement around it")
    }
}

fn expression_statement(parser: &mut Parser) -> Result<Plan, Unformattable> {
    let target = parser.expressions()?;
    match parser.kind() {
        Kind::Assign => {
            let mut links = Links::new();
            links.push(parser.tree, target);
            loop {
                parser.expect(Kind::Assign)?;
                let value = parser.expressions()?;
                if parser.kind() != Kind::Assign {
                    return Ok(Plan::Assign {
                        targets: links.first,
                        value,
                    });
                }
                links.push(parser.tree, value);
            }
        }
        Kind::Colon => {
            parser.at += 1;
            let annotation = parser.expressions()?;
            let value = if parser.kind() == Kind::Assign {
                parser.at += 1;
                parser.expressions()?
            } else {
                NONE
            };
            Ok(Plan::Annotate {
                target,
                annotation,
                value,
            })
        }
        Kind::AugmentedAssign => {
            parser.at += 1;
            let value = parser.expressions()?;
            Ok(Plan::Augment { target, value })
        }
        _ => Ok(Plan::Expression(target)),
    }
}

fn clause(parser: &mut Parser, head: Head) -> Result<Plan, Unformattable> {
    let separator = match head {
        Head::Raise => Kind::From,
        Head::Assert => Kind::Comma,
        _ => Kind::As,
    };
    let first = if head == Head::Except {
        parser.expressions()?
    } else {
        parser.named()?
    };
    let second = if parser.kind() == separator {
        parser.at += 1;
        parser.named()?
    } else {
        NONE
    };
    Ok(Plan::Clause { first, second })
}

fn with_items(parser: &mut Parser) -> Result<Plan, Unformattable> {
    let start = parser.at;
    let last = parser.tokens.len() - 1;
    let is_wrapped = parser.kind() == Kind::OpenParen
        && parser.tokens[start].pair as usize + 1 == last
        && parser.kind_at(start + 1) != Kind::CloseParen;
    if is_wrapped {
        parser.at += 1;
        if parser.kind() != Kind::Yield
            && let Ok(items) = with_item_list(parser)
            && parser.kind() == Kind::CloseParen
        {
            parser.at += 1;
            return Ok(Plan::With {
                items,
                open: start as u32,
            });
        }
        parser.at = start;
        parser.tree.nodes.clear();
    }
    let items = with_item_list(parser)?;
    Ok(Plan::With { items, open: NONE })
}

fn with_item_list(parser: &mut Parser) -> Result<u32, Unformattable> {
    let mut links = Links::new();
    while !matches!(parser.kind(), Kind::Colon | Kind::CloseParen) {
        let first = parser.at;
        let value = parser.named()?;
        if parser.kind() == Kind::As {
            parser.at += 1;
            let target = parser.binary(Precedence::BitwiseOr)?;
            parser.tree.node(value).next = target;
        }
        let item = parser.tree.add(Shape::Item, first, parser.at - 1);
        parser.tree.node(item).child = value;
        links.push(parser.tree, item);
        if parser.kind() != Kind::Comma {
            break;
        }
        parser.at += 1;
    }
    if links.first == NONE {
        return parser.fail("a `with` statement needs an item");
    }
    Ok(links.first)
}

fn from_import(parser: &mut Parser) -> Result<Plan, Unformattable> {
    while matches!(parser.kind(), Kind::Dot | Kind::Ellipsis | Kind::Name) {
        parser.at += 1;
    }
    parser.expect(Kind::Import)?;
    if parser.kind() == Kind::Star {
        parser.at += 1;
        return Ok(Plan::Words);
    }
    let is_wrapped = parser.kind() == Kind::OpenParen;
    parser.at += usize::from(is_wrapped);
    let names = parser.at as u32;
    while parser.kind() == Kind::Name {
        parser.at += 1;
        if parser.kind() == Kind::As {
            parser.at += 1;
            parser.expect(Kind::Name)?;
        }
        if parser.kind() != Kind::Comma {
            break;
        }
        parser.at += 1;
    }
    if is_wrapped {
        parser.expect(Kind::CloseParen)?;
    } else if parser.kind_at(parser.at - 1) == Kind::Comma {
        return parser.fail("a trailing comma here needs parentheses around the names");
    }
    Ok(Plan::From { names })
}

fn definition(parser: &mut Parser, head: Head) -> Result<Plan, Unformattable> {
    parser.expect(Kind::Name)?;
    let mut types = NONE;
    if parser.kind() == Kind::OpenBracket {
        types = parser.at as u32;
        parser.at = parser.tokens[parser.at].pair as usize + 1;
    }
    let open = parser.at as u32;
    if head == Head::Class {
        if parser.kind() != Kind::OpenParen {
            return Ok(Plan::Definition {
                types,
                open: NONE,
                items: NONE,
                returns: NONE,
            });
        }
        let items = parser.arguments()?;
        return Ok(Plan::Definition {
            types,
            open,
            items,
            returns: NONE,
        });
    }
    parser.expect(Kind::OpenParen)?;
    let mut links = Links::new();
    while parser.kind() != Kind::CloseParen {
        let parameter = parser.parameter(true)?;
        links.push(parser.tree, parameter);
        if parser.kind() != Kind::Comma {
            break;
        }
        parser.at += 1;
    }
    parser.expect(Kind::CloseParen)?;
    let returns = if parser.kind() == Kind::Arrow {
        parser.at += 1;
        parser.expressions()?
    } else {
        NONE
    };
    Ok(Plan::Definition {
        types,
        open,
        items: links.first,
        returns,
    })
}
