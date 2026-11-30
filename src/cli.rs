use std::io::{IsTerminal as _, Read as _, Write as _};
use std::path::PathBuf;

use serde_json::Value;

use crate::ipc::{self, WireRequest, WireResponse};
use crate::protocol::{
    Command, ErrorCode, MAX_STDIN_BYTES, PROTOCOL_VERSION, ProtocolError, Request, Target,
    error_envelope, execute_on_store, format_plain, parse_url, success_envelope,
};
use crate::store::{NoteStore, StoreLock};

const USAGE: &str = "\
Jotling — Floating Markdown notes (Agent Protocol v1)

USAGE:
    jotling [--json] [--root <path>] <command> [options]

COMMANDS:
    capabilities                     Show protocol version, paths, and limits
    create [--title <str>] [--text <str> | --stdin] [--source <str>] [--key <str>] [--pin] [--open]
                                     Create a note silently (prints note ID)
    append <target> (--text <str> | --stdin) [--separator <str>] [--source <str>] [--open]
                                     Append Markdown to a note (today / inbox auto-created)
    read <target> [--meta]           Print a note's raw Markdown
    list [--pinned] [--limit <n>]    List notes by recency
    search <query> [--limit <n>]     Fuzzy-search note titles and content
    update <target> (--text <str> | --stdin) [--if-revision <n>]
                                     Replace a note's Markdown content
    open [<target>] [--search <q>]   Summon the window for human review
    toggle                           Show or hide the floating window
    install-cli                      Symlink the jotling CLI into /usr/local/bin (macOS)

TARGETS:
    <uuid> | current | today | inbox | pinned:<1-9> | title:<exact-title>

GLOBAL OPTIONS:
    --json                           Print a structured JSON envelope
    --root <path>                    Override the notes directory (env: JOTLING_DIR)
    --url <jotling://...>            Dispatch a jotling:// URL
    -h, --help                       Show this help
    -V, --version                    Show version
";

#[derive(Clone, Debug)]
pub struct ParsedCli {
    pub request: Request,
    pub root_override: Option<PathBuf>,
    pub show_meta: bool,
}

enum EarlyExit {
    Help,
    Version,
    InstallCli,
}

fn take_value(args: &[String], ix: &mut usize, flag: &str) -> Result<String, ProtocolError> {
    *ix += 1;
    args.get(*ix).cloned().ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::InvalidArgument,
            format!("missing value for {flag}"),
        )
    })
}

fn parse_limit(raw: Option<String>, default: usize) -> Result<usize, ProtocolError> {
    match raw {
        None => Ok(default),
        Some(s) => s.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::InvalidArgument,
                "limit must be a positive integer",
            )
        }),
    }
}

fn parse_cli_inner(
    args: &[String],
    stdin_data: Option<String>,
) -> Result<Result<ParsedCli, EarlyExit>, ProtocolError> {
    let mut json = false;
    let mut root_override = None;
    let mut url = None;
    let mut positional = Vec::new();
    let mut title = None;
    let mut text = None;
    let mut use_stdin = false;
    let mut source = None;
    let mut key = None;
    let mut pin = false;
    let mut open = false;
    let mut separator = None;
    let mut show_meta = false;
    let mut pinned_only = false;
    let mut limit_raw = None;
    let mut if_revision = None;
    let mut search_overlay = None;

    let mut ix = 0;
    while ix < args.len() {
        let arg = args[ix].as_str();
        match arg {
            "--json" => json = true,
            "--root" => root_override = Some(PathBuf::from(take_value(args, &mut ix, arg)?)),
            "--url" => url = Some(take_value(args, &mut ix, arg)?),
            "-h" | "--help" => return Ok(Err(EarlyExit::Help)),
            "-V" | "--version" => return Ok(Err(EarlyExit::Version)),
            "--title" => title = Some(take_value(args, &mut ix, arg)?),
            "--text" => text = Some(take_value(args, &mut ix, arg)?),
            "--stdin" => use_stdin = true,
            "--source" => source = Some(take_value(args, &mut ix, arg)?),
            "--key" => key = Some(take_value(args, &mut ix, arg)?),
            "--pin" => pin = true,
            "--open" => open = true,
            "--separator" => separator = Some(take_value(args, &mut ix, arg)?),
            "--meta" => show_meta = true,
            "--pinned" => pinned_only = true,
            "--limit" => limit_raw = Some(take_value(args, &mut ix, arg)?),
            "--if-revision" => {
                let raw = take_value(args, &mut ix, arg)?;
                let rev = raw.parse::<u64>().ok().filter(|r| *r > 0).ok_or_else(|| {
                    ProtocolError::new(
                        ErrorCode::InvalidArgument,
                        "--if-revision must be a positive integer",
                    )
                })?;
                if_revision = Some(rev);
            }
            "--search" => search_overlay = Some(take_value(args, &mut ix, arg)?),
            _ if arg.starts_with("--") => {
                return Err(ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    format!("unknown option '{arg}'"),
                ));
            }
            _ => positional.push(arg.to_string()),
        }
        ix += 1;
    }

    if let Some(raw_url) = url {
        let mut req = parse_url(&raw_url)?;
        req.json |= json;
        return Ok(Ok(ParsedCli {
            request: req,
            root_override,
            show_meta: false,
        }));
    }

    let Some(cmd_name) = positional.first().map(|s| s.as_str()) else {
        return Ok(Err(EarlyExit::Help));
    };
    let rest = &positional[1..];

    let resolve_body = |required: bool| -> Result<String, ProtocolError> {
        if use_stdin && text.is_some() {
            return Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                "--text and --stdin are mutually exclusive",
            ));
        }
        if use_stdin {
            return Ok(stdin_data.unwrap_or_default());
        }
        match text {
            Some(t) => Ok(t),
            None if required => Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                "missing content: pass --text <str> or --stdin",
            )),
            None => Ok(String::new()),
        }
    };

    let command = match cmd_name {
        "help" => return Ok(Err(EarlyExit::Help)),
        "version" => return Ok(Err(EarlyExit::Version)),
        "install-cli" => return Ok(Err(EarlyExit::InstallCli)),
        "capabilities" => Command::Capabilities,
        "create" => Command::Create {
            title,
            text: resolve_body(false)?,
            source,
            key,
            pin,
            open,
        },
        "append" => {
            let target = rest.first().ok_or_else(|| {
                ProtocolError::new(ErrorCode::InvalidArgument, "append requires a <target>")
            })?;
            Command::Append {
                target: Target::parse(target)?,
                text: resolve_body(true)?,
                separator: separator.unwrap_or_else(|| "\n".into()),
                source,
                open,
            }
        }
        "read" => {
            let target = rest.first().ok_or_else(|| {
                ProtocolError::new(ErrorCode::InvalidArgument, "read requires a <target>")
            })?;
            Command::Read {
                target: Target::parse(target)?,
            }
        }
        "list" => Command::List {
            pinned: pinned_only,
            limit: parse_limit(limit_raw, 50)?,
        },
        "search" => {
            if rest.is_empty() {
                return Err(ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    "search requires a <query>",
                ));
            }
            Command::Search {
                query: rest.join(" "),
                limit: parse_limit(limit_raw, 20)?,
            }
        }
        "update" => {
            let target = rest.first().ok_or_else(|| {
                ProtocolError::new(ErrorCode::InvalidArgument, "update requires a <target>")
            })?;
            Command::Update {
                target: Target::parse(target)?,
                text: resolve_body(true)?,
                if_revision,
            }
        }
        "open" => {
            let target = rest.first().map(|t| Target::parse(t)).transpose()?;
            Command::Open {
                target,
                search: search_overlay,
            }
        }
        "toggle" => Command::Toggle,
        other => {
            return Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("unknown command '{other}' (run 'jotling --help')"),
            ));
        }
    };

    Ok(Ok(ParsedCli {
        request: Request {
            command,
            json,
            respond_clipboard: false,
        },
        root_override,
        show_meta,
    }))
}

pub fn parse_cli(args: &[String], stdin_data: Option<String>) -> Result<ParsedCli, ProtocolError> {
    match parse_cli_inner(args, stdin_data)? {
        Ok(parsed) => Ok(parsed),
        Err(EarlyExit::Help) => Err(ProtocolError::new(ErrorCode::InvalidArgument, USAGE)),
        Err(EarlyExit::Version) => Err(ProtocolError::new(
            ErrorCode::InvalidArgument,
            format!(
                "jotling {} (protocol v{PROTOCOL_VERSION})",
                env!("CARGO_PKG_VERSION")
            ),
        )),
        Err(EarlyExit::InstallCli) => Err(ProtocolError::new(
            ErrorCode::ForbiddenAction,
            "install-cli must be run directly from the terminal",
        )),
    }
}

pub fn render_result(req: &Request, result: &Result<Value, ProtocolError>) -> WireResponse {
    let action = req.command.name();
    match result {
        Ok(data) => {
            let stdout = if req.json {
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&success_envelope(action, data.clone()))
                        .unwrap_or_default()
                )
            } else {
                let plain = format_plain(action, data);
                if plain.ends_with('\n') || plain.is_empty() {
                    plain
                } else {
                    format!("{plain}\n")
                }
            };
            WireResponse {
                exit_code: 0,
                stdout,
                stderr: String::new(),
            }
        }
        Err(err) => {
            let stderr = if req.json {
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&error_envelope(action, err)).unwrap_or_default()
                )
            } else {
                format!("error [{}]: {}\n", err.code.as_str(), err.message)
            };
            WireResponse {
                exit_code: err.code.exit_code(),
                stdout: String::new(),
                stderr,
            }
        }
    }
}

pub fn install_cli_symlink() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let link = PathBuf::from("/usr/local/bin/jotling");
        if let Some(parent) = link.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(existing) = std::fs::read_link(&link)
            && existing == exe
        {
            return Ok(format!("Already installed: {}", link.display()));
        }
        if link.exists() || std::fs::symlink_metadata(&link).is_ok() {
            let _ = std::fs::remove_file(&link);
        }
        std::os::unix::fs::symlink(&exe, &link)
            .map_err(|e| format!("could not create {}: {e}", link.display()))?;
        Ok(format!("Installed: {}", link.display()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Ok(format!("Add to your user PATH: {dir}"))
    }
}

fn install_cli() -> i32 {
    match install_cli_symlink() {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(err) => {
            eprintln!("error: {err}");
            if cfg!(target_os = "macos")
                && let Ok(exe) = std::env::current_exe()
            {
                eprintln!(
                    "Run manually:\n  sudo ln -sf \"{}\" \"/usr/local/bin/jotling\"",
                    exe.display()
                );
            }
            5
        }
    }
}

fn read_stdin_capped() -> Result<String, ProtocolError> {
    let mut buf = Vec::new();
    std::io::stdin()
        .take((MAX_STDIN_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| {
            ProtocolError::new(ErrorCode::IoError, format!("failed to read stdin: {e}"))
        })?;
    if buf.len() > MAX_STDIN_BYTES {
        return Err(ProtocolError::new(
            ErrorCode::PayloadTooLarge,
            format!("stdin exceeds the {MAX_STDIN_BYTES} byte limit"),
        ));
    }
    String::from_utf8(buf)
        .map_err(|_| ProtocolError::new(ErrorCode::InvalidArgument, "stdin must be valid UTF-8"))
}

pub fn has_url_arg(args: &[String]) -> bool {
    args.iter().any(|a| a == "--url") || (args.len() == 1 && args[0].starts_with("jotling://"))
}

pub fn run_if_cli() -> Option<i32> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0].starts_with("-psn_") {
        args.clear();
    }
    if args.is_empty() {
        return None;
    }
    if args.len() == 1 && args[0].starts_with("jotling://") {
        args = vec!["--url".into(), args.remove(0)];
    }

    if args.iter().any(|a| a == "--help" || a == "-h") || (args.len() == 1 && args[0] == "help") {
        print!("{USAGE}");
        return Some(0);
    }
    if args.iter().any(|a| a == "--version" || a == "-V")
        || (args.len() == 1 && args[0] == "version")
    {
        println!(
            "jotling {} (protocol v{PROTOCOL_VERSION})",
            env!("CARGO_PKG_VERSION")
        );
        return Some(0);
    }
    if args.first().is_some_and(|a| a == "install-cli") {
        return Some(install_cli());
    }

    if has_url_arg(&args) {
        if let Some(resp) = ipc::try_send(&WireRequest {
            args,
            stdin_data: None,
        }) {
            emit(&resp);
            return Some(resp.exit_code);
        }
        return None;
    }

    let wants_stdin = args.iter().any(|a| a == "--stdin");
    let stdin_data = if wants_stdin {
        if std::io::stdin().is_terminal() {
            Some(String::new())
        } else {
            match read_stdin_capped() {
                Ok(data) => Some(data),
                Err(err) => {
                    let json = args.iter().any(|a| a == "--json");
                    let resp = render_result(
                        &Request {
                            command: Command::Capabilities,
                            json,
                            respond_clipboard: false,
                        },
                        &Err(err),
                    );
                    emit(&resp);
                    return Some(resp.exit_code);
                }
            }
        }
    } else {
        None
    };

    let json = args.iter().any(|a| a == "--json");
    if let Some(resp) = ipc::try_send(&WireRequest {
        args: args.clone(),
        stdin_data: stdin_data.clone(),
    }) {
        emit(&resp);
        return Some(resp.exit_code);
    }

    let parsed = match parse_cli(&args, stdin_data) {
        Ok(p) => p,
        Err(err) => {
            let resp = render_result(
                &Request {
                    command: Command::Capabilities,
                    json,
                    respond_clipboard: false,
                },
                &Err(err),
            );
            emit(&resp);
            return Some(resp.exit_code);
        }
    };

    let root = parsed
        .root_override
        .clone()
        .unwrap_or_else(NoteStore::default_root);
    let result = run_headless(&root, &parsed);
    let mut resp = render_result(&parsed.request, &result);
    if resp.exit_code == 0
        && parsed.show_meta
        && !parsed.request.json
        && let Ok(data) = &result
    {
        resp.stderr = format!(
            "id: {}\nrevision: {}\ntitle: {}\npath: {}\n",
            data["id"].as_str().unwrap_or_default(),
            data["revision"].as_u64().unwrap_or(1),
            data["title"].as_str().unwrap_or_default(),
            data["path"].as_str().unwrap_or_default()
        );
    }
    emit(&resp);
    Some(resp.exit_code)
}

fn run_headless(root: &std::path::Path, parsed: &ParsedCli) -> Result<Value, ProtocolError> {
    let _lock = StoreLock::acquire(root)
        .map_err(|e| ProtocolError::new(ErrorCode::StoreLocked, format!("{e:#}")))?;
    let mut store = NoteStore::open(root.to_path_buf()).map_err(ProtocolError::from)?;
    execute_on_store(&mut store, &parsed.request.command, false)
}

fn emit(resp: &WireResponse) {
    if !resp.stdout.is_empty() {
        let _ = std::io::stdout().write_all(resp.stdout.as_bytes());
        let _ = std::io::stdout().flush();
    }
    if !resp.stderr.is_empty() {
        let _ = std::io::stderr().write_all(resp.stderr.as_bytes());
        let _ = std::io::stderr().flush();
    }
}
