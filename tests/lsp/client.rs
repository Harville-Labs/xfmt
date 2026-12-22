use std::{
    fs,
    io::{BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use lsp_server::{Message, Notification, Request, Response, ResponseError};
use lsp_types::{Position, TextEdit};
use serde_json::{Value, json};
use tempfile::TempDir;

/// An editor with a server of its own, and a folder to work in.
pub struct Editor {
    pub folder: TempDir,
    server: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: i32,
}

impl Editor {
    pub fn start(files: &[(&str, &str)]) -> Self {
        let mut editor = Self::uninitialized(files);
        let folder = editor.uri("");
        let params = json!({ "capabilities": {}, "workspaceFolders": [{ "uri": folder }] });
        editor.initialize(params);
        editor
    }

    pub fn uninitialized(files: &[(&str, &str)]) -> Self {
        let folder = TempDir::new().unwrap();
        for (name, contents) in files {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        let mut server = Command::new(env!("CARGO_BIN_EXE_xfmt"))
            .arg("--lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self {
            folder,
            input: server.stdin.take().unwrap(),
            output: BufReader::new(server.stdout.take().unwrap()),
            server,
            next_id: 0,
        }
    }

    pub fn initialize(&mut self, params: Value) -> Value {
        let result = self.request("initialize", params).unwrap();
        self.notify("initialized", json!({}));
        result
    }

    pub fn uri(&self, name: &str) -> String {
        format!("file://{}", self.folder.path().join(name).display())
    }

    pub fn write(&self, name: &str, contents: &str) {
        fs::write(self.folder.path().join(name), contents).unwrap();
    }

    pub fn send_raw(&mut self, body: &str) {
        write!(self.input, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.input.flush().unwrap();
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        let method = method.to_owned();
        let message = Message::Notification(Notification { method, params });
        message.write(&mut self.input).unwrap();
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, ResponseError> {
        self.next_id += 1;
        let id = self.next_id.into();
        let method = method.to_owned();
        let message = Message::Request(Request { id, method, params });
        message.write(&mut self.input).unwrap();
        loop {
            if let Message::Response(Response {
                id,
                response_result,
            }) = self.receive()
            {
                assert_eq!(id, self.next_id.into());
                return response_result;
            }
        }
    }

    pub fn receive(&mut self) -> Message {
        Message::read(&mut self.output).unwrap().unwrap()
    }

    pub fn open(&mut self, name: &str, text: &str) {
        let uri = self.uri(name);
        self.open_uri(&uri, "", text);
    }

    pub fn open_uri(&mut self, uri: &str, language: &str, text: &str) {
        let document = json!({ "uri": uri, "languageId": language, "version": 1, "text": text });
        self.notify("textDocument/didOpen", json!({ "textDocument": document }));
    }

    pub fn change(&mut self, name: &str, version: i32, changes: &Value) {
        let document = json!({ "uri": self.uri(name), "version": version });
        let params = json!({ "textDocument": document, "contentChanges": changes });
        self.notify("textDocument/didChange", params);
    }

    /// Waits for the next diagnostics of a file and returns them as `line:column code`.
    pub fn problems(&mut self, name: &str) -> Vec<String> {
        let uri = self.uri(name);
        self.problems_of(&uri)
    }

    pub fn problems_of(&mut self, uri: &str) -> Vec<String> {
        loop {
            let params = self.next_diagnostics();
            if params["uri"] == uri {
                return params["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|found| {
                        let start = &found["range"]["start"];
                        let code = found["code"].as_str().unwrap();
                        format!("{}:{} {code}", start["line"], start["character"])
                    })
                    .collect();
            }
        }
    }

    pub fn next_diagnostics(&mut self) -> Value {
        loop {
            if let Message::Notification(notification) = self.receive()
                && notification.method == "textDocument/publishDiagnostics"
            {
                return notification.params;
            }
        }
    }

    pub fn format(&mut self, name: &str) -> Result<Vec<TextEdit>, ResponseError> {
        let uri = self.uri(name);
        self.format_uri(&uri)
    }

    pub fn format_uri(&mut self, uri: &str) -> Result<Vec<TextEdit>, ResponseError> {
        let options = json!({ "tabSize": 8, "insertSpaces": false });
        let params = json!({ "textDocument": { "uri": uri }, "options": options });
        self.request("textDocument/formatting", params)
            .map(|edits| serde_json::from_value(edits).unwrap())
    }

    /// Ends the session and returns the server's exit code.
    pub fn quit(mut self) -> i32 {
        self.request("shutdown", Value::Null).unwrap();
        self.notify("exit", Value::Null);
        self.wait()
    }

    pub fn wait(mut self) -> i32 {
        drop(self.input);
        self.server.wait().unwrap().code().unwrap()
    }
}

/// Applies edits with columns in UTF-16 units, as an editor would.
pub fn apply(text: &str, edits: &[TextEdit]) -> String {
    let offset = |position: Position| {
        let lines = text.split_inclusive('\n');
        let before: usize = lines.take(position.line as usize).map(str::len).sum();
        let mut units = 0;
        let mut characters = text[before..].char_indices();
        let within = characters.find(|(_, character)| {
            let is_there = units == position.character as usize;
            units += character.len_utf16();
            is_there
        });
        within.map_or(text.len(), |(at, _)| before + at)
    };
    let mut result = text.to_owned();
    for edit in edits.iter().rev() {
        let range = offset(edit.range.start)..offset(edit.range.end);
        result.replace_range(range, &edit.new_text);
    }
    result
}

/// Runs the command line on a folder and returns one of its files.
pub fn command_line(folder: &Path, name: &str) -> String {
    let status = Command::new(env!("CARGO_BIN_EXE_xfmt"))
        .current_dir(folder)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.code().is_some_and(|code| code < 2));
    fs::read_to_string(folder.join(name)).unwrap()
}
