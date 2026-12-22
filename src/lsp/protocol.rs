use std::path::PathBuf;

use lsp_server::ErrorCode;
use lsp_types::{
    OneOf, PositionEncodingKind, ServerCapabilities, TextDocumentContentChangeEvent,
    TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
    TextDocumentSyncSaveOptions, WorkspaceFoldersServerCapabilities, WorkspaceServerCapabilities,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use xfmt_format::Formatter;
use xfmt_syntax::LANGUAGES;

use super::{document::Encoding, uri};
use crate::config;

pub(crate) const UNSAVED_SCHEME: &str = "untitled";

/// What editors call a language, where it isn't the language's name, and a file extension for it.
const LANGUAGE_IDS: &[(&str, &str)] = &[
    ("cpp", "cpp"),
    ("csharp", "cs"),
    ("javascript", "js"),
    ("javascriptreact", "jsx"),
    ("proto", "proto"),
    ("proto3", "proto"),
    ("shellscript", "sh"),
    ("typescriptreact", "tsx"),
];

/// Why a request gets no result.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) code: ErrorCode,
    pub(crate) message: String,
}

impl Failure {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// URIs stay the text that the client sent. Some clients leave characters unencoded that a strict
/// reader would reject, and every answer has to name the file the way the client does.
#[derive(Deserialize)]
pub(crate) struct DocumentId {
    pub(crate) uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DocumentParams {
    pub(crate) text_document: DocumentId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenParams {
    pub(crate) text_document: OpenedDocument,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedDocument {
    pub(crate) uri: String,
    pub(crate) language_id: String,
    pub(crate) version: i32,
    pub(crate) text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangeParams {
    pub(crate) text_document: ChangedDocument,
    pub(crate) content_changes: Vec<TextDocumentContentChangeEvent>,
}

#[derive(Deserialize)]
pub(crate) struct ChangedDocument {
    pub(crate) uri: String,
    pub(crate) version: i32,
}

#[derive(Deserialize)]
pub(crate) struct FoldersParams {
    pub(crate) event: FoldersEvent,
}

#[derive(Deserialize)]
pub(crate) struct FoldersEvent {
    pub(crate) added: Vec<DocumentId>,
    pub(crate) removed: Vec<DocumentId>,
}

/// What `initialize` says that matters here.
#[derive(Debug, Default)]
pub(crate) struct Client {
    pub(crate) encoding: Encoding,
    pub(crate) can_watch: bool,
    /// Whether the server may say which files it formats, instead of claiming all of them.
    pub(crate) can_select: bool,
    pub(crate) folders: Vec<PathBuf>,
}

impl Client {
    pub(crate) fn read(params: &Value) -> Self {
        let encodings = &params["capabilities"]["general"]["positionEncodings"];
        let reads_utf8 = encodings
            .as_array()
            .is_some_and(|names| names.iter().any(|name| name == "utf-8"));
        let watching = &params["capabilities"]["workspace"]["didChangeWatchedFiles"];
        let formatting = &params["capabilities"]["textDocument"]["formatting"];
        let uris: Vec<_> = match params["workspaceFolders"].as_array() {
            Some(folders) => folders.iter().map(|folder| &folder["uri"]).collect(),
            None => vec![&params["rootUri"]],
        };
        Self {
            encoding: if reads_utf8 {
                Encoding::Utf8
            } else {
                Encoding::Utf16
            },
            can_watch: is_dynamic(watching),
            can_select: is_dynamic(formatting),
            folders: uris
                .into_iter()
                .filter_map(|uri| uri::to_path(uri.as_str()?))
                .collect(),
        }
    }
}

fn is_dynamic(capability: &Value) -> bool {
    capability["dynamicRegistration"].as_bool().unwrap_or(false)
}

pub(crate) fn initialize_result(client: &Client) -> Value {
    let capabilities = ServerCapabilities {
        position_encoding: Some(match client.encoding {
            Encoding::Utf8 => PositionEncodingKind::UTF8,
            Encoding::Utf16 => PositionEncodingKind::UTF16,
        }),
        text_document_sync: Some(TextDocumentSyncCapability::Options(
            TextDocumentSyncOptions {
                open_close: Some(true),
                change: Some(TextDocumentSyncKind::INCREMENTAL),
                save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                ..TextDocumentSyncOptions::default()
            },
        )),
        document_formatting_provider: (!client.can_select).then_some(OneOf::Left(true)),
        workspace: Some(WorkspaceServerCapabilities {
            workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                supported: Some(true),
                change_notifications: Some(OneOf::Left(true)),
            }),
            file_operations: None,
        }),
        ..ServerCapabilities::default()
    };
    json!({
        "capabilities": capabilities,
        "serverInfo": { "name": "xfmt", "version": env!("CARGO_PKG_VERSION") },
    })
}

/// Asks the client to report changes to the files that decide what xfmt does, and to send only
/// what xfmt can format when it formats.
pub(crate) fn registrations(client: &Client) -> Vec<Value> {
    let watching = client.can_watch.then(|| {
        let watchers: Vec<_> = [config::FILE_NAME, ".gitignore", ".ignore"]
            .iter()
            .map(|name| json!({ "globPattern": format!("**/{name}") }))
            .collect();
        json!({
            "id": "settings",
            "method": "workspace/didChangeWatchedFiles",
            "registerOptions": { "watchers": watchers },
        })
    });
    let formatting = client.can_select.then(|| {
        json!({
            "id": "formatting",
            "method": "textDocument/formatting",
            "registerOptions": { "documentSelector": formatted_documents() },
        })
    });
    watching.into_iter().chain(formatting).collect()
}

fn formatted_documents() -> Vec<Value> {
    let formatted = || {
        let syntaxes = LANGUAGES.iter();
        syntaxes.filter(|syntax| syntax.trims_whitespace || Formatter::new(syntax).is_some())
    };
    let extensions: Vec<_> = formatted()
        .flat_map(|syntax| syntax.extensions)
        .copied()
        .collect();
    let pattern = format!("**/*.{{{}}}", extensions.join(","));
    let unsaved = LANGUAGE_IDS
        .iter()
        .filter(|(_, extension)| extensions.contains(extension))
        .map(|&(id, _)| id.to_owned())
        .chain(formatted().map(|syntax| syntax.name.to_ascii_lowercase()));
    let unsaved = unsaved.map(|id| json!({ "scheme": UNSAVED_SCHEME, "language": id }));
    let files = json!({ "scheme": "file", "pattern": pattern });
    std::iter::once(files).chain(unsaved).collect()
}

pub(crate) fn read<T: DeserializeOwned>(params: Value) -> Result<T, Failure> {
    serde_json::from_value(params)
        .map_err(|error| Failure::new(ErrorCode::InvalidParams, error.to_string()))
}

/// Returns a file name for a text that has none, from what the client calls its language.
pub(crate) fn name_for_language(id: &str) -> Option<String> {
    let listed = LANGUAGE_IDS.iter().find(|(name, _)| *name == id);
    let extension = listed.map(|&(_, extension)| extension).or_else(|| {
        let mut syntaxes = LANGUAGES.iter();
        let syntax = syntaxes.find(|syntax| syntax.name.eq_ignore_ascii_case(id))?;
        syntax.extensions.first().copied()
    })?;
    Some(format!("untitled.{extension}"))
}
