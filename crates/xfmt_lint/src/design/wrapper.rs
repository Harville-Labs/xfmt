//! Finds where a component hands on the classes that it gets.

use xfmt_syntax::{
    Attribute, AttributeKind, ComponentReader, Framework, Grammar, Markup, Node, NodeKind, Syntax,
    script,
};

use super::{
    ClassLinter,
    markup::{Import, Value, constants, imports, jsx_sites},
    pieces::{Piece, close_of, split_at},
};
use crate::code::word;

/// A name, and the module that has it.
pub type Place = (String, String);

/// What the code of a component calls the classes that it gets.
#[derive(Default)]
struct Own<'a> {
    names: Vec<&'a str>,
    /// Objects with a `class` in them.
    objects: Vec<&'a str>,
}

impl ClassLinter {
    /// Finds what gets the classes of the component that a file exports as `name`.
    pub fn follow_classes(
        &mut self,
        syntax: &'static Syntax,
        source: &str,
        name: &str,
    ) -> Vec<Place> {
        let Grammar::Component(framework) = syntax.grammar else {
            let code = self.lexer.file(syntax, source.as_bytes(), 0..source.len());
            return exported(source, &code, syntax.grammar.has_jsx(), name);
        };
        let reader = ComponentReader::new(framework);
        let Ok((component, markup)) = reader.read_markup(source.as_bytes()) else {
            return Vec::new();
        };
        let scripts = component.scripts.iter().map(|embedded| {
            let range = embedded.start..embedded.end;
            self.lexer
                .file(script(embedded.dialect), source.as_bytes(), range)
        });
        let scripts: Vec<_> = scripts.collect();
        let mut file = Wrapper {
            framework,
            source,
            markup: &markup,
            own: Own::default(),
            falls_through: framework == Framework::Vue,
        };
        for code in &scripts {
            file.read_props(code);
        }
        let imports: Vec<_> = scripts
            .iter()
            .flat_map(|code| imports(source, code))
            .collect();
        file.elements_with_classes()
            .filter_map(|element| place_of(element, &imports))
            .collect()
    }
}

fn place_of(element: &str, imports: &[Import]) -> Option<Place> {
    let import = imports.iter().find(|import| import.is_for(element))?;
    Some((import.name_in(element).to_owned(), import.from.to_owned()))
}

struct Wrapper<'a> {
    framework: Framework,
    source: &'a str,
    markup: &'a Markup,
    own: Own<'a>,
    /// Whether the only element at the top gets the classes without being told.
    falls_through: bool,
}

impl<'a> Wrapper<'a> {
    fn text(&self, piece: &Piece) -> &'a str {
        &self.source[piece.start..piece.end]
    }

    fn read_props(&mut self, code: &[Piece]) {
        self.own.objects.extend(match self.framework {
            Framework::Svelte => ["$$props", "$$restProps"],
            Framework::Vue => ["$props", "$attrs"],
        });
        for (at, piece) in code.iter().enumerate() {
            match self.text(piece) {
                "$props" | "defineProps" | "withDefaults" => self.read_declaration(code, at),
                "export" if code.get(at + 1).is_some_and(|next| next.code.is(b'{')) => {
                    self.read_renamed(code, at + 1);
                }
                "inheritAttrs" => self.falls_through = false,
                _ => {}
            }
        }
        let known = constants(self.source.as_bytes(), code);
        let derived = known.iter().filter(|(_, value)| {
            let mut words = value.iter().map(|piece| self.text(piece));
            words.any(|word| self.own.names.contains(&word))
        });
        let derived: Vec<_> = derived
            .filter_map(|(name, _)| std::str::from_utf8(name).ok())
            .collect();
        self.own.names.extend(derived);
    }

    /// Reads the names before the `=` in `let { class: a, ...rest } = $props()`.
    fn read_declaration(&mut self, code: &[Piece], call: usize) {
        if self.framework == Framework::Vue {
            let end = code[call..].iter().skip(1).position(|piece| {
                piece.starts_line && piece.code.is_word() && !piece.code.is(b'}')
            });
            let end = end.map_or(code.len(), |end| call + 1 + end);
            let mut declared = code[call..end.max(call + 1)].iter();
            self.falls_through &= !declared.any(|piece| self.text(piece) == "class");
        }
        let starts = |piece: &Piece| matches!(piece.code, word::LET | word::CONST);
        let Some(start) = code[..call].iter().rposition(starts) else {
            return;
        };
        let Some(first) = code.get(start + 1) else {
            return;
        };
        if first.code.is_word() {
            self.own.objects.push(self.text(first));
            return;
        }
        let Some(close) = close_of(code, start + 1).filter(|&close| close < call) else {
            return;
        };
        let inner = &code[start + 2..close];
        let mut rest = None;
        let mut has_class = false;
        for entry in split_at(inner, b',') {
            let entry = &inner[entry];
            let words: Vec<_> = entry.iter().filter(|piece| piece.code.is_word()).collect();
            let text = self.source[entry[0].start..].trim_start_matches(['"', '\'']);
            if text.starts_with("...") {
                rest = words.first().map(|name| self.text(name));
            } else if text.starts_with("class") && !text.starts_with("className") {
                has_class = true;
                let is_renamed = entry.get(1).is_some_and(|colon| colon.code.is(b':'));
                let renamed = entry.get(2).filter(|_| is_renamed);
                self.own.names.extend(renamed.map(|name| self.text(name)));
            }
        }
        self.own.objects.extend(rest.filter(|_| !has_class));
    }

    /// Reads `export { className as class }`.
    fn read_renamed(&mut self, code: &[Piece], open: usize) {
        let Some(close) = close_of(code, open) else {
            return;
        };
        for entry in code[open + 1..close].windows(3) {
            if self.text(&entry[1]) == "as" && self.text(&entry[2]) == "class" {
                self.own.names.push(self.text(&entry[0]));
            }
        }
    }

    fn elements_with_classes(&self) -> impl Iterator<Item = &'a str> {
        let top = self.top_elements();
        let nodes = self.markup.nodes.iter().enumerate();
        nodes
            .filter(move |(id, node)| {
                node.kind == NodeKind::Element
                    && (top.contains(&(*id as u32)) || self.gets_classes(node))
            })
            .map(|(_, node)| &self.source[node.name.clone()])
    }

    /// The elements at the top of a Vue template, if just one of them can be on the page.
    fn top_elements(&self) -> Vec<u32> {
        let is_template = |id: &u32| {
            let node = &self.markup.nodes[*id as usize];
            node.kind == NodeKind::Element && &self.source[node.name.clone()] == "template"
        };
        let template = self.markup.children(0).find(is_template);
        let Some(template) = template.filter(|_| self.falls_through) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for id in self.markup.children(template) {
            let node = &self.markup.nodes[id as usize];
            let is_choice = || {
                let mut attributes = self.markup.attributes_of(node).iter();
                attributes
                    .any(|attribute| self.source[attribute.name.clone()].starts_with("v-else"))
            };
            match node.kind {
                NodeKind::Comment => {}
                NodeKind::Text if self.source[node.start..node.end].trim().is_empty() => {}
                NodeKind::Element if found.is_empty() || is_choice() => found.push(id),
                _ => return Vec::new(),
            }
        }
        found
    }

    fn gets_classes(&self, node: &Node) -> bool {
        let mut gets = false;
        for attribute in self.markup.attributes_of(node) {
            let name = &self.source[attribute.name.clone()];
            match (self.framework, attribute.kind) {
                (Framework::Svelte, AttributeKind::Braced) => {
                    let inner = &self.source[attribute.start + 1..attribute.end - 1];
                    let spread = inner.trim().strip_prefix("...").map(str::trim);
                    gets |= spread.is_some_and(|spread| self.own.objects.contains(&spread));
                }
                (Framework::Svelte, _) if name == "class" => {
                    let codes = &self.markup.expressions[attribute.expressions.clone()];
                    let mut codes = codes.iter().map(|code| &self.source[code.clone()]);
                    gets = codes.any(|code| self.has_own(code));
                }
                (Framework::Vue, _) if name == "v-bind" => {
                    gets |= self.own.objects.contains(&self.value_of(attribute).trim());
                }
                (Framework::Vue, _) if matches!(name, ":class" | "v-bind:class") => {
                    gets |= self.has_own(self.value_of(attribute));
                }
                _ => {}
            }
        }
        gets
    }

    fn value_of(&self, attribute: &Attribute) -> &'a str {
        &self.source[attribute.value.clone().unwrap_or(0..0)]
    }

    /// Whether some code uses the classes that the component gets.
    fn has_own(&self, code: &str) -> bool {
        let is_part = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
        let mut words = code.split(|letter| !is_part(letter));
        let is_object = |object: &&str| {
            code.match_indices(*object).any(|(at, _)| {
                let rest = &code[at + object.len()..];
                let rest = rest.strip_prefix('?').unwrap_or(rest);
                let rest = rest.strip_prefix(".class");
                !code[..at].ends_with(is_part)
                    && rest.is_some_and(|rest| !rest.starts_with(is_part))
            })
        };
        words.any(|word| self.own.names.contains(&word)) || self.own.objects.iter().any(is_object)
    }
}

/// Follows a name that a script exports to the modules that it comes from.
fn exported(source: &str, code: &[Piece], has_jsx: bool, name: &str) -> Vec<Place> {
    let text = |piece: &Piece| &source[piece.start..piece.end];
    let imports = imports(source, code);
    let mut places = Vec::new();
    let mut components = Vec::new();
    for at in 0..code.len() {
        if text(&code[at]) != "export" {
            continue;
        }
        let from_after = |at: usize| {
            let word = code.get(at).filter(|word| text(word) == "from");
            let module = word.and_then(|_| code.get(at + 1));
            module.map(|module| text(module).trim_matches(['"', '\'']))
        };
        let Some(next) = code.get(at + 1) else {
            break;
        };
        if next.code.is(b'*') {
            places.extend(from_after(at + 2).map(|from| (name.to_owned(), from.to_owned())));
            continue;
        }
        let Some(close) = close_of(code, at + 1) else {
            let is_declared = |piece: &&Piece| {
                let word = text(piece);
                word.starts_with(char::is_uppercase)
            };
            let declared = code[at + 1..].iter().take(4).find(is_declared).map(text);
            components.push((declared, text(next) == "default"));
            continue;
        };
        for entry in split_at(&code[at + 2..close], b',') {
            let entry = &code[at + 2..close][entry];
            let (first, last) = (text(&entry[0]), text(&entry[entry.len() - 1]));
            if last != name {
                continue;
            }
            match from_after(close + 1) {
                Some(from) => places.push((first.to_owned(), from.to_owned())),
                None => places.extend(place_of(first, &imports)),
            }
        }
    }
    if let [(declared, is_default)] = &*components
        && has_jsx
        && (*declared == Some(name) || *is_default && name == "default")
    {
        let sites = jsx_sites(source, code).into_iter();
        let gets_classes = |value: &Value| match value {
            Value::Code(code) => code.iter().any(|piece| text(piece) == "className"),
            _ => false,
        };
        let elements =
            sites.filter(|site| site.attribute == "className" && gets_classes(&site.value));
        places.extend(elements.filter_map(|site| place_of(site.element, &imports)));
    }
    places
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use xfmt_syntax::for_path;

    use super::ClassLinter;

    #[track_caller]
    fn follows(file: &str, source: &str, expected: &[(&str, &str)]) {
        let (_, syntax) = for_path(Path::new(file)).unwrap();
        let name = if file.ends_with(".vue") || file.ends_with(".svelte") {
            "default"
        } else {
            "Save"
        };
        let found = ClassLinter::default().follow_classes(syntax, source, name);
        let found: Vec<_> = found
            .iter()
            .map(|(name, from)| (&**name, &**from))
            .collect();
        assert_eq!(found, expected, "{source}");
    }

    #[test]
    fn svelte_components_that_hand_on_their_classes_are_found() {
        let import = "import { Button } from './ui';";
        for (props, attributes, is_found) in [
            ("let { class: a } = $props();", "class={a}", true),
            (
                "let { class: a = '' }: Props = $props();",
                "class={cn('b', a)}",
                true,
            ),
            ("let { b, ...rest } = $props();", "{...rest}", true),
            (
                "let { b, ...rest } = $props();",
                "class='c' {...rest}",
                true,
            ),
            (
                "let { b, ...rest } = $props();",
                "{...rest} class='c'",
                false,
            ),
            ("let { class: a, ...rest } = $props();", "{...rest}", false),
            ("let props = $props();", "class={props.class}", true),
            ("let props = $props();", "class={props.classes}", false),
            ("let a = ''; export { a as class };", "class='b {a}'", true),
            ("", "{...$$restProps}", true),
            (
                "let { class: a } = $props(); const b = $derived(cn(a));",
                "class={b}",
                true,
            ),
            ("let { class: a } = $props();", "class='a'", false),
            ("let { a } = $props();", "class={a}", false),
        ] {
            let source =
                format!("<script>\n{import}\n{props}\n</script>\n<p><Button {attributes} /></p>\n");
            let expected = [("Button", "./ui")];
            follows("a.svelte", &source, if is_found { &expected } else { &[] });
        }
    }

    #[test]
    fn vue_components_that_hand_on_their_classes_are_found() {
        for (script, template, is_found) in [
            ("", "<Button />", true),
            ("", "<Button v-if=\"a\" /><Button v-else />", true),
            ("", "<Button /><Button />", false),
            ("", "<p><Button /></p>", false),
            ("", "<p><Button v-bind=\"$attrs\" /></p>", true),
            (
                "defineOptions({ inheritAttrs: false });",
                "<Button />",
                false,
            ),
            (
                "const props = defineProps<{ class?: string }>();",
                "<Button />",
                false,
            ),
            (
                "const props = defineProps<{ class?: string }>();",
                "<p><Button :class=\"cn('a', props.class)\" /></p>",
                true,
            ),
        ] {
            let source = format!(
                "<script setup lang=\"ts\">\nimport Button from './b.vue';\n{script}\n</script>\n<template>\n{template}\n</template>\n"
            );
            let found = ClassLinter::default().follow_classes(
                for_path(Path::new("a.vue")).unwrap().1,
                &source,
                "default",
            );
            assert_eq!(!found.is_empty(), is_found, "{source}");
        }
    }

    #[test]
    fn scripts_are_followed_through_what_they_export() {
        follows(
            "a.ts",
            "export { default as Save } from './Save.svelte';",
            &[("default", "./Save.svelte")],
        );
        follows("a.ts", "export * from './b';", &[("Save", "./b")]);
        follows(
            "a.ts",
            "import S from './S.svelte';\nexport { S as Save, T };",
            &[("default", "./S.svelte")],
        );
        let component = "import { Button } from './ui';\nexport function Save({ className }) {\n  return <Button className={cn('a', className)} />;\n}\n";
        follows("a.tsx", component, &[("Button", "./ui")]);
        follows(
            "a.tsx",
            &component.replace("cn('a', className)", "'a'"),
            &[],
        );
        follows(
            "a.tsx",
            &format!("{component}export const Other = 1;\n"),
            &[],
        );
    }
}
