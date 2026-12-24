#![allow(clippy::unwrap_used)]

use xfmt_syntax::{ComponentReader, Framework, Markup, NodeKind};

fn outline(source: &str, markup: &Markup, id: u32) -> String {
    let node = markup.get(id).unwrap();
    let name = &source[node.name.clone()];
    let children: Vec<_> = markup
        .children(id)
        .map(|child| outline(source, markup, child))
        .collect();
    let inside = children.join(" ");
    match node.kind {
        NodeKind::Text => format!("{:?}", &source[node.start..node.end]),
        NodeKind::Expression => format!("{{{}}}", &source[node.inner.clone()]),
        NodeKind::Root => inside,
        kind => format!("{kind:?} {name}({inside})"),
    }
}

fn read(framework: Framework, source: &str) -> Result<String, (&'static str, usize)> {
    let reader = ComponentReader::new(framework);
    match reader.read_markup(source.as_bytes()) {
        Ok((_, markup)) => Ok(outline(source, &markup, 0)),
        Err(problem) => Err((problem.reason, problem.offset)),
    }
}

#[test]
fn elements_blocks_and_branches_hold_what_is_in_them() {
    let source = "{#if a}<p b={c}>d<br>{e}</p>{:else if f}{@html g}{:else}{/if}<!-- h -->";
    assert_eq!(
        read(Framework::Svelte, source).unwrap(),
        "Block if(Branch if(Element p(\"d\" Element br() {e})) Branch else if(Tag html()) Branch else()) Comment ()"
    );
}

#[test]
fn vue_has_interpolations_and_no_blocks() {
    let source = "<template><p>{{ a }} {b}</p></template>";
    assert_eq!(
        read(Framework::Vue, source).unwrap(),
        "Element template(Element p({ a } \" {b}\"))"
    );
}

#[test]
fn attributes_keep_their_names_values_and_expressions() {
    let source = "<A b='c {d}' e {...f} /* g */ h={i}/>";
    let reader = ComponentReader::new(Framework::Svelte);
    let (_, markup) = reader.read_markup(source.as_bytes()).unwrap();
    let element = markup.children(0).next().unwrap();
    let attributes = markup.attributes_of(&markup.nodes[element as usize]);
    let texts: Vec<_> = attributes
        .iter()
        .map(|attribute| &source[attribute.start..attribute.end])
        .collect();
    assert_eq!(texts, ["b='c {d}'", "e", "{...f}", "/* g */", "h={i}"]);
    let value = attributes[0].value.clone().unwrap();
    assert_eq!(&source[value], "c {d}");
    let expressions = &markup.expressions[attributes[4].expressions.clone()];
    assert_eq!(&source[expressions[0].clone()], "{i}");
}

#[test]
fn missing_closing_tags_are_reported_where_they_are_missing() {
    for (source, offset) in [("<p><b></p>", 3), ("{#if a}<b>{/if}", 7), ("<p>", 0)] {
        let problem = read(Framework::Svelte, source).unwrap_err();
        assert_eq!(problem.1, offset, "{source}");
    }
}
