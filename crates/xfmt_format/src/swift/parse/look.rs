use super::{super::token::Kind, Flavor, cursor::Cursor};

pub(super) fn is_modifier(word: &str) -> bool {
    matches!(
        word,
        "__consuming"
            | "__setter_access"
            | "_const"
            | "_local"
            | "async"
            | "borrowing"
            | "consuming"
            | "convenience"
            | "distributed"
            | "dynamic"
            | "fileprivate"
            | "final"
            | "indirect"
            | "infix"
            | "internal"
            | "isolated"
            | "lazy"
            | "mutating"
            | "nonisolated"
            | "nonmutating"
            | "open"
            | "optional"
            | "override"
            | "package"
            | "postfix"
            | "prefix"
            | "private"
            | "public"
            | "reasync"
            | "required"
            | "rethrows"
            | "sending"
            | "static"
            | "unowned"
            | "weak"
    )
}

pub(super) fn takes_detail(word: &str) -> bool {
    matches!(
        word,
        "fileprivate"
            | "internal"
            | "nonisolated"
            | "package"
            | "private"
            | "public"
            | "unowned"
            | "open"
    )
}

impl Cursor<'_> {
    pub fn takes_attribute_arguments(&self) -> bool {
        if !self.is_inline(Kind::LeftParen) {
            return false;
        }
        if !self.current.is_spaced {
            return true;
        }
        let mut look = *self;
        look.skip_single();
        look.is(Kind::At) || look.starts_declaration(false)
    }

    fn skip_attribute(&mut self) {
        self.advance();
        let word = if self.is_module_selector() {
            ""
        } else {
            self.word()
        };
        match word {
            "_local" | "_noMetadata" | "async" | "escaping" | "noDerivative" | "noescape"
            | "preconcurrency" | "retroactive" | "Sendable" | "unchecked" | "autoclosure" => {
                self.advance();
                return;
            }
            "rethrows" => self.advance(),
            _ => {
                if !self.can_parse_simple_type() {
                    return;
                }
            }
        }
        if self.takes_attribute_arguments() {
            self.skip_single();
        }
    }

    pub fn skip_attributes(&mut self) -> bool {
        let has_attribute = self.is(Kind::At);
        while self.is(Kind::At) {
            self.skip_attribute();
        }
        has_attribute
    }

    /// Goes past an `#if` that holds nothing but attributes.
    pub fn skip_conditional_attributes(&mut self) -> bool {
        let mut has_attribute = false;
        loop {
            self.advance();
            self.skip_line();
            loop {
                if self.is(Kind::At) {
                    has_attribute |= self.skip_attributes();
                } else if self.is(Kind::PoundIf) {
                    if !self.skip_conditional_attributes() {
                        break;
                    }
                    has_attribute = true;
                } else {
                    break;
                }
            }
            if !self.is_any(&[Kind::PoundElse, Kind::PoundElseif]) {
                return has_attribute && self.eat_ahead(Kind::PoundEndif);
            }
        }
    }

    pub fn starts_attribute(&self) -> bool {
        self.is(Kind::At) || (self.is(Kind::PoundIf) && { *self }.skip_conditional_attributes())
    }

    pub fn starts_declaration(&self, is_required: bool) -> bool {
        if !matches!(
            self.current.kind,
            Kind::At | Kind::PoundIf | Kind::Pound | Kind::Identifier | Kind::Keyword
        ) {
            return false;
        }
        let mut look = *self;
        let mut has_attribute = false;
        while look.starts_attribute() {
            if look.is(Kind::At) {
                look.skip_attributes();
            } else {
                look.skip_conditional_attributes();
            }
            has_attribute = true;
        }
        if has_attribute {
            if look.is_any(&[Kind::RightBrace, Kind::Eof, Kind::PoundEndif]) {
                return true;
            }
            if look.is(Kind::String) {
                return false;
            }
        }
        let mut has_modifier = false;
        while is_modifier(look.word()) {
            let word = look.word();
            has_modifier = true;
            look.advance();
            if word != "open" && takes_detail(word) && look.is(Kind::LeftParen) {
                look.skip_single();
            }
        }
        if look.is(Kind::Pound) {
            return has_attribute || has_modifier || is_required;
        }
        match look.word() {
            "import" | "class" | "enum" | "struct" | "protocol" | "associatedtype"
            | "typealias" | "extension" | "func" | "subscript" | "init" | "deinit" | "operator"
            | "precedencegroup" | "var" | "let" => true,
            "case" => is_required,
            "actor" => look.peek_is(Kind::Identifier),
            "macro" => look.peek_is(Kind::Identifier),
            "using" => {
                let next = look.after();
                !has_attribute
                    && !has_modifier
                    && !next.current.starts_line
                    && next.is_any(&[Kind::At, Kind::Identifier])
            }
            _ => is_required && (has_attribute || has_modifier),
        }
    }

    pub fn starts_statement(&self, prefers_expression: bool) -> bool {
        let mut look = *self;
        if look.is(Kind::Identifier) && look.peek_is(Kind::Colon) {
            look.advance();
            look.advance();
        }
        match look.word() {
            "return" | "throw" | "defer" | "if" | "guard" | "while" | "do" | "for" | "break"
            | "continue" | "fallthrough" | "switch" => true,
            "repeat" => look.peek_is(Kind::LeftBrace),
            "yield" | "discard" => look.prefixes_expression(Flavor::Basic, false, true),
            "try" if !prefers_expression => {
                look.advance();
                !matches!(look.word(), "if" | "switch") && look.starts_statement(false)
            }
            _ => false,
        }
    }

    pub fn starts_switch_case(&self) -> bool {
        let mut look = *self;
        look.skip_attributes();
        matches!(look.word(), "case" | "default")
    }

    pub fn starts_conditional_switch_cases(&self) -> bool {
        let mut look = *self;
        while look.is_any(&[Kind::PoundIf, Kind::PoundElseif, Kind::PoundElse]) {
            look.advance();
            look.skip_line();
        }
        look.starts_switch_case()
    }

    /// Whether a contextual keyword such as `each` comes before an expression.
    pub fn prefixes_expression(
        &self,
        flavor: Flavor,
        accepts_closure: bool,
        prefers_postfix: bool,
    ) -> bool {
        let next = self.after();
        if next.current.starts_line {
            return false;
        }
        match next.current.kind {
            Kind::Identifier
            | Kind::Dollar
            | Kind::Wildcard
            | Kind::Integer
            | Kind::Float
            | Kind::String
            | Kind::MultilineString
            | Kind::Regex
            | Kind::PrefixAmpersand
            | Kind::PrefixOperator
            | Kind::At
            | Kind::Backslash
            | Kind::Pound => true,
            Kind::Keyword => matches!(
                next.text(),
                "Any"
                    | "Self"
                    | "self"
                    | "super"
                    | "init"
                    | "true"
                    | "false"
                    | "nil"
                    | "repeat"
                    | "try"
                    | "if"
                    | "switch"
            ),
            Kind::Period | Kind::LeftParen | Kind::LeftSquare => {
                !prefers_postfix && next.current.is_spaced
            }
            Kind::LeftBrace => accepts_closure && next.is_trailing_closure(flavor),
            _ => false,
        }
    }

    fn starts_set_accessor(&self) -> bool {
        let mut look = self.after();
        if matches!(look.word(), "didSet" | "willSet" | "init") {
            return true;
        }
        if !look.is(Kind::At) {
            return false;
        }
        if look.after().is_word("_accessorBlock") {
            return true;
        }
        while look.eat_ahead(Kind::At) {
            if !look.eat_ahead(Kind::Identifier) {
                return false;
            }
            if look.is(Kind::LeftParen) {
                look.skip_single();
            }
        }
        matches!(look.word(), "didSet" | "willSet" | "init")
    }

    pub fn starts_accessor_block(&self) -> bool {
        self.starts_set_accessor()
    }

    pub fn is_trailing_closure(&self, flavor: Flavor) -> bool {
        let next = self.after();
        if self.starts_set_accessor() || next.is_word("case") {
            return false;
        }
        if flavor != Flavor::Condition {
            return true;
        }
        if next.current.starts_line {
            return false;
        }
        let mut look = *self;
        look.skip_single();
        match look.current.kind {
            Kind::LeftBrace | Kind::Comma => true,
            Kind::LeftSquare
            | Kind::LeftParen
            | Kind::Period
            | Kind::PostfixQuestion
            | Kind::InfixQuestion
            | Kind::Exclamation
            | Kind::Colon
            | Kind::Equal
            | Kind::PostfixOperator
            | Kind::BinaryOperator => !look.current.starts_line,
            Kind::Keyword => match look.text() {
                "where" => true,
                "is" | "as" => !look.current.starts_line,
                _ => false,
            },
            _ => false,
        }
    }

    pub fn starts_labeled_closure(&self) -> bool {
        self.is_argument_label()
            && !self.is(Kind::Dollar)
            && !self.is_word("default")
            && self.peek_is(Kind::Colon)
            && self.after().peek_is(Kind::LeftBrace)
    }

    pub fn starts_closure_signature(&self) -> bool {
        let mut look = *self;
        while look.is(Kind::At) {
            let mut name = look.after();
            if !name.is(Kind::Identifier) {
                break;
            }
            if !name.can_parse_simple_type() {
                return false;
            }
            if name.takes_attribute_arguments() {
                name.skip_single();
            }
            look = name;
        }
        if look.is(Kind::LeftSquare) {
            look.skip_single();
        }
        if look.is(Kind::LeftParen) {
            look.skip_single();
        } else if look.is_any(&[Kind::Identifier, Kind::Wildcard]) {
            loop {
                if !look.is_any(&[Kind::Identifier, Kind::Wildcard]) {
                    return false;
                }
                look.advance();
                if look.eat_ahead(Kind::Colon) && !look.can_parse_type() {
                    break;
                }
                if !look.eat_ahead(Kind::Comma) {
                    break;
                }
            }
        }
        look.skip_effects();
        if look.eat_ahead(Kind::Arrow) {
            if !look.can_parse_type() {
                return false;
            }
            look.skip_effects();
            return true;
        }
        look.is_word("in")
    }

    pub fn starts_argument_names(&self, allows_empty: bool) -> bool {
        if !self.is_inline(Kind::LeftParen) {
            return false;
        }
        let mut look = self.after();
        if look.is(Kind::RightParen) {
            return allows_empty;
        }
        while !look.is(Kind::RightParen) {
            if !look.is_argument_label() || look.is(Kind::Dollar) {
                return false;
            }
            look.advance();
            if !look.eat_ahead(Kind::Colon) {
                return false;
            }
        }
        true
    }

    /// Whether an `#if` holds the next calls of a chain, as in `view #if DEBUG .border() #endif`.
    pub fn starts_postfix_condition(&self) -> bool {
        let mut look = *self;
        while look.is(Kind::PoundIf) {
            look.advance();
            look.skip_line();
        }
        look.is(Kind::Period) && {
            let next = look.after();
            next.is_any(&[Kind::Identifier, Kind::Keyword])
        }
    }
}
