use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

use gpui_kit::TestAppContext;
use gpui_kit::http_client::{AsyncBody, FakeHttpClient, Response};
use jotling::actions::register_keybindings;
use jotling::store::NoteStore;
use jotling::ui::NotesWindow;
use jotling::updater::{
    CHECK_INTERVAL_SECS, RELEASES_ATOM_URL, ReleaseInfo, compare_versions,
    fetch_latest_stable_release, is_newer_stable, parse_latest_stable_release, should_check_now,
};
use tempfile::TempDir;

const SAMPLE_ATOM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="en-US">
  <id>tag:github.com,2008:https://github.com/liruifengv/jotling/releases</id>
  <link type="text/html" rel="alternate" href="https://github.com/liruifengv/jotling/releases"/>
  <title>Release notes from jotling</title>
  <entry>
    <id>tag:github.com,2008:Repository/1477540454/v0.3.0-beta.1</id>
    <link rel="alternate" type="text/html" href="https://github.com/liruifengv/jotling/releases/tag/v0.3.0-beta.1"/>
    <title>v0.3.0-beta.1</title>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1477540454/v0.2.1</id>
    <link rel="alternate" type="text/html" href="https://github.com/liruifengv/jotling/releases/tag/v0.2.1?a=1&amp;b=2"/>
    <title>v0.2.1</title>
  </entry>
  <entry>
    <id>tag:github.com,2008:Repository/1477540454/v0.2.0</id>
    <link rel="alternate" type="text/html" href="https://github.com/liruifengv/jotling/releases/tag/v0.2.0"/>
    <title>v0.2.0</title>
  </entry>
</feed>"#;

#[test]
fn semantic_version_comparison_handles_numeric_and_prerelease_rules() {
    assert!(is_newer_stable("v0.2.2", "0.2.1"));
    assert!(is_newer_stable("0.10.0", "0.9.9"));
    assert!(is_newer_stable("1.0.0", "0.99.99"));
    assert!(is_newer_stable("0.2.1+build5", "0.2.0"));
    assert!(!is_newer_stable("0.2.1", "0.2.1"));
    assert!(!is_newer_stable("0.2.1", "v0.2.1"));
    assert!(!is_newer_stable("0.2.0", "0.2.1"));
    assert!(!is_newer_stable("0.3.0-beta.1", "0.2.1"));
    assert!(!is_newer_stable("not-a-version", "0.2.1"));
    assert_eq!(
        compare_versions("0.2", "0.2.0"),
        Some(std::cmp::Ordering::Equal)
    );
}

#[test]
fn atom_parser_skips_prereleases_and_extracts_stable_release() {
    let info = parse_latest_stable_release(SAMPLE_ATOM).unwrap();
    assert_eq!(info.version, "0.2.1");
    assert_eq!(
        info.url,
        "https://github.com/liruifengv/jotling/releases/tag/v0.2.1?a=1&b=2"
    );

    let fallback_xml = r#"<feed><entry><title>v0.4.0</title></entry></feed>"#;
    let fallback = parse_latest_stable_release(fallback_xml).unwrap();
    assert_eq!(fallback.version, "0.4.0");
    assert_eq!(
        fallback.url,
        "https://github.com/liruifengv/jotling/releases/tag/v0.4.0"
    );

    assert!(parse_latest_stable_release("<feed></feed>").is_none());
    assert!(
        parse_latest_stable_release("<feed><entry><title>v1.0.0-rc.1</title></entry></feed>")
            .is_none()
    );
}

#[test]
fn update_check_throttles_to_once_per_day() {
    let now = 1_800_000_000;
    assert!(should_check_now(0, now));
    assert!(!should_check_now(now - 3600, now));
    assert!(!should_check_now(now - CHECK_INTERVAL_SECS + 1, now));
    assert!(should_check_now(now - CHECK_INTERVAL_SECS, now));
    assert!(should_check_now(now + 60, now));
}

#[gpui_kit::test]
fn fetch_latest_release_parses_feed_and_rejects_http_errors(cx: &mut TestAppContext) {
    let client = FakeHttpClient::create(|req| async move {
        assert_eq!(req.uri().to_string(), RELEASES_ATOM_URL);
        Ok(Response::builder()
            .status(200)
            .body(AsyncBody::from(SAMPLE_ATOM))
            .unwrap())
    });
    let info = cx
        .foreground_executor()
        .block_on(fetch_latest_stable_release(client))
        .unwrap();
    assert_eq!(info.version, "0.2.1");

    let err = cx
        .foreground_executor()
        .block_on(fetch_latest_stable_release(
            FakeHttpClient::with_404_response(),
        ))
        .unwrap_err();
    assert!(err.to_string().contains("404"));

    let huge_client = FakeHttpClient::create(|_| async move {
        Ok(Response::builder()
            .status(200)
            .body(AsyncBody::from("x".repeat(600 * 1024)))
            .unwrap())
    });
    assert!(
        cx.foreground_executor()
            .block_on(fetch_latest_stable_release(huge_client))
            .is_err()
    );
}

#[gpui_kit::test]
fn background_update_check_is_silent_and_throttled(cx: &mut TestAppContext) {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = Arc::clone(&calls);
    let client = FakeHttpClient::create(move |_| {
        calls_clone.fetch_add(1, AtomicOrdering::SeqCst);
        async move {
            Ok(Response::builder()
                .status(200)
                .body(AsyncBody::from(
                    r#"<feed><entry><title>v99.0.0</title><link rel="alternate" href="https://github.com/liruifengv/jotling/releases/tag/v99.0.0"/></entry></feed>"#,
                ))
                .unwrap())
        }
    });

    cx.update(|cx| {
        gpui_kit::init(cx);
        markdown_editor::init(cx);
        register_keybindings(cx);
        cx.set_http_client(client);
    });

    let dir = TempDir::new().unwrap();
    let store = NoteStore::open(dir.path().to_path_buf()).unwrap();
    let (view, cx) =
        cx.add_window_view(move |window, cx| NotesWindow::new(store, false, window, cx));

    view.update_in(cx, |this, window, cx| {
        this.hide_window(window, cx);
        this.check_for_updates(false, window, cx);
    });
    cx.run_until_parked();

    view.read_with(cx, |this, _| {
        assert!(!this.is_checking_updates());
        assert!(
            !this.window_visible,
            "background check must not open the window"
        );
        assert_eq!(
            this.available_update(),
            Some(&ReleaseInfo {
                version: "99.0.0".into(),
                url: "https://github.com/liruifengv/jotling/releases/tag/v99.0.0".into(),
            })
        );
        assert!(this.store.meta.settings.last_update_check_at > 0);
    });
    assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);

    view.update_in(cx, |this, window, cx| {
        this.check_for_updates(false, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        calls.load(AtomicOrdering::SeqCst),
        1,
        "second background check within 24h is throttled"
    );

    view.update_in(cx, |this, window, cx| {
        this.store.meta.settings.last_update_check_at = 0;
        this.store.meta.settings.auto_check_updates = false;
        this.check_for_updates(false, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        calls.load(AtomicOrdering::SeqCst),
        1,
        "disabled auto-check must not hit the network"
    );

    view.update_in(cx, |this, window, cx| {
        this.check_for_updates(true, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        calls.load(AtomicOrdering::SeqCst),
        2,
        "manual check bypasses the 24h throttle and auto-check toggle"
    );
}
