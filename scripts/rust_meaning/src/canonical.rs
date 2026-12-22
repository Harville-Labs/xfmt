use std::mem;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use syn::{
    Arm, Attribute, Block, Expr, ExprClosure, ExprMacro, File, Item, Lit, Meta, Pat, Path,
    PathArguments, Stmt, Type, UseTree, Visibility, parse_quote,
    visit_mut::{self, VisitMut},
};

use crate::fixes::Shortened;

pub fn parsed(source: &str, accepts_fixes: bool) -> Option<Vec<String>> {
    let mut file = syn::parse_file(source).ok()?;
    if accepts_fixes {
        Shortened.visit_file_mut(&mut file);
    }
    Canonical.visit_file_mut(&mut file);
    Some(flat(file.into_token_stream()))
}

pub fn tokens(source: &str) -> Option<Vec<String>> {
    Some(flat(source.parse().ok()?))
}

fn flat(stream: TokenStream) -> Vec<String> {
    let mut words = Vec::new();
    push(stream, &mut words);
    words
}

fn push(stream: TokenStream, words: &mut Vec<String>) {
    for tree in stream {
        match tree {
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                };
                if open == "{" && words.last().is_some_and(|word| word == ",") {
                    words.pop();
                }
                words.push(open.to_owned());
                push(group.stream(), words);
                if words.last().is_some_and(|word| word == ",") {
                    words.pop();
                }
                words.push(close.to_owned());
            }
            other => {
                let text = other.to_string();
                let ends = matches!(text.as_str(), ">" | "{" | ";" | "=");
                if ends && words.last().is_some_and(|word| word == ",") {
                    words.pop();
                }
                if text.starts_with(|first: char| first.is_ascii_digit()) && text.contains('.') {
                    for part in text.split('.') {
                        words.extend([part.to_owned(), ".".to_owned()]);
                    }
                    words.pop();
                    continue;
                }
                words.push(text);
            }
        }
    }
}

/// The tokens of a macro call, which it can see, as one word. Only the spaces in its doc comments
/// may differ, as in any doc comment.
fn exact(stream: TokenStream) -> TokenStream {
    let mut words = Vec::new();
    push_exact(stream, &mut words);
    proc_macro2::Literal::string(&words.join("\u{1}")).into_token_stream()
}

fn push_exact(stream: TokenStream, words: &mut Vec<String>) {
    for tree in stream {
        if let TokenTree::Group(group) = tree {
            words.push(format!("{:?}(", group.delimiter()));
            push_exact(group.stream(), words);
            words.push(")".to_owned());
            continue;
        }
        let text = tree.to_string();
        let is_doc = words.ends_with(&["doc".to_owned(), "=".to_owned()]);
        if is_doc && let Ok(text) = syn::parse_str::<syn::LitStr>(&text) {
            words.push(plain_doc(&text.value()));
        } else if text.starts_with(|first: char| first.is_ascii_digit()) && text.contains('.') {
            for part in text.split('.') {
                words.extend([part.to_owned(), ".".to_owned()]);
            }
            words.pop();
        } else {
            words.push(text);
        }
    }
}

fn plain_doc(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.trim().trim_start_matches('*').trim())
        .collect();
    lines.join("\n")
}

struct Canonical;

fn sole_expression(block: &mut Block) -> Option<Expr> {
    match block.stmts.as_mut_slice() {
        [Stmt::Expr(inner, None)] => Some(mem::replace(inner, Expr::Verbatim(TokenStream::new()))),
        [Stmt::Macro(call)] if call.semi_token.is_none() => Some(Expr::Macro(ExprMacro {
            attrs: call.attrs.clone(),
            mac: call.mac.clone(),
        })),
        _ => None,
    }
}

fn without_braces(body: &mut Expr) {
    while let Expr::Block(block) = body {
        if !block.attrs.is_empty() || block.label.is_some() {
            return;
        }
        match sole_expression(&mut block.block) {
            Some(inner) => *body = inner,
            None => return,
        }
    }
}

/// Takes the braces and the semicolon away from a body like `{ return 1; }`.
fn without_lone_jump(body: &mut Expr) {
    if let Expr::Block(block) = &*body
        && let [Stmt::Expr(jump, Some(_))] = block.block.stmts.as_slice()
        && matches!(jump, Expr::Return(_) | Expr::Break(_) | Expr::Continue(_))
        && block.attrs.is_empty()
        && block.label.is_none()
    {
        *body = jump.clone();
    }
}

fn is_empty_statement(statement: &Stmt) -> bool {
    matches!(statement, Stmt::Expr(Expr::Verbatim(tokens), Some(_)) if tokens.is_empty())
}

fn import_paths(prefix: &str, tree: &UseTree, paths: &mut Vec<String>) {
    match tree {
        UseTree::Path(path) => {
            import_paths(&format!("{prefix}{}::", path.ident), &path.tree, paths);
        }
        UseTree::Name(name) => paths.push(format!("{prefix}{}", name.ident)),
        UseTree::Rename(name) => paths.push(format!("{prefix}{} as {}", name.ident, name.rename)),
        UseTree::Glob(_) => paths.push(format!("{prefix}*")),
        UseTree::Group(group) => {
            for item in &group.items {
                import_paths(prefix, item, paths);
            }
        }
    }
}

fn sort_key(item: &Item) -> Option<(u8, Vec<String>)> {
    let words = |tokens: TokenStream| flat(tokens);
    match item {
        Item::Use(item) => {
            let mut paths = Vec::new();
            let root = if item.leading_colon.is_some() {
                "::"
            } else {
                ""
            };
            import_paths(root, &item.tree, &mut paths);
            paths.sort();
            paths.dedup();
            let mut key = words(item.vis.to_token_stream());
            for attribute in &item.attrs {
                key.extend(words(attribute.to_token_stream()));
            }
            key.extend(paths);
            Some((0, key))
        }
        Item::Mod(module) if module.content.is_none() => Some((1, words(item.to_token_stream()))),
        Item::ExternCrate(_) => Some((2, words(item.to_token_stream()))),
        _ => None,
    }
}

fn sort_runs<T>(items: &mut [T], item: impl Fn(&T) -> Option<&Item>, replace: impl Fn(Item) -> T) {
    let key = |value: &T| item(value).and_then(sort_key);
    let mut start = 0;
    while start < items.len() {
        let Some((kind, _)) = key(&items[start]) else {
            start += 1;
            continue;
        };
        let same = |value: &&T| key(value).is_some_and(|(other, _)| other == kind);
        let length = items[start..].iter().take_while(same).count();
        let run = &mut items[start..start + length];
        run.sort_by_cached_key(key);
        if kind == 0 {
            for value in run {
                let words = key(value).unwrap_or_default().1.join(" ");
                *value = replace(Item::Verbatim(words.into_token_stream()));
            }
        }
        start += length;
    }
}

impl VisitMut for Canonical {
    fn visit_file_mut(&mut self, file: &mut File) {
        visit_mut::visit_file_mut(self, file);
        file.items.retain(|item| !is_empty_import(item));
        sort_runs(&mut file.items, itself, |item| item);
    }

    fn visit_item_mod_mut(&mut self, module: &mut syn::ItemMod) {
        visit_mut::visit_item_mod_mut(self, module);
        if let Some((_, items)) = &mut module.content {
            items.retain(|item| !is_empty_import(item));
            sort_runs(items, itself, |item| item);
        }
    }

    fn visit_block_mut(&mut self, block: &mut Block) {
        visit_mut::visit_block_mut(self, block);
        block
            .stmts
            .retain(|statement| !is_empty_statement(statement));
        if let Some(Stmt::Expr(Expr::Return(_) | Expr::Break(_) | Expr::Continue(_), semi)) =
            block.stmts.last_mut()
        {
            *semi = Some(Default::default());
        }
        for statement in &mut block.stmts {
            if let Stmt::Expr(Expr::While(_) | Expr::ForLoop(_), semi) = statement {
                *semi = None;
            }
        }
        let item = |statement: &Stmt| match statement {
            Stmt::Item(item) => Some(item.clone()),
            _ => None,
        };
        let mut items: Vec<(Option<Item>, Stmt)> = block
            .stmts
            .drain(..)
            .map(|statement| (item(&statement), statement))
            .collect();
        sort_runs(
            &mut items,
            |pair| pair.0.as_ref(),
            |item| (None, Stmt::Item(item)),
        );
        block.stmts = items.into_iter().map(|pair| pair.1).collect();
    }

    fn visit_expr_closure_mut(&mut self, closure: &mut ExprClosure) {
        visit_mut::visit_expr_closure_mut(self, closure);
        if matches!(closure.output, syn::ReturnType::Default) {
            without_braces(&mut closure.body);
            without_lone_jump(&mut closure.body);
        }
    }

    fn visit_arm_mut(&mut self, arm: &mut Arm) {
        visit_mut::visit_arm_mut(self, arm);
        without_braces(&mut arm.body);
        without_lone_jump(&mut arm.body);
        arm.comma = Some(Default::default());
    }

    fn visit_expr_mut(&mut self, expression: &mut Expr) {
        while let Expr::Paren(outer) = expression
            && outer.attrs.is_empty()
            && let Expr::Paren(inner) = &mut *outer.expr
        {
            *expression = Expr::Paren(inner.clone());
        }
        visit_mut::visit_expr_mut(self, expression);
        if let Expr::Tuple(tuple) = expression
            && tuple.elems.len() == 1
        {
            tuple.elems.push(parse_quote!(one_element));
        }
    }

    fn visit_type_mut(&mut self, kind: &mut Type) {
        visit_mut::visit_type_mut(self, kind);
        if let Type::Tuple(tuple) = kind
            && tuple.elems.len() == 1
        {
            tuple.elems.push(parse_quote!(one_element));
        }
    }

    fn visit_pat_mut(&mut self, pattern: &mut Pat) {
        if let Pat::Or(or) = pattern {
            or.leading_vert = None;
            if or.cases.len() == 1
                && let Some(only) = or.cases.pop()
            {
                *pattern = only.into_value();
            }
        }
        visit_mut::visit_pat_mut(self, pattern);
        if let Pat::Tuple(tuple) = pattern
            && tuple.elems.len() == 1
            && !matches!(tuple.elems.first(), Some(Pat::Rest(_)))
        {
            tuple.elems.push(parse_quote!(one_element));
        }
    }

    fn visit_path_mut(&mut self, path: &mut Path) {
        visit_mut::visit_path_mut(self, path);
        for segment in &mut path.segments {
            if let PathArguments::AngleBracketed(arguments) = &mut segment.arguments {
                arguments.colon2_token = None;
                if arguments.args.is_empty() {
                    segment.arguments = PathArguments::None;
                }
            }
        }
    }

    fn visit_abi_mut(&mut self, abi: &mut syn::Abi) {
        if abi.name.is_none() {
            abi.name = Some(parse_quote!("C"));
        }
    }

    fn visit_visibility_mut(&mut self, visibility: &mut Visibility) {
        if let Visibility::Restricted(restricted) = visibility
            && let Some(name) = restricted.path.get_ident()
            && ["crate", "self", "super"].iter().any(|word| name == word)
        {
            restricted.in_token = None;
        }
    }

    fn visit_macro_mut(&mut self, call: &mut syn::Macro) {
        visit_mut::visit_macro_mut(self, call);
        if call.path.is_ident("macro_rules")
            && flat(call.tokens.clone())
                .last()
                .is_some_and(|word| word != ";")
        {
            call.tokens.extend(quote::quote!(;));
        }
        if call.path.is_ident("vec") {
            call.delimiter = syn::MacroDelimiter::Bracket(Default::default());
            call.tokens = vec_items(call);
        } else {
            call.tokens = exact(call.tokens.clone());
        }
    }

    fn visit_attributes_mut(&mut self, attributes: &mut Vec<Attribute>) {
        let mut merged: Vec<Attribute> = Vec::new();
        for mut attribute in attributes.drain(..) {
            if let Meta::NameValue(value) = &mut attribute.meta
                && value.path.is_ident("doc")
                && let Expr::Lit(literal) = &mut value.value
                && let Lit::Str(text) = &mut literal.lit
            {
                *text = syn::LitStr::new(&plain_doc(&text.value()), text.span());
            }
            let is_derive = |attribute: &Attribute| attribute.path().is_ident("derive");
            if is_derive(&attribute)
                && let Some(last) = merged.last_mut().filter(|last| is_derive(last))
                && let (Meta::List(first), Meta::List(second)) = (&mut last.meta, &attribute.meta)
            {
                let (left, right) = (&first.tokens, &second.tokens);
                let ends = flat(left.clone()).last().is_none_or(|word| word == ",");
                let comma = (!ends).then(<syn::Token![,]>::default);
                first.tokens = quote::quote!(#left #comma #right);
                continue;
            }
            merged.push(attribute);
        }
        *attributes = merged;
    }
}

/// `vec!` only reads expressions, so its items are ordinary code.
fn vec_items(call: &syn::Macro) -> TokenStream {
    type Items = syn::punctuated::Punctuated<Expr, syn::Token![,]>;
    let Ok(mut items) = call.parse_body_with(Items::parse_terminated) else {
        return call.tokens.clone();
    };
    for item in &mut items {
        Canonical.visit_expr_mut(item);
    }
    items.into_token_stream()
}

fn itself(item: &Item) -> Option<&Item> {
    Some(item)
}

fn is_empty_import(item: &Item) -> bool {
    let Item::Use(item) = item else { return false };
    let mut paths = Vec::new();
    import_paths("", &item.tree, &mut paths);
    paths.is_empty()
}
