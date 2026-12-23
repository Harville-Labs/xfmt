use std::{
    collections::BTreeMap,
    io::{self, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::ExitCode,
};

use lsp_server::{ErrorCode, Message, Notification, Request, Response};
use lsp_types::Diagnostic;
use serde_json::{Value, json};

use super::{
    diagnostics,
    document::Document,
    edits,
    engine::Engine,
    protocol::{
        self, ChangeParams, Client, DocumentParams, Failure, FoldersParams, OpenParams, read,
    },
    uri,
};
use crate::{
    config::{self, ConfigError, Mistake},
    file::Mode,
    project::{self, Assignment},
};

pub(crate) enum Flow {
    Continue,
    Exit(ExitCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Starting,
    Running,
    ShutDown,
}

/// An open document. Its text is the editor's, which can be ahead of the file.
struct Open {
    /// The file, or the name an unsaved text would get.
    path: Origin,
    document: Document,
    version: i32,
    assignment: Option<Assignment>,
    is_stale: bool,
}

enum Origin {
    File(PathBuf),
    Unsaved(String),
    Unknown,
}

/// A workspace folder as the client names it, and where it really is.
struct Folder {
    given: PathBuf,
    resolved: PathBuf,
}

impl Folder {
    fn new(given: PathBuf) -> Self {
        let resolved = project::resolve(&given);
        Self { given, resolved }
    }
}

pub(crate) struct Server<W> {
    output: W,
    phase: Phase,
    client: Client,
    folders: Vec<Folder>,
    documents: BTreeMap<String, Open>,
    engine: Engine,
    /// Whether the files on disk may have changed what applies to the open documents.
    is_outdated: bool,
    /// The closed `xfmt.toml` files that have a diagnostic.
    reported: Vec<String>,
}

impl<W: Write> Server<W> {
    pub(crate) fn new(output: W) -> Self {
        Self {
            output,
            phase: Phase::Starting,
            client: Client::default(),
            folders: Vec::new(),
            documents: BTreeMap::new(),
            engine: Engine::default(),
            is_outdated: false,
            reported: Vec::new(),
        }
    }

    pub(crate) fn handle(&mut self, message: Message) -> io::Result<Flow> {
        match message {
            Message::Request(Request { id, method, params }) => {
                let response = match self.answer(&method, params) {
                    Ok(result) => Response {
                        id,
                        response_result: Ok(result),
                    },
                    Err(failure) => Response::new_err(id, failure.code as i32, failure.message),
                };
                self.send(response.into())?;
            }
            Message::Notification(Notification { method, .. }) if method == "exit" => {
                return Ok(Flow::Exit(if self.phase == Phase::ShutDown {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }));
            }
            Message::Notification(Notification { method, params }) => {
                if self.phase == Phase::Running {
                    self.notice(&method, params)?;
                }
            }
            Message::Response(_) => {}
        }
        Ok(Flow::Continue)
    }

    /// Forgets every text after a message that can't be read. It may have been a change, and edits
    /// for a text that is no longer the editor's would damage it.
    pub(crate) fn lose_track(&mut self) -> io::Result<Flow> {
        let uris: Vec<_> = self.documents.keys().cloned().collect();
        eprintln!("xfmt: a message from the editor could not be read");
        for uri in uris {
            self.forget(&uri)?;
        }
        Ok(Flow::Continue)
    }

    /// Does one piece of work that no message is waiting for. Returns whether there was any.
    pub(crate) fn work_ahead(&mut self) -> io::Result<bool> {
        if self.is_outdated {
            self.is_outdated = false;
            self.reassign()?;
            return Ok(true);
        }
        let stale = self.documents.iter().find(|(_, open)| open.is_stale);
        let Some(uri) = stale.map(|(uri, _)| uri.clone()) else {
            return Ok(false);
        };
        self.diagnose(&uri)?;
        Ok(true)
    }

    fn answer(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        match (self.phase, method) {
            (Phase::Starting, "initialize") => {
                self.phase = Phase::Running;
                self.client = Client::read(&params);
                let folders = std::mem::take(&mut self.client.folders);
                self.folders = folders.into_iter().map(Folder::new).collect();
                Ok(protocol::initialize_result(&self.client))
            }
            (Phase::Starting, _) => Err(Failure::new(
                ErrorCode::ServerNotInitialized,
                "Send `initialize` first.",
            )),
            (Phase::ShutDown, _) => Err(Failure::new(
                ErrorCode::InvalidRequest,
                "The server has shut down.",
            )),
            (Phase::Running, "shutdown") => {
                self.phase = Phase::ShutDown;
                Ok(Value::Null)
            }
            (Phase::Running, "textDocument/formatting") => {
                let params: DocumentParams = read(params)?;
                self.format(&params.text_document.uri)
            }
            (Phase::Running, _) => Err(Failure::new(
                ErrorCode::MethodNotFound,
                format!("xfmt does not support `{method}`."),
            )),
        }
    }

    fn notice(&mut self, method: &str, params: Value) -> io::Result<()> {
        let uri = params["textDocument"]["uri"].as_str().map(str::to_owned);
        let noticed = match method {
            "initialized" => {
                let registrations = protocol::registrations(&self.client);
                if !registrations.is_empty() {
                    let request = Request {
                        id: 0.into(),
                        method: "client/registerCapability".to_owned(),
                        params: json!({ "registrations": registrations }),
                    };
                    self.send(request.into())?;
                }
                Ok(())
            }
            "textDocument/didOpen" => read(params).map(|params| self.open(params)),
            "textDocument/didChange" => read(params).map(|params| self.change(params)),
            "textDocument/didClose" => {
                if let Some(uri) = &uri {
                    self.close(uri)?;
                }
                Ok(())
            }
            "textDocument/didSave" | "workspace/didChangeWatchedFiles" => {
                self.is_outdated = true;
                Ok(())
            }
            "workspace/didChangeWorkspaceFolders" => {
                read(params).map(|params| self.change_folders(params))
            }
            _ => Ok(()),
        };
        if let Err(failure) = noticed {
            eprintln!("xfmt: {method}: {}", failure.message);
            if let Some(uri) = uri {
                self.forget(&uri)?;
            }
        }
        Ok(())
    }

    fn open(&mut self, params: OpenParams) {
        let opened = params.text_document;
        let path = match uri::to_path(&opened.uri) {
            Some(path) => Origin::File(path),
            None if opened.uri.split(':').next() == Some(protocol::UNSAVED_SCHEME) => {
                protocol::name_for_language(&opened.language_id)
                    .map_or(Origin::Unknown, Origin::Unsaved)
            }
            None => Origin::Unknown,
        };
        let open = Open {
            path,
            document: Document::new(opened.text, self.client.encoding),
            version: opened.version,
            assignment: None,
            is_stale: true,
        };
        self.documents.insert(opened.uri, open);
        self.is_outdated = true;
    }

    fn change(&mut self, params: ChangeParams) {
        let Some(open) = self.documents.get_mut(&params.text_document.uri) else {
            return;
        };
        for change in params.content_changes {
            open.document.apply(change);
        }
        open.version = params.text_document.version;
        open.is_stale = true;
    }

    fn close(&mut self, uri: &str) -> io::Result<()> {
        if self.documents.remove(uri).is_some() {
            self.is_outdated = true;
            self.publish(uri, None, &[])?;
        }
        Ok(())
    }

    fn forget(&mut self, uri: &str) -> io::Result<()> {
        if !self.documents.contains_key(uri) {
            return Ok(());
        }
        self.close(uri)?;
        let message =
            format!("xfmt could not follow a change to {uri}. Close it and open it again.");
        self.notify(
            "window/showMessage",
            json!({ "type": 2, "message": message }),
        )
    }

    fn change_folders(&mut self, params: FoldersParams) {
        let paths = |folders: Vec<protocol::DocumentId>| -> Vec<_> {
            let uris = folders.into_iter();
            uris.filter_map(|folder| uri::to_path(&folder.uri))
                .collect()
        };
        let removed = paths(params.event.removed);
        self.folders
            .retain(|folder| !removed.contains(&folder.given));
        let added = paths(params.event.added);
        self.folders.extend(added.into_iter().map(Folder::new));
        self.is_outdated = true;
    }

    fn format(&mut self, uri: &str) -> Result<Value, Failure> {
        let Some(open) = self.documents.get(uri) else {
            let message = format!("{uri} is not open.");
            return Err(Failure::new(ErrorCode::InvalidParams, message));
        };
        let assignment = assign(&open.path, &self.folders).map_err(|error| {
            let message = match error {
                ConfigError::Invalid(path, mistake) => {
                    format!("Fix {} first: {}", path.display(), mistake.message)
                }
                ConfigError::Unreadable(..) => error.to_string(),
            };
            Failure::new(ErrorCode::RequestFailed, message)
        })?;
        let Some(assignment) = assignment else {
            return Ok(json!([]));
        };
        let document = &open.document;
        survive(&mut self.engine, |engine| {
            let examined = engine.examine(&assignment, document.text(), Mode::Write);
            let text = String::from_utf8(examined.text).ok()?;
            Some(json!(edits::between(document, &text)))
        })
        .ok_or_else(|| Failure::new(ErrorCode::RequestFailed, format!("xfmt failed on {uri}.")))
    }

    /// Decides again how to treat each document, and reports the `xfmt.toml` files that stop it.
    fn reassign(&mut self) -> io::Result<()> {
        self.engine = Engine::default();
        let mut mistakes = BTreeMap::new();
        for open in self.documents.values_mut() {
            open.is_stale = true;
            open.assignment = match assign(&open.path, &self.folders) {
                Ok(assignment) => assignment,
                Err(ConfigError::Invalid(path, mistake)) => {
                    mistakes.insert(path, mistake);
                    None
                }
                Err(error) => {
                    eprintln!("xfmt: {error}");
                    None
                }
            };
        }
        let mut reported = Vec::new();
        for (path, mistake) in mistakes {
            let Some(uri) = uri::from_path(&self.name(&path)) else {
                continue;
            };
            if !self.is_open(&path) {
                self.publish_mistake(&uri, &path, mistake)?;
                reported.push(uri);
            }
        }
        for uri in std::mem::take(&mut self.reported) {
            let is_open = self.documents.contains_key(&uri);
            if !is_open && !reported.contains(&uri) {
                self.publish(&uri, None, &[])?;
            }
        }
        self.reported = reported;
        Ok(())
    }

    fn publish_mistake(&mut self, uri: &str, path: &Path, mistake: Mistake) -> io::Result<()> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let document = Document::new(text, self.client.encoding);
        let diagnostic = diagnostics::from_mistake(&document, mistake);
        self.publish(uri, None, &[diagnostic])
    }

    fn is_open(&self, path: &Path) -> bool {
        self.documents.values().any(|open| match &open.path {
            Origin::File(file) => project::resolve(file) == path,
            Origin::Unsaved(_) | Origin::Unknown => false,
        })
    }

    /// Returns the path the client would use for a resolved one.
    fn name(&self, path: &Path) -> PathBuf {
        let below = self.folders.iter().find_map(|folder| {
            let rest = path.strip_prefix(&folder.resolved).ok()?;
            Some(folder.given.join(rest))
        });
        below.unwrap_or_else(|| path.to_owned())
    }

    fn diagnose(&mut self, uri: &str) -> io::Result<()> {
        let Some(open) = self.documents.get_mut(uri) else {
            return Ok(());
        };
        open.is_stale = false;
        let document = &open.document;
        let mut found = Vec::new();
        if let Origin::File(path) = &open.path
            && path.ends_with(config::FILE_NAME)
        {
            let mistake = config::mistake_in(&project::resolve(path), document.text());
            found.extend(mistake.map(|mistake| diagnostics::from_mistake(document, mistake)));
        }
        if let Some(assignment) = &open.assignment {
            let notes = survive(&mut self.engine, |engine| {
                let examined = engine.examine(assignment, document.text(), Mode::Check);
                let notes = examined.notes.into_iter();
                Some(
                    notes
                        .map(|note| diagnostics::from_note(document, note))
                        .collect(),
                )
            });
            found.append(&mut notes.unwrap_or_default());
        }
        let version = open.version;
        self.publish(uri, Some(version), &found)
    }

    fn publish(&mut self, uri: &str, version: Option<i32>, found: &[Diagnostic]) -> io::Result<()> {
        let mut params = json!({ "uri": uri, "diagnostics": found });
        if let Some(version) = version {
            params["version"] = version.into();
        }
        self.notify("textDocument/publishDiagnostics", params)
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        let method = method.to_owned();
        self.send(Notification { method, params }.into())
    }

    fn send(&mut self, message: Message) -> io::Result<()> {
        message.write(&mut self.output)
    }
}

/// Runs work that a bug in xfmt could stop. The next file then starts with a new engine.
fn survive<T>(engine: &mut Engine, work: impl FnOnce(&mut Engine) -> Option<T>) -> Option<T> {
    let result = catch_unwind(AssertUnwindSafe(|| work(engine)));
    result.unwrap_or_else(|_| {
        *engine = Engine::default();
        None
    })
}

fn assign(origin: &Origin, folders: &[Folder]) -> Result<Option<Assignment>, ConfigError> {
    match origin {
        Origin::File(path) => {
            let resolved = project::resolve(path);
            let workspace = folders
                .iter()
                .map(|folder| folder.resolved.as_path())
                .filter(|folder| resolved.starts_with(folder))
                .max_by_key(|folder| folder.as_os_str().len());
            project::assign(&resolved, workspace)
        }
        Origin::Unsaved(name) => Ok(project::assign_unsaved(name)),
        Origin::Unknown => Ok(None),
    }
}
