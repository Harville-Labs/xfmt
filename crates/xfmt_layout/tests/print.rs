use xfmt_layout::{Breaks, Doc, Group, Origin, Page, Printer, Text};

fn text(doc: &mut Doc, text: &str) {
    let start = doc.scratch().len() as u32;
    doc.scratch().extend_from_slice(text.as_bytes());
    let end = start + text.len() as u32;
    let text = Text {
        origin: Origin::Scratch,
        start,
        end,
    };
    doc.text(text, (end - start) as usize);
}

fn bracket(doc: &mut Doc, group: Group, contents: impl Fn(&mut Doc)) {
    doc.open(group);
    doc.byte(b'(');
    doc.indent(Breaks::WithGroup);
    doc.line(false, Breaks::WithGroup);
    contents(doc);
    doc.if_broken(b',');
    doc.dedent(Breaks::WithGroup);
    doc.line(false, Breaks::WithGroup);
    doc.byte(b')');
    doc.close();
}

fn words(doc: &mut Doc, words: &[&str]) {
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            doc.byte(b',');
            doc.line(true, Breaks::WithGroup);
        }
        text(doc, word);
    }
}

fn print(limit: usize, build: impl Fn(&mut Doc)) -> String {
    let mut doc = Doc::default();
    build(&mut doc);
    let page = Page {
        limit,
        indent_width: 4,
        indent: 0,
        column: 0,
    };
    let mut out = Vec::new();
    Printer::default().print(&mut doc, b"", page, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn a_group_breaks_only_when_it_passes_the_limit() {
    let call = |doc: &mut Doc| bracket(doc, Group::Fits, |doc| words(doc, &["one", "two"]));
    assert_eq!(print(10, call), "(one, two)");
    assert_eq!(print(9, call), "(\n    one,\n    two,\n)");
}

#[test]
fn an_inner_group_breaks_only_when_its_own_line_is_too_long() {
    let nested = |doc: &mut Doc| {
        bracket(doc, Group::Fits, |doc| {
            bracket(doc, Group::Fits, |doc| words(doc, &["one", "two"]));
        });
    };
    assert_eq!(
        print(11, nested),
        "(\n    (\n        one,\n        two,\n    ),\n)"
    );
    assert_eq!(print(12, nested), "((one, two))");
}

#[test]
fn a_hugged_bracket_adds_no_level_of_its_own() {
    let hugged = |doc: &mut Doc| {
        doc.open(Group::Hug);
        doc.byte(b'[');
        let group = doc.open(Group::Fits);
        doc.close();
        bracket(doc, Group::Independent(group), |doc| {
            words(doc, &["first", "second"]);
        });
        doc.byte(b']');
        doc.close();
    };
    assert_eq!(print(20, hugged), "[(first, second)]");
    assert_eq!(print(15, hugged), "[(\n    first,\n    second,\n)]");
}

#[test]
fn a_hard_line_breaks_every_group_around_it() {
    let forced = |doc: &mut Doc| {
        bracket(doc, Group::Fits, |doc| {
            bracket(doc, Group::Fits, |doc| {
                text(doc, "a");
                doc.hard_line();
                text(doc, "b");
            });
        });
    };
    assert_eq!(
        print(80, forced),
        "(\n    (\n        a\n        b,\n    ),\n)"
    );
}

#[test]
fn nested_groups_print_in_linear_time_and_constant_stack() {
    let depth = 200_000;
    let nested = |doc: &mut Doc| {
        for _ in 0..depth {
            doc.open(Group::Fits);
            doc.byte(b'(');
            doc.line(false, Breaks::WithGroup);
        }
        for _ in 0..depth {
            doc.byte(b')');
            doc.close();
        }
    };
    assert_eq!(print(80, nested).matches('(').count(), depth);
}
