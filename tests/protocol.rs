use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use jotling::actions::register_keybindings;
use jotling::cli::parse_cli;
use jotling::ipc::WireRequest;
use jotling::platform::CaptureError;
use jotling::protocol::{
    Command, ErrorCode, MAX_URL_TEXT_BYTES, Target, execute_on_store, format_captured_task,
    parse_url,
};
use jotling::store::{NoteStore, StoreLock};
use jotling::ui::NotesWindow;
use jotling::ui::window::Overlay;
use tempfile::TempDir;

#[test]
fn parse_url_supports_actions_and_encoding() {
    let req = parse_url(
        "jotling://create?title=%E7%81%B5%E6%84%9F&text=-%20%5B%20%5D%20first%0Asecond%2Bline&pin=1&respond=clipboard",
    )
    .unwrap();
    assert!(req.respond_clipboard);
    assert!(req.json);
    match req.command {
        Command::Create {
            title,
            text,
            pin,
            open,
            ..
        } => {
            assert_eq!(title.as_deref(), Some("灵感"));
            assert_eq!(text, "- [ ] first\nsecond+line");
            assert!(pin);
            assert!(!open);
        }
        other => panic!("unexpected command: {other:?}"),
    }

    let req = parse_url("jotling://append?target=today&text=hello").unwrap();
    assert!(matches!(
        req.command,
        Command::Append {
            target: Target::Today,
            ..
        }
    ));

    let id = uuid::Uuid::new_v4();
    let req = parse_url(&format!("jotling://open?id={id}")).unwrap();
    assert!(matches!(
        req.command,
        Command::Open {
            target: Some(Target::Id(_)),
            ..
        }
    ));

    let req = parse_url("jotling://search?query=roadmap").unwrap();
    assert!(matches!(
        req.command,
        Command::Open {
            search: Some(ref q),
            ..
        } if q == "roadmap"
    ));

    assert!(matches!(
        parse_url("jotling://toggle").unwrap().command,
        Command::Toggle
    ));
}

#[test]
fn parse_url_enforces_security_and_limits() {
    assert_eq!(
        parse_url("https://create").unwrap_err().code,
        ErrorCode::InvalidUrl
    );
    assert_eq!(
        parse_url("jotling://create?v=2").unwrap_err().code,
        ErrorCode::UnsupportedVersion
    );
    for forbidden in ["read", "list", "update", "capabilities"] {
        assert_eq!(
            parse_url(&format!("jotling://{forbidden}"))
                .unwrap_err()
                .code,
            ErrorCode::ForbiddenAction
        );
    }
    let huge = "a".repeat(MAX_URL_TEXT_BYTES + 1);
    assert_eq!(
        parse_url(&format!("jotling://create?text={huge}"))
            .unwrap_err()
            .code,
        ErrorCode::PayloadTooLarge
    );
    assert_eq!(
        parse_url("jotling://create?open=maybe").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        parse_url("jotling://nuke").unwrap_err().code,
        ErrorCode::InvalidArgument
    );
}

#[test]
fn parse_cli_handles_stdin_and_flags() {
    let parsed = parse_cli(
        &[
            "create".into(),
            "--title".into(),
            "Review".into(),
            "--stdin".into(),
            "--source".into(),
            "kimi-code".into(),
            "--key".into(),
            "r1".into(),
            "--json".into(),
        ],
        Some("# body".into()),
    )
    .unwrap();
    assert!(parsed.request.json);
    assert!(matches!(
        parsed.request.command,
        Command::Create { ref text, .. } if text == "# body"
    ));

    assert!(
        parse_cli(
            &[
                "create".into(),
                "--text".into(),
                "a".into(),
                "--stdin".into()
            ],
            Some("b".into())
        )
        .is_err()
    );

    let parsed = parse_cli(
        &[
            "search".into(),
            "release".into(),
            "notes".into(),
            "--limit".into(),
            "3".into(),
        ],
        None,
    )
    .unwrap();
    assert!(matches!(
        parsed.request.command,
        Command::Search { ref query, limit: 3 } if query == "release notes"
    ));

    let parsed = parse_cli(
        &[
            "update".into(),
            "today".into(),
            "--stdin".into(),
            "--if-revision".into(),
            "2".into(),
        ],
        Some("new".into()),
    )
    .unwrap();
    assert!(matches!(
        parsed.request.command,
        Command::Update {
            target: Target::Today,
            if_revision: Some(2),
            ..
        }
    ));

    assert!(Target::parse("../../etc/passwd").is_err());
    assert!(Target::parse("pinned:0").is_err());
}

#[test]
fn store_execution_covers_crud_idempotency_and_locking() {
    let dir = TempDir::new().unwrap();
    let mut store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let original_current = store.meta.current_note_id.clone();

    let caps = execute_on_store(&mut store, &Command::Capabilities, false).unwrap();
    assert_eq!(caps["gui_running"], false);
    assert!(caps["actions"].as_array().unwrap().len() >= 9);

    let create_cmd = Command::Create {
        title: Some("Release Plan".into()),
        text: "- [ ] Package\n".into(),
        source: Some("test-agent".into()),
        key: Some("release:v1".into()),
        pin: true,
        open: false,
    };
    let created = execute_on_store(&mut store, &create_cmd, false).unwrap();
    let note_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["created"], true);
    assert_eq!(created["title"], "Release Plan");
    assert_eq!(created["pinned"], true);
    assert_eq!(store.meta.current_note_id, original_current);

    let dup = execute_on_store(&mut store, &create_cmd, false).unwrap();
    assert_eq!(dup["id"], note_id);
    assert_eq!(dup["created"], false);

    let read = execute_on_store(
        &mut store,
        &Command::Read {
            target: Target::Pinned(1),
        },
        false,
    )
    .unwrap();
    assert_eq!(read["markdown"], "# Release Plan\n\n- [ ] Package\n");
    assert_eq!(read["revision"], 1);
    assert_eq!(read["source"], "test-agent");

    let conflict = execute_on_store(
        &mut store,
        &Command::Update {
            target: Target::Id(note_id.clone()),
            text: "overwritten".into(),
            if_revision: Some(99),
        },
        false,
    )
    .unwrap_err();
    assert_eq!(conflict.code, ErrorCode::RevisionConflict);

    let updated = execute_on_store(
        &mut store,
        &Command::Update {
            target: Target::Title("Release Plan".into()),
            text: "# Release Plan\n\n- [x] Package\n".into(),
            if_revision: Some(1),
        },
        false,
    )
    .unwrap();
    assert_eq!(updated["revision"], 2);

    let appended_today = execute_on_store(
        &mut store,
        &Command::Append {
            target: Target::Today,
            text: "- [ ] First task\n".into(),
            separator: "\n".into(),
            source: None,
            open: false,
        },
        false,
    )
    .unwrap();
    assert_eq!(appended_today["created_target"], true);
    let today_id = appended_today["id"].as_str().unwrap().to_string();

    let appended_again = execute_on_store(
        &mut store,
        &Command::Append {
            target: Target::Today,
            text: "\n\n- [ ] Second task".into(),
            separator: "\n".into(),
            source: None,
            open: false,
        },
        false,
    )
    .unwrap();
    assert_eq!(appended_again["id"], today_id);
    assert_eq!(appended_again["created_target"], false);

    let today_md = store.load_note(&today_id).unwrap();
    assert!(today_md.contains("- [ ] First task\n- [ ] Second task"));

    execute_on_store(
        &mut store,
        &Command::Update {
            target: Target::Id(today_id.clone()),
            text: "# Renamed Daily\n\n- [x] Done\n".into(),
            if_revision: None,
        },
        false,
    )
    .unwrap();
    let (resolved_after_rename, _) =
        jotling::protocol::resolve_target(&mut store, &Target::Today, false, None).unwrap();
    assert_eq!(resolved_after_rename, today_id);

    let list = execute_on_store(
        &mut store,
        &Command::List {
            pinned: true,
            limit: 10,
        },
        false,
    )
    .unwrap();
    assert_eq!(list["total"], 1);
    assert_eq!(list["notes"][0]["id"], note_id);

    let search = execute_on_store(
        &mut store,
        &Command::Search {
            query: "Renamed".into(),
            limit: 10,
        },
        false,
    )
    .unwrap();
    assert_eq!(search["notes"][0]["id"], today_id);

    assert_eq!(
        execute_on_store(&mut store, &Command::Toggle, false)
            .unwrap_err()
            .code,
        ErrorCode::IpcUnavailable
    );
}

#[test]
fn title_target_rejects_ambiguous_matches() {
    let dir = TempDir::new().unwrap();
    let mut store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    for _ in 0..2 {
        execute_on_store(
            &mut store,
            &Command::Create {
                title: Some("Same Title".into()),
                text: String::new(),
                source: None,
                key: None,
                pin: false,
                open: false,
            },
            false,
        )
        .unwrap();
    }
    let err = jotling::protocol::resolve_target(
        &mut store,
        &Target::Title("Same Title".into()),
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::AmbiguousTarget);
}

#[test]
fn store_lock_excludes_concurrent_headless_writers() {
    let dir = TempDir::new().unwrap();
    let _guard = StoreLock::acquire(dir.path()).unwrap();
    assert!(StoreLock::acquire(dir.path()).is_err());
}

#[gpui_kit::test]
fn gui_executes_protocol_requests_and_updates_ui(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    let dir = TempDir::new().unwrap();
    let store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let (view, cx): (Entity<NotesWindow>, &mut VisualTestContext) =
        cx.add_window_view(move |window, cx| NotesWindow::new(store, false, window, cx));

    view.update_in(cx, |this, window, cx| this.hide_window(window, cx));

    let created_id = view.update_in(cx, |this, window, cx| {
        let resp = this.handle_wire_request(
            WireRequest {
                args: vec![
                    "--url".into(),
                    "jotling://create?title=Agent%20Note&text=hello%20world".into(),
                ],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        assert!(
            !this.window_visible,
            "silent URL create must not open window"
        );
        resp.stdout.trim().to_string()
    });

    view.update_in(cx, |this, window, cx| {
        let resp = this.handle_wire_request(
            WireRequest {
                args: vec![
                    "append".into(),
                    created_id.clone(),
                    "--text".into(),
                    "\n- [x] done".into(),
                ],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        assert!(!this.window_visible);

        let resp = this.handle_wire_request(
            WireRequest {
                args: vec!["open".into(), created_id.clone()],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        assert!(this.window_visible);
        assert_eq!(this.current.id, created_id);
        assert!(this.editor.read(cx).source().contains("- [x] done"));
    });

    view.update_in(cx, |this, window, cx| {
        let resp = this.handle_wire_request(
            WireRequest {
                args: vec![
                    "append".into(),
                    created_id.clone(),
                    "--text".into(),
                    "appended while open".into(),
                ],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        assert!(
            this.editor
                .read(cx)
                .source()
                .contains("appended while open")
        );

        let resp = this.handle_wire_request(
            WireRequest {
                args: vec!["--url".into(), "jotling://search?query=Agent".into()],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        assert!(matches!(this.overlay, Overlay::Browse { .. }));

        let resp = this.handle_wire_request(
            WireRequest {
                args: vec!["toggle".into()],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0);
        assert!(this.window_visible);
    });
}

#[gpui_kit::test]
fn global_capture_appends_inbox_tasks_and_preserves_open_edits(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
    });
    assert_eq!(format_captured_task("  \n\t "), None);
    assert_eq!(
        format_captured_task("First line\r\n  second line  \n\nthird").as_deref(),
        Some("- [ ] First line\n    second line\n\n  third")
    );

    let dir = TempDir::new().unwrap();
    let store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let (view, cx): (Entity<NotesWindow>, &mut VisualTestContext) =
        cx.add_window_view(move |window, cx| NotesWindow::new(store, false, window, cx));

    view.update_in(cx, |this, window, cx| {
        this.hide_window(window, cx);
        this.finish_capture(
            Ok("Explain lifetimes\r\n  with examples".into()),
            window,
            cx,
        );
        assert!(!this.window_visible, "capture must not open the window");

        let resp = this.handle_wire_request(
            WireRequest {
                args: vec!["read".into(), "inbox".into(), "--json".into()],
                stdin_data: None,
            },
            window,
            cx,
        );
        assert_eq!(resp.exit_code, 0, "{}", resp.stderr);
        let data: serde_json::Value = serde_json::from_str(&resp.stdout).unwrap();
        assert_eq!(
            data["data"]["markdown"].as_str(),
            Some("# Inbox\n- [ ] Explain lifetimes\n    with examples")
        );
        assert_eq!(data["data"]["source"].as_str(), Some("capture"));

        this.handle_wire_request(
            WireRequest {
                args: vec!["open".into(), "inbox".into()],
                stdin_data: None,
            },
            window,
            cx,
        );
        this.focus_editor(window, cx);
    });

    view.update_in(cx, |this, _, cx| {
        this.editor.update(cx, |e, cx| {
            let leaf = e.model().document().leaves().nth(1).unwrap().id();
            e.set_selection(
                markdown_editor::BlockSelection::caret(markdown_editor::BlockPosition::new(
                    leaf, 0,
                )),
                cx,
            )
            .unwrap();
        });
    });
    cx.simulate_input("Draft: ");

    view.update_in(cx, |this, window, cx| {
        assert!(this.editor.read(cx).source().contains("Draft: "));
        this.finish_capture(Ok("Compare Pin and Rc".into()), window, cx);
        let updated = this.editor.read(cx).source();
        assert!(updated.contains("- [ ] Draft: Explain lifetimes"));
        assert!(updated.contains("\n- [ ] Compare Pin and Rc"));

        let before_empty = updated.clone();
        this.finish_capture(Ok("   \n".into()), window, cx);
        this.finish_capture(Err(CaptureError::NoSelection), window, cx);
        assert_eq!(this.editor.read(cx).source(), before_empty);
    });
}
