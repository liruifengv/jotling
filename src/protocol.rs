use std::collections::HashMap;

use chrono::{Local, TimeZone as _};
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::store::{NoteStore, NoteSummary};

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_URL_TEXT_BYTES: usize = 8 * 1024;
pub const MAX_STDIN_BYTES: usize = 1024 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_SOURCE_CHARS: usize = 64;
pub const MAX_KEY_CHARS: usize = 128;

pub const ACTIONS: &[&str] = &[
    "capabilities",
    "create",
    "append",
    "read",
    "list",
    "search",
    "update",
    "open",
    "toggle",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InternalError,
    InvalidArgument,
    InvalidUrl,
    UnsupportedVersion,
    TargetNotFound,
    AmbiguousTarget,
    RevisionConflict,
    StoreLocked,
    IpcUnavailable,
    IoError,
    PayloadTooLarge,
    ForbiddenAction,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InternalError => "INTERNAL_ERROR",
            Self::InvalidArgument => "INVALID_ARGUMENT",
            Self::InvalidUrl => "INVALID_URL",
            Self::UnsupportedVersion => "UNSUPPORTED_VERSION",
            Self::TargetNotFound => "TARGET_NOT_FOUND",
            Self::AmbiguousTarget => "AMBIGUOUS_TARGET",
            Self::RevisionConflict => "REVISION_CONFLICT",
            Self::StoreLocked => "STORE_LOCKED",
            Self::IpcUnavailable => "IPC_UNAVAILABLE",
            Self::IoError => "IO_ERROR",
            Self::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            Self::ForbiddenAction => "FORBIDDEN_ACTION",
        }
    }

    pub fn exit_code(self) -> i32 {
        match self {
            Self::InternalError => 1,
            Self::InvalidArgument | Self::InvalidUrl | Self::UnsupportedVersion => 2,
            Self::TargetNotFound => 3,
            Self::AmbiguousTarget | Self::RevisionConflict => 4,
            Self::StoreLocked | Self::IpcUnavailable | Self::IoError => 5,
            Self::PayloadTooLarge | Self::ForbiddenAction => 6,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProtocolError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Option<Value>,
}

impl ProtocolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(code: ErrorCode, message: impl Into<String>, details: Value) -> Self {
        Self {
            code,
            message: message.into(),
            details: Some(details),
        }
    }
}

impl From<anyhow::Error> for ProtocolError {
    fn from(err: anyhow::Error) -> Self {
        Self::new(ErrorCode::IoError, format!("{err:#}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Id(String),
    Current,
    Today,
    Inbox,
    Pinned(u8),
    Title(String),
}

impl Target {
    pub fn parse(raw: &str) -> Result<Self, ProtocolError> {
        let raw = raw.trim();
        match raw {
            "current" => return Ok(Self::Current),
            "today" => return Ok(Self::Today),
            "inbox" => return Ok(Self::Inbox),
            _ => {}
        }
        if let Some(rest) = raw.strip_prefix("pinned:") {
            let digit = rest.parse::<u8>().ok().filter(|d| (1..=9).contains(d));
            return digit.map(Self::Pinned).ok_or_else(|| {
                ProtocolError::new(ErrorCode::InvalidArgument, "pinned target must be 1-9")
            });
        }
        if let Some(rest) = raw.strip_prefix("title:") {
            if rest.is_empty() {
                return Err(ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    "title target cannot be empty",
                ));
            }
            return Ok(Self::Title(rest.to_string()));
        }
        let parsed = Uuid::parse_str(raw).map_err(|_| {
            ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("invalid note target '{raw}' (expected UUID, current, today, inbox, pinned:<1-9>, or title:<exact>)"),
            )
        })?;
        Ok(Self::Id(parsed.to_string()))
    }
}

#[derive(Clone, Debug)]
pub enum Command {
    Capabilities,
    Create {
        title: Option<String>,
        text: String,
        source: Option<String>,
        key: Option<String>,
        pin: bool,
        open: bool,
    },
    Append {
        target: Target,
        text: String,
        separator: String,
        source: Option<String>,
        open: bool,
    },
    Read {
        target: Target,
    },
    List {
        pinned: bool,
        limit: usize,
    },
    Search {
        query: String,
        limit: usize,
    },
    Update {
        target: Target,
        text: String,
        if_revision: Option<u64>,
    },
    Open {
        target: Option<Target>,
        search: Option<String>,
    },
    Toggle,
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Create { .. } => "create",
            Self::Append { .. } => "append",
            Self::Read { .. } => "read",
            Self::List { .. } => "list",
            Self::Search { .. } => "search",
            Self::Update { .. } => "update",
            Self::Open { .. } => "open",
            Self::Toggle => "toggle",
        }
    }

    pub fn open_note_id(&self) -> Option<&Target> {
        match self {
            Self::Open {
                target: Some(target),
                ..
            } => Some(target),
            _ => None,
        }
    }

    pub fn wants_open(&self) -> bool {
        match self {
            Self::Create { open, .. } | Self::Append { open, .. } => *open,
            Self::Open { .. } | Self::Toggle => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub command: Command,
    pub json: bool,
    pub respond_clipboard: bool,
}

pub fn parse_bool(raw: Option<&String>) -> Result<bool, ProtocolError> {
    match raw.map(|s| s.trim().to_ascii_lowercase()) {
        None => Ok(false),
        Some(v) if v == "true" || v == "1" => Ok(true),
        Some(v) if v == "false" || v == "0" || v.is_empty() => Ok(false),
        Some(v) => Err(ProtocolError::new(
            ErrorCode::InvalidArgument,
            format!("invalid boolean value '{v}'"),
        )),
    }
}

pub fn validate_text(text: &str, max_bytes: usize) -> Result<(), ProtocolError> {
    if text.len() > max_bytes {
        return Err(ProtocolError::new(
            ErrorCode::PayloadTooLarge,
            format!("text exceeds the {max_bytes} byte limit"),
        ));
    }
    Ok(())
}

fn validate_optional(
    value: &Option<String>,
    max_chars: usize,
    field: &str,
) -> Result<(), ProtocolError> {
    if let Some(v) = value
        && v.chars().count() > max_chars
    {
        return Err(ProtocolError::new(
            ErrorCode::PayloadTooLarge,
            format!("{field} exceeds the {max_chars} character limit"),
        ));
    }
    Ok(())
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n")
}

pub fn compose_markdown(title: Option<&str>, text: &str) -> String {
    let text = normalize_newlines(text);
    let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) else {
        return text;
    };
    let heading = if title.starts_with('#') {
        title.to_string()
    } else {
        format!("# {title}")
    };
    if text.trim().is_empty() {
        format!("{heading}\n")
    } else {
        format!("{heading}\n\n{}\n", text.trim_matches('\n'))
    }
}

pub fn parse_url(raw: &str) -> Result<Request, ProtocolError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|e| ProtocolError::new(ErrorCode::InvalidUrl, format!("invalid URL: {e}")))?;
    if parsed.scheme() != "jotling" {
        return Err(ProtocolError::new(
            ErrorCode::InvalidUrl,
            format!("unsupported URL scheme '{}'", parsed.scheme()),
        ));
    }
    let action = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| parsed.path().trim_matches('/').to_string())
        .to_ascii_lowercase();

    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();
    if let Some(v) = params.get("v")
        && v != "1"
    {
        return Err(ProtocolError::new(
            ErrorCode::UnsupportedVersion,
            format!("unsupported protocol version '{v}'"),
        ));
    }

    let respond_clipboard = params.get("respond").is_some_and(|v| v == "clipboard");
    let json = respond_clipboard || parse_bool(params.get("json"))?;
    let text = params.get("text").cloned().unwrap_or_default();
    if !text.is_empty() {
        validate_text(&text, MAX_URL_TEXT_BYTES)?;
    }
    let title = params.get("title").cloned();
    let source = params.get("source").cloned();
    let key = params.get("key").cloned();
    validate_optional(&title, MAX_TITLE_CHARS, "title")?;
    validate_optional(&source, MAX_SOURCE_CHARS, "source")?;
    validate_optional(&key, MAX_KEY_CHARS, "key")?;

    let command = match action.as_str() {
        "create" => Command::Create {
            title,
            text,
            source,
            key,
            pin: parse_bool(params.get("pin"))?,
            open: parse_bool(params.get("open"))?,
        },
        "append" => {
            let target_raw = params.get("target").ok_or_else(|| {
                ProtocolError::new(ErrorCode::InvalidArgument, "missing 'target' parameter")
            })?;
            if text.is_empty() {
                return Err(ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    "missing 'text' parameter",
                ));
            }
            Command::Append {
                target: Target::parse(target_raw)?,
                text,
                separator: params
                    .get("separator")
                    .cloned()
                    .unwrap_or_else(|| "\n".into()),
                source,
                open: parse_bool(params.get("open"))?,
            }
        }
        "open" => {
            let target = params
                .get("id")
                .or_else(|| params.get("target"))
                .map(|t| Target::parse(t))
                .transpose()?;
            Command::Open {
                target,
                search: params.get("search").cloned(),
            }
        }
        "search" => Command::Open {
            target: None,
            search: Some(params.get("query").cloned().unwrap_or_default()),
        },
        "toggle" => Command::Toggle,
        "capabilities" | "read" | "list" | "update" => {
            return Err(ProtocolError::new(
                ErrorCode::ForbiddenAction,
                format!("action '{action}' is only available via the CLI"),
            ));
        }
        _ => {
            return Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("unknown action '{action}'"),
            ));
        }
    };

    Ok(Request {
        command,
        json,
        respond_clipboard,
    })
}

fn iso_time(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

fn summary_json(store: &NoteStore, s: &NoteSummary) -> Value {
    let meta = store.meta_for(&s.id);
    json!({
        "id": s.id,
        "title": s.title,
        "snippet": s.snippet,
        "pinned": s.pinned,
        "pin_order": s.pin_order,
        "revision": meta.map(|m| m.revision).unwrap_or(1),
        "source": meta.and_then(|m| m.source.clone()),
        "updated_at": s.updated_at,
        "updated_at_iso": iso_time(s.updated_at),
        "uri": format!("jotling://open?id={}", s.id),
        "path": store.note_file_path(&s.id).display().to_string(),
    })
}

pub fn resolve_target(
    store: &mut NoteStore,
    target: &Target,
    create_special: bool,
    source: Option<&str>,
) -> Result<(String, bool), ProtocolError> {
    match target {
        Target::Id(id) => {
            if store.meta_for(id).is_some() {
                Ok((id.clone(), false))
            } else {
                Err(ProtocolError::new(
                    ErrorCode::TargetNotFound,
                    format!("note '{id}' not found"),
                ))
            }
        }
        Target::Current => store
            .meta
            .current_note_id
            .clone()
            .filter(|id| store.meta_for(id).is_some())
            .map(|id| (id, false))
            .ok_or_else(|| ProtocolError::new(ErrorCode::TargetNotFound, "no current note")),
        Target::Pinned(digit) => store
            .note_for_digit(*digit)
            .map(|id| (id, false))
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::TargetNotFound,
                    format!("no pinned note at slot {digit}"),
                )
            }),
        Target::Title(title) => {
            let matches: Vec<NoteSummary> = store
                .search("", false)
                .into_iter()
                .filter(|n| n.title == *title)
                .collect();
            match matches.len() {
                0 => Err(ProtocolError::new(
                    ErrorCode::TargetNotFound,
                    format!("no note titled '{title}'"),
                )),
                1 => Ok((matches[0].id.clone(), false)),
                _ => Err(ProtocolError::with_details(
                    ErrorCode::AmbiguousTarget,
                    format!("multiple notes titled '{title}'"),
                    json!({ "ids": matches.iter().map(|n| n.id.clone()).collect::<Vec<_>>() }),
                )),
            }
        }
        Target::Today => {
            let date = Local::now().format("%Y-%m-%d").to_string();
            resolve_special(
                store,
                &format!("daily:{date}"),
                &format!("# {date}\n"),
                create_special,
                source,
            )
        }
        Target::Inbox => {
            resolve_special(store, "inbox:default", "# Inbox\n", create_special, source)
        }
    }
}

fn resolve_special(
    store: &mut NoteStore,
    key: &str,
    initial_md: &str,
    create_special: bool,
    source: Option<&str>,
) -> Result<(String, bool), ProtocolError> {
    if let Some(existing) = store
        .meta
        .notes
        .iter()
        .find(|n| n.idempotency_key.as_deref() == Some(key))
    {
        return Ok((existing.id.clone(), false));
    }
    if !create_special {
        return Err(ProtocolError::new(
            ErrorCode::TargetNotFound,
            format!("note for key '{key}' does not exist yet"),
        ));
    }
    let (id, created) = store.create_protocol_note(
        initial_md,
        source.map(str::to_string),
        Some(key.to_string()),
        false,
    )?;
    Ok((id, created))
}

pub fn execute_on_store(
    store: &mut NoteStore,
    command: &Command,
    gui_running: bool,
) -> Result<Value, ProtocolError> {
    if command.wants_open() && !gui_running {
        return Err(ProtocolError::new(
            ErrorCode::IpcUnavailable,
            "Jotling window is not running",
        ));
    }
    match command {
        Command::Capabilities => {
            let pinned = store.meta.notes.iter().filter(|n| n.pinned).count();
            Ok(json!({
                "app_version": env!("CARGO_PKG_VERSION"),
                "root": store.root().display().to_string(),
                "gui_running": gui_running,
                "current_note_id": store.meta.current_note_id,
                "counts": {
                    "notes": store.meta.notes.len(),
                    "pinned": pinned,
                    "trash": store.meta.trash.len(),
                },
                "limits": {
                    "url_text_bytes": MAX_URL_TEXT_BYTES,
                    "stdin_bytes": MAX_STDIN_BYTES,
                },
                "actions": ACTIONS,
            }))
        }
        Command::Create {
            title,
            text,
            source,
            key,
            pin,
            ..
        } => {
            validate_text(text, MAX_STDIN_BYTES)?;
            validate_optional(title, MAX_TITLE_CHARS, "title")?;
            validate_optional(source, MAX_SOURCE_CHARS, "source")?;
            validate_optional(key, MAX_KEY_CHARS, "key")?;
            let md = compose_markdown(title.as_deref(), text);
            let full_key = key.as_ref().map(|k| format!("ext:{k}"));
            let (id, created) = store.create_protocol_note(&md, source.clone(), full_key, *pin)?;
            let summary = store
                .search("", false)
                .into_iter()
                .find(|n| n.id == id)
                .ok_or_else(|| {
                    ProtocolError::new(ErrorCode::InternalError, "created note missing")
                })?;
            let mut out = summary_json(store, &summary);
            out["created"] = json!(created);
            Ok(out)
        }
        Command::Append {
            target,
            text,
            separator,
            source,
            ..
        } => {
            validate_text(text, MAX_STDIN_BYTES)?;
            validate_optional(source, MAX_SOURCE_CHARS, "source")?;
            let (id, created_target) = resolve_target(store, target, true, source.as_deref())?;
            let existing = normalize_newlines(&store.load_note(&id)?);
            let addition = normalize_newlines(text);
            let sep = normalize_newlines(separator);
            let merged = if existing.trim().is_empty() {
                addition.clone()
            } else if sep.starts_with('\n') {
                format!(
                    "{}{}{}",
                    existing.trim_end_matches('\n'),
                    sep,
                    addition.trim_start_matches('\n')
                )
            } else {
                format!("{existing}{sep}{addition}")
            };
            let revision = store.replace_protocol_note(&id, &merged)?;
            Ok(json!({
                "id": id,
                "revision": revision,
                "created_target": created_target,
                "appended_bytes": text.len(),
            }))
        }
        Command::Read { target } => {
            let (id, _) = resolve_target(store, target, false, None)?;
            let markdown = store.load_note(&id)?;
            let summary = store
                .search("", false)
                .into_iter()
                .find(|n| n.id == id)
                .ok_or_else(|| ProtocolError::new(ErrorCode::TargetNotFound, "note not found"))?;
            let meta = store.meta_for(&id);
            Ok(json!({
                "id": id,
                "revision": meta.map(|m| m.revision).unwrap_or(1),
                "title": summary.title,
                "markdown": markdown,
                "pinned": summary.pinned,
                "pin_order": summary.pin_order,
                "source": meta.and_then(|m| m.source.clone()),
                "idempotency_key": meta.and_then(|m| m.idempotency_key.clone()),
                "created_at": meta.map(|m| m.created_at).unwrap_or(0),
                "updated_at": summary.updated_at,
                "updated_at_iso": iso_time(summary.updated_at),
                "uri": format!("jotling://open?id={id}"),
                "path": store.note_file_path(&id).display().to_string(),
            }))
        }
        Command::List { pinned, limit } => {
            let limit = (*limit).clamp(1, 500);
            let mut items = store.search("", false);
            if *pinned {
                items.retain(|n| n.pinned);
            }
            let total = items.len();
            items.truncate(limit);
            let notes: Vec<Value> = items.iter().map(|s| summary_json(store, s)).collect();
            Ok(json!({ "total": total, "notes": notes }))
        }
        Command::Search { query, limit } => {
            if query.trim().is_empty() {
                return Err(ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    "search query cannot be empty",
                ));
            }
            let limit = (*limit).clamp(1, 100);
            let mut items = store.search(query, false);
            items.truncate(limit);
            let notes: Vec<Value> = items.iter().map(|s| summary_json(store, s)).collect();
            Ok(json!({ "query": query, "notes": notes }))
        }
        Command::Update {
            target,
            text,
            if_revision,
        } => {
            validate_text(text, MAX_STDIN_BYTES)?;
            let (id, _) = resolve_target(store, target, false, None)?;
            let current_revision = store.meta_for(&id).map(|m| m.revision).unwrap_or(1);
            if let Some(expected) = if_revision
                && *expected != current_revision
            {
                return Err(ProtocolError::with_details(
                    ErrorCode::RevisionConflict,
                    format!(
                        "Note was modified (current revision {current_revision}, expected {expected})"
                    ),
                    json!({
                        "current_revision": current_revision,
                        "expected_revision": expected,
                    }),
                ));
            }
            let normalized = normalize_newlines(text);
            let revision = store.replace_protocol_note(&id, &normalized)?;
            let updated_at = store.meta_for(&id).map(|m| m.updated_at).unwrap_or(0);
            Ok(json!({
                "id": id,
                "revision": revision,
                "updated_at": updated_at,
                "updated_at_iso": iso_time(updated_at),
            }))
        }
        Command::Open { .. } | Command::Toggle => Err(ProtocolError::new(
            ErrorCode::IpcUnavailable,
            "Jotling window is not running",
        )),
    }
}

pub fn success_envelope(action: &str, data: Value) -> Value {
    json!({
        "ok": true,
        "protocol_version": PROTOCOL_VERSION,
        "action": action,
        "data": data,
    })
}

pub fn error_envelope(action: &str, err: &ProtocolError) -> Value {
    let mut error = json!({
        "code": err.code,
        "message": err.message,
    });
    if let Some(details) = &err.details {
        error["details"] = details.clone();
    }
    json!({
        "ok": false,
        "protocol_version": PROTOCOL_VERSION,
        "action": action,
        "error": error,
    })
}

pub fn format_plain(action: &str, data: &Value) -> String {
    match action {
        "capabilities" => format!(
            "jotling {} (protocol v{})",
            data["app_version"].as_str().unwrap_or(""),
            PROTOCOL_VERSION
        ),
        "create" | "append" => data["id"].as_str().unwrap_or_default().to_string(),
        "read" => data["markdown"].as_str().unwrap_or_default().to_string(),
        "list" => data["notes"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|n| {
                        format!(
                            "{}\t{}\t{}",
                            n["id"].as_str().unwrap_or_default(),
                            n["title"].as_str().unwrap_or_default(),
                            n["updated_at_iso"].as_str().unwrap_or_default()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default(),
        "search" => data["notes"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|n| {
                        format!(
                            "{}\t{}\t{}",
                            n["id"].as_str().unwrap_or_default(),
                            n["title"].as_str().unwrap_or_default(),
                            n["snippet"].as_str().unwrap_or_default()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default(),
        "update" => format!(
            "{} {}",
            data["id"].as_str().unwrap_or_default(),
            data["revision"].as_u64().unwrap_or(1)
        ),
        "open" | "toggle" => "ok".into(),
        _ => data.to_string(),
    }
}

pub fn format_captured_task(text: &str) -> Option<String> {
    let normalized = normalize_newlines(text);
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut lines = trimmed.lines();
    let first = lines.next()?;
    let mut out = format!("- [ ] {first}");
    for line in lines {
        out.push('\n');
        if !line.trim().is_empty() {
            out.push_str("  ");
            out.push_str(line.trim_end());
        }
    }
    Some(out)
}
