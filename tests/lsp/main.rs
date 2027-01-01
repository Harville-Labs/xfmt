#![allow(clippy::unwrap_used)]

mod client;

use client::{Editor, apply, command_line};
use lsp_server::Message;
use serde_json::json;

const MESSY: &str = "x  =  '😀' ;  y = 1  # why\nz = 2\n";

#[test]
fn findings_follow_the_text_and_leave_with_the_file() {
    let mut editor = Editor::start(&[("a.py", "")]);
    editor.open("a.py", "x = '😀'  # why\n");
    let params = editor.next_diagnostics();
    let found = &params["diagnostics"][0];
    assert_eq!(params["version"], 1);
    assert_eq!(
        (&found["code"], &found["source"]),
        (&json!("comment"), &json!("xfmt"))
    );
    let range = json!({
        "start": { "line": 0, "character": 10 },
        "end": { "line": 0, "character": 15 },
    });
    assert_eq!(found["range"], range);

    let changes = json!([{ "range": range, "text": "" }, {
        "range": { "start": { "line": 1, "character": 0 }, "end": { "line": 1, "character": 0 } },
        "text": "breakpoint()\n",
    }]);
    editor.change("a.py", 2, &changes);
    assert_eq!(editor.problems("a.py"), ["1:0 debug"]);
    editor.change("a.py", 3, &json!([{ "text": "x = 1\n" }]));
    assert!(editor.problems("a.py").is_empty());

    editor.change("a.py", 4, &json!([{ "text": "breakpoint()\n" }]));
    assert_eq!(editor.problems("a.py"), ["0:0 debug"]);
    let uri = editor.uri("a.py");
    editor.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": uri } }),
    );
    assert!(editor.problems("a.py").is_empty());
    assert_eq!(editor.quit(), 0);
}

#[test]
fn formatting_gives_what_the_command_line_writes_and_leaves_other_lines_alone() {
    let mut editor = Editor::start(&[("a.py", MESSY)]);
    editor.open("a.py", MESSY);
    let edits = editor.format("a.py").unwrap();
    assert!(
        edits.iter().all(|edit| edit.range.start.line == 0),
        "{edits:?}"
    );
    let expected = command_line(editor.folder.path(), "a.py");
    assert_ne!(expected, MESSY);
    assert_eq!(apply(MESSY, &edits), expected);

    editor.change("a.py", 2, &json!([{ "text": expected }]));
    assert_eq!(editor.format("a.py").unwrap(), []);
}

#[test]
fn text_that_cannot_be_read_is_reported_and_not_edited() {
    let mut editor = Editor::start(&[("a.py", "")]);
    editor.open("a.py", "x = (  1\n");
    assert_eq!(editor.problems("a.py"), ["0:4 format"]);
    assert_eq!(editor.format("a.py").unwrap(), []);
}

#[test]
fn utf8_columns_are_used_when_the_client_offers_them() {
    let mut editor = Editor::uninitialized(&[("a.py", "")]);
    let general = json!({ "positionEncodings": ["utf-16", "utf-8"] });
    let result = editor.initialize(json!({ "capabilities": { "general": general } }));
    assert_eq!(result["capabilities"]["positionEncoding"], "utf-8");
    editor.open("a.py", "x = '😀'  # why\n");
    assert_eq!(editor.problems("a.py"), ["0:12 comment"]);
}

#[test]
fn files_that_a_run_skips_are_neither_linted_nor_formatted() {
    let files = [
        ".git/HEAD",
        ".gitignore",
        "xfmt.toml",
        "ignored/a.py",
        "excluded/a.py",
        "vendor/a.py",
        "generated.py",
        "poetry-lock.toml",
        "secret.yaml",
        "notes.txt",
    ];
    let contents = |name| match name {
        ".gitignore" => "ignored/\n",
        "xfmt.toml" => "exclude = [\"excluded/\"]\n",
        "generated.py" => "# @generated\nx  = 1 # why\n",
        "secret.yaml" => "a:   1 # why\nsops:\n    mac: x\n",
        _ => "x   = 1 # why\n",
    };
    let files = files.map(|name| (name, contents(name)));
    let mut editor = Editor::start(&files);
    for (name, text) in &files[3..] {
        editor.open(name, text);
        assert!(editor.problems(name).is_empty(), "{name}");
        assert_eq!(editor.format(name).unwrap(), [], "{name}");
    }
}

const ALLOWED: &str =
    "[[allow]]\nrule = \"comment\"\npaths = [\"*.py\"]\nreason = \"They teach.\"\n";

#[test]
fn a_mistake_in_the_settings_is_shown_there_and_stops_formatting_until_it_is_fixed() {
    let broken = "[[allow]]\nrule = \"coment\"\npaths = [\"*.py\"]\nreason = \"They teach.\"\n";
    let mut editor = Editor::start(&[("xfmt.toml", broken), ("a.py", MESSY)]);
    editor.open("a.py", MESSY);
    assert_eq!(editor.problems("xfmt.toml"), ["1:7 configuration"]);
    assert!(editor.problems("a.py").is_empty());
    let failure = editor.format("a.py").unwrap_err();
    assert!(
        failure.message.contains("no rule called `coment`"),
        "{}",
        failure.message
    );

    editor.write("xfmt.toml", "");
    editor.notify("workspace/didChangeWatchedFiles", json!({ "changes": [] }));
    assert!(editor.problems("xfmt.toml").is_empty());
    assert_eq!(editor.problems("a.py"), ["0:21 comment"]);
    assert!(!editor.format("a.py").unwrap().is_empty());

    editor.write("xfmt.toml", ALLOWED);
    let uri = editor.uri("a.py");
    editor.notify(
        "textDocument/didSave",
        json!({ "textDocument": { "uri": uri } }),
    );
    assert!(editor.problems("a.py").is_empty());
}

#[test]
fn open_settings_are_checked_as_they_are_typed() {
    let mut editor = Editor::start(&[("xfmt.toml", "")]);
    editor.open("xfmt.toml", "");
    assert!(editor.problems("xfmt.toml").is_empty());
    editor.change(
        "xfmt.toml",
        2,
        &json!([{ "text": "exclude = []\nexclud = []\n" }]),
    );
    assert_eq!(editor.problems("xfmt.toml"), ["1:0 configuration"]);
    editor.change("xfmt.toml", 3, &json!([{ "text": "exclude = []\n" }]));
    assert!(editor.problems("xfmt.toml").is_empty());
}

#[test]
fn a_mistake_in_a_subfolder_is_shown_in_its_own_file() {
    let files = [
        (".git/HEAD", ""),
        ("web/xfmt.toml", "pin-by-hash = true\n"),
        ("web/a.py", MESSY),
    ];
    let mut editor = Editor::start(&files);
    editor.open("web/a.py", MESSY);
    assert_eq!(editor.problems("web/xfmt.toml"), ["0:0 configuration"]);
    assert!(editor.problems("web/a.py").is_empty());
    let failure = editor.format("web/a.py").unwrap_err();
    assert!(
        failure.message.contains("holds for the whole repository"),
        "{}",
        failure.message
    );
    editor.open("web/xfmt.toml", "pin-by-hash = true\n");
    assert_eq!(editor.problems("web/xfmt.toml"), ["0:0 configuration"]);
    editor.change("web/xfmt.toml", 2, &json!([{ "text": "exclude = []\n" }]));
    assert!(editor.problems("web/xfmt.toml").is_empty());
}

#[test]
fn another_required_version_is_shown_and_stops_formatting() {
    let settings = "new-key = 1\nrequired-version = \"99.0.0\"\n";
    let mut editor = Editor::start(&[("xfmt.toml", settings), ("a.py", MESSY)]);
    editor.open("a.py", MESSY);
    assert_eq!(editor.problems("xfmt.toml"), ["1:19 configuration"]);
    let failure = editor.format("a.py").unwrap_err();
    assert!(
        failure.message.contains("needs xfmt 99.0.0"),
        "{}",
        failure.message
    );
}

#[test]
fn formatting_does_nothing_where_it_is_off() {
    let settings = "[[override]]\npaths = [\"/web/\"]\nformat = false\n";
    let mut editor = Editor::start(&[("xfmt.toml", settings), ("web/a.py", MESSY)]);
    editor.open("web/a.py", MESSY);
    assert_eq!(editor.problems("web/a.py"), ["0:21 comment"]);
    assert_eq!(editor.format("web/a.py").unwrap(), []);
}

#[test]
fn each_folder_follows_its_own_settings() {
    let text = "x = 1  # why\n";
    let settings = format!("indent-width = 2\n{ALLOWED}");
    let files = [
        ("one/xfmt.toml", settings.as_str()),
        ("one/a.py", text),
        ("two/a.py", text),
        ("three/a.py", text),
    ];
    let mut editor = Editor::uninitialized(&files);
    let folders = ["one", "two"].map(|name| json!({ "uri": editor.uri(name), "name": name }));
    editor.initialize(json!({ "capabilities": {}, "workspaceFolders": folders }));
    editor.open("one/a.py", text);
    assert!(editor.problems("one/a.py").is_empty());
    editor.open("two/a.py", text);
    assert_eq!(editor.problems("two/a.py"), ["0:7 comment"]);
    let added = json!([{ "uri": editor.uri("three"), "name": "three" }]);
    let event = json!({ "event": { "added": added, "removed": [] } });
    editor.notify("workspace/didChangeWorkspaceFolders", event);
    editor.open("three/a.py", text);
    assert_eq!(editor.problems("three/a.py"), ["0:7 comment"]);

    let block = "if x:\n      y()\n";
    for (name, expected) in [
        ("one/a.py", "if x:\n  y()\n"),
        ("two/a.py", "if x:\n    y()\n"),
    ] {
        editor.change(name, 2, &json!([{ "text": block }]));
        let edits = editor.format(name).unwrap();
        assert_eq!(apply(block, &edits), expected, "{name}");
    }
}

#[test]
fn a_text_that_was_never_saved_is_linted_and_formatted_by_its_language() {
    let mut editor = Editor::start(&[]);
    editor.open_uri(
        "untitled:Untitled-1",
        "typescriptreact",
        "const x = <a  />  // why\n",
    );
    assert_eq!(editor.problems_of("untitled:Untitled-1"), ["0:18 comment"]);
    assert!(!editor.format_uri("untitled:Untitled-1").unwrap().is_empty());
    editor.open("new/a.py", "x  = 1\n");
    assert_eq!(editor.format("new/a.py").unwrap().len(), 1);
}

#[test]
fn a_client_that_can_choose_is_told_what_xfmt_formats_and_watches() {
    let mut editor = Editor::uninitialized(&[]);
    let dynamic = json!({ "dynamicRegistration": true });
    let result = editor.initialize(json!({ "capabilities": {
        "textDocument": { "formatting": dynamic },
        "workspace": { "didChangeWatchedFiles": dynamic },
    } }));
    assert_eq!(
        result["capabilities"]["documentFormattingProvider"],
        json!(null)
    );
    let Message::Request(request) = editor.receive() else {
        panic!("the server registers nothing");
    };
    assert_eq!(request.method, "client/registerCapability");
    let [watching, formatting] = request.params["registrations"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("{}", request.params);
    };
    let watched = &watching["registerOptions"]["watchers"][0]["globPattern"];
    assert_eq!(watched, "**/xfmt.toml");
    let selector = formatting["registerOptions"]["documentSelector"]
        .as_array()
        .unwrap();
    let pattern = selector[0]["pattern"].as_str().unwrap();
    let extensions: Vec<_> = pattern.split(['{', ',', '}']).collect();
    assert!(
        extensions.contains(&"tsx") && !extensions.contains(&"html"),
        "{pattern}"
    );
    assert!(selector.contains(&json!({ "scheme": "untitled", "language": "typescript" })));
}

#[test]
fn a_file_keeps_the_name_the_client_gave_it() {
    let mut editor = Editor::start(&[("[id]/a b.py", "")]);
    let uri = editor.uri("[id]/a%20b.py");
    editor.open_uri(&uri, "python", "breakpoint()\n");
    assert_eq!(editor.problems_of(&uri), ["0:0 debug"]);
}

#[test]
fn a_failed_request_does_not_end_the_server() {
    let mut editor = Editor::uninitialized(&[("a.py", "")]);
    assert_eq!(editor.format("a.py").unwrap_err().code, -32002);
    editor.initialize(json!({ "capabilities": {} }));
    assert_eq!(
        editor
            .request("textDocument/hover", json!({}))
            .unwrap_err()
            .code,
        -32601
    );
    assert_eq!(
        editor
            .request("textDocument/formatting", json!([]))
            .unwrap_err()
            .code,
        -32602
    );
    assert_eq!(editor.format("a.py").unwrap_err().code, -32602);
    editor.open("a.py", "breakpoint()\n");
    assert_eq!(editor.problems("a.py"), ["0:0 debug"]);
    editor.request("shutdown", json!(null)).unwrap();
    assert_eq!(editor.format("a.py").unwrap_err().code, -32600);
    editor.notify("exit", json!(null));
    assert_eq!(editor.wait(), 0);
}

#[test]
fn a_text_is_never_edited_after_a_change_that_could_not_be_read() {
    let mut editor = Editor::start(&[("a.py", "")]);
    editor.open("a.py", MESSY);
    editor.send_raw("{\"method\": \"textDocument/didChange\", \"params\": \"\\ud83d\"}");
    assert_eq!(editor.format("a.py").unwrap_err().code, -32602);
    editor.open("a.py", MESSY);
    assert!(!editor.format("a.py").unwrap().is_empty());
    editor.change("a.py", 2, &json!([{ "range": 1 }]));
    assert_eq!(editor.format("a.py").unwrap_err().code, -32602);
}

#[test]
fn an_editor_that_goes_away_ends_the_server() {
    assert_eq!(Editor::start(&[]).wait(), 1);
    let mut editor = Editor::start(&[]);
    editor.notify("exit", json!(null));
    assert_eq!(editor.wait(), 1);
}

#[test]
fn checks_of_the_project_show_in_the_editor_but_its_scripts_do_not_run() {
    let settings = "[[check]]\nname = \"no-print\"\nmessage = \"Use the logger.\"\npaths = [\"*.py\"]\nforbid = \"print(...)\"\nbad = \"print(1)\"\ngood = \"log(1)\"\n\n[[check]]\nname = \"script\"\nmessage = \"No.\"\nrun = [\"sh\", \"-c\", \"touch started; exit 1\"]\n";
    let mut editor = Editor::start(&[("xfmt.toml", settings), ("a.py", "")]);
    editor.open("a.py", "x = 1\nprint(x)\n");
    assert_eq!(editor.problems("a.py"), ["1:0 no-print"]);
    assert!(!editor.folder.path().join("started").exists());
    editor.open("xfmt.toml", &settings.replace("print(1)", "show(1)"));
    assert_eq!(editor.problems("xfmt.toml"), ["5:6 configuration"]);
}
