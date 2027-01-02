//! Headless `AppDriver` UI integration tests covering multi-tab editing,
//! syntax highlighting, find and replace, go-to-line, zoom, preferences font
//! picker, external disk-change alerts, and single-instance file deduplication.

use std::{
    fmt::Write as _,
    fs, thread,
    time::{Duration, Instant},
};

use meridian_toolkit::{SyntaxHighlighter, prelude::*, testing::AppDriver};

use crate::{
    app::{ChordApp, message::Message, window::WindowId},
    config::Config,
    document::HIGHLIGHT_WINDOW_THRESHOLD,
};

fn test_fonts() -> Vec<FontFamilyInfo> {
    vec![
        FontFamilyInfo {
            name: "DejaVu Sans Mono".to_owned(),
            monospace: true,
        },
        FontFamilyInfo {
            name: "Inter".to_owned(),
            monospace: false,
        },
        FontFamilyInfo {
            name: "JetBrains Mono".to_owned(),
            monospace: true,
        },
    ]
}

fn launch_app() -> AppDriver<ChordApp> {
    AppDriver::with_size(960.0, 640.0, |sender| {
        ChordApp::new(sender, Config::default(), false).with_test_fonts(test_fonts())
    })
}

#[test]
fn multi_tab_open_switch_and_close_with_unsaved_confirmation() {
    let mut app = launch_app();
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 1);

    app.shortcut("<Control>t");
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 2);
    assert_eq!(app.with(|state| state.main_window().active_tab), 1);

    app.type_into("Document Editor", "unsaved draft");
    assert!(app.with(|state| state.main_window().active_document().unwrap().is_modified()));

    app.shortcut("<Control>Tab");
    assert_eq!(app.with(|state| state.main_window().active_tab), 0);

    app.shortcut("<Control>Tab");
    assert_eq!(app.with(|state| state.main_window().active_tab), 1);

    app.shortcut("<Control>w");
    assert!(app.shows("Save Changes?"));

    app.press("Cancel");
    assert!(!app.shows("Save Changes?"));
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 2);

    app.shortcut("<Control>w");
    assert!(app.shows("Save Changes?"));
    app.press("Discard");
    assert!(!app.shows("Save Changes?"));
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 1);
}

#[test]
fn typing_and_syntax_highlighting_with_makefile_tab_override() {
    let dir = tempfile::tempdir().unwrap();
    let rs_path = dir.path().join("demo.rs");
    let mk_path = dir.path().join("Makefile");
    fs::write(&rs_path, "fn main() {}\n").unwrap();
    fs::write(&mk_path, "all:\n\techo ok\n").unwrap();

    let mut app = launch_app();
    app.send(Message::OpenTargets(vec![
        OpenTarget::Path(rs_path.clone()),
        OpenTarget::Path(mk_path.clone()),
    ]));

    assert_eq!(app.with(|state| state.main_window().tabs.len()), 2);
    assert!(app.with(|state| {
        let mk_doc = state.main_window().active_document().unwrap();
        mk_doc.is_makefile() && !mk_doc.effective_indent_with_spaces(state.config().insert_spaces)
    }));

    app.shortcut("<Control>Tab");
    assert_eq!(app.with(|state| state.main_window().active_tab), 0);
    app.type_into("Document Editor", "pub fn greet() -> i32 { 7 }");
    assert!(app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        assert_eq!(doc.highlighter.syntax_name(), "Rust");
        !doc.highlighter
            .highlight_line(0, &doc.handle.line(0).unwrap(), true)
            .is_empty()
    }));
}

#[test]
fn find_and_replace_stepping_and_replacing() {
    let mut app = launch_app();
    app.type_into("Document Editor", "alpha beta alpha gamma alpha");

    app.shortcut("<Control>f");
    app.type_into("Find", "alpha");
    assert!(app.shows("1 of 3"));

    app.press("Next Match");
    assert!(app.shows("2 of 3"));

    app.press("Next Match");
    assert!(app.shows("3 of 3"));

    app.press("Previous Match");
    assert!(app.shows("2 of 3"));

    app.shortcut("<Control>h");
    app.type_into("Replace", "omega");
    app.press("Replace");
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().handle.text()),
        "alpha beta omega gamma alpha"
    );

    app.press("Replace All");
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().handle.text()),
        "omega beta omega gamma omega"
    );
    assert!(app.shows("No results"));
}

#[test]
fn go_to_line_and_column_navigation() {
    let mut app = launch_app();
    app.type_into("Document Editor", "one\ntwo\nthree four\nfive");

    app.shortcut("<Control>l");
    assert!(app.shows("Go to Line"));

    app.type_into("Line or line:column", "3:7");
    app.press("Go");

    assert!(!app.shows("Go to Line"));
    assert_eq!(
        app.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .handle
                .cursor_line_col()
        }),
        (3, 7)
    );
}

#[test]
fn zoom_and_preferences_font_picker() {
    let mut app = launch_app();
    assert!((app.with(ChordApp::zoom) - 1.0).abs() < f32::EPSILON);

    app.shortcut("<Control>plus");
    assert!((app.with(ChordApp::zoom) - 1.1).abs() < 0.001);
    assert!(app.shows("110%"));

    app.shortcut("<Control>minus");
    assert!((app.with(ChordApp::zoom) - 1.0).abs() < 0.001);

    app.shortcut("<Control>plus");
    app.shortcut("<Control>plus");
    app.shortcut("<Control>0");
    assert!((app.with(ChordApp::zoom) - 1.0).abs() < 0.001);

    assert_eq!(app.window_count(), 1);
    app.shortcut("<Control>comma");
    assert_eq!(app.window_count(), 2);
    assert!(app.shows("Preferences"));
    assert_eq!(
        app.value_of("Editor Font").as_deref(),
        Some("Use System Default")
    );

    app.press("Editor Font");
    assert!(app.shows("JetBrains Mono"));
    assert!(!app.shows("Inter"));

    app.type_into("Search fonts", "jet");
    app.press("JetBrains Mono");
    assert_eq!(
        app.with(|state| state.config().font_family.clone()),
        Some("JetBrains Mono".to_owned())
    );
    assert_eq!(
        app.value_of("Editor Font").as_deref(),
        Some("JetBrains Mono")
    );

    app.send(Message::ClosePreferences);
    assert_eq!(app.window_count(), 1);
}

#[test]
fn on_open_deduplicates_existing_tabs_and_opens_nonexistent_paths() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.txt");
    let second = dir.path().join("not-yet-created.txt");
    fs::write(&first, "from disk").unwrap();

    let mut app = launch_app();
    app.send(Message::OpenTargets(vec![
        OpenTarget::Path(first.clone()),
        OpenTarget::Path(second.clone()),
    ]));
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 2);
    assert_eq!(app.with(|state| state.main_window().active_tab), 1);
    assert!(app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        doc.path.as_deref() == Some(second.as_path()) && doc.handle.is_empty()
    }));

    // Opening `first` again focuses tab 0 instead of adding a third tab.
    app.send(Message::OpenTargets(vec![OpenTarget::Path(first.clone())]));
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 2);
    assert_eq!(app.with(|state| state.main_window().active_tab), 0);
}

#[test]
fn external_disk_change_banner_reload_and_overwrite_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("watched.txt");
    fs::write(&path, "version one").unwrap();

    let mut app = launch_app();
    app.send(Message::OpenTargets(vec![OpenTarget::Path(path.clone())]));

    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "version two").unwrap();

    app.send(Message::PollDiskChanges);
    app.run_until("external disk change banner", |app| {
        app.shows("The file changed on disk")
    });

    // Saving without reloading asks for overwrite confirmation first.
    app.type_into("Document Editor", "local edit");
    app.shortcut("<Control>s");
    assert!(app.shows("Replace the File on Disk?"));

    app.press("Cancel");
    assert!(!app.shows("Replace the File on Disk?"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "version two");

    app.press("Reload");
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().handle.text()),
        "version two"
    );
}

#[test]
fn single_tab_modified_indicator_and_invalid_regex_feedback() {
    let mut app = launch_app();
    assert!(!app.shows("• Untitled Document"));

    app.type_into("Document Editor", "hello world");
    assert!(app.shows("• Untitled Document"));

    app.shortcut("<Control>f");
    app.press("Regular Expressions");
    app.type_into("Find", "[unclosed");
    assert!(app.shows("Invalid regex"));
}

fn tab_titles(app: &AppDriver<ChordApp>, win_id: WindowId) -> Vec<String> {
    app.with(|state| {
        state
            .window(win_id)
            .map(|win| win.tabs.iter().map(|doc| doc.title().to_owned()).collect())
            .unwrap_or_default()
    })
}

fn open_named_files(app: &mut AppDriver<ChordApp>, dir: &std::path::Path, names: &[&str]) {
    let targets: Vec<OpenTarget> = names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            fs::write(&path, format!("body of {name}\n")).unwrap();
            OpenTarget::Path(path)
        })
        .collect();
    app.send(Message::OpenTargets(targets));
}

#[test]
fn tab_drag_reorders_within_window_and_rolls_back_on_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch_app();
    open_named_files(
        &mut app,
        dir.path(),
        &["first.txt", "second.txt", "third.txt"],
    );
    let main_id = app.with(|state| state.main_window().id);
    let ids_before: Vec<_> = app.with(|state| {
        state
            .window(main_id)
            .unwrap()
            .tabs
            .iter()
            .map(|doc| doc.id)
            .collect()
    });
    assert_eq!(
        tab_titles(&app, main_id),
        ["first.txt", "second.txt", "third.txt"]
    );
    assert_eq!(
        app.with(|state| state.window(main_id).unwrap().active_tab),
        2
    );

    app.send(Message::DragTab(main_id, 0, DragPhase::Began));
    app.send(Message::DragTab(main_id, 0, DragPhase::Moved));
    app.send(Message::TabOver(main_id, 3));
    assert_eq!(
        tab_titles(&app, main_id),
        ["second.txt", "third.txt", "first.txt"]
    );
    assert_eq!(
        app.with(|state| state.window(main_id).unwrap().active_tab),
        1
    );

    app.send(Message::TabOver(main_id, 3));
    assert_eq!(
        tab_titles(&app, main_id),
        ["second.txt", "third.txt", "first.txt"]
    );

    app.send(Message::DragTab(main_id, 0, DragPhase::Refused));
    assert_eq!(
        tab_titles(&app, main_id),
        ["first.txt", "second.txt", "third.txt"]
    );
    assert_eq!(
        app.with(|state| state.window(main_id).unwrap().active_tab),
        2
    );
    assert!(!app.with(ChordApp::has_active_tab_drag));

    app.send(Message::DragTab(main_id, 0, DragPhase::Began));
    app.send(Message::TabOver(main_id, 2));
    app.send(Message::DragTab(main_id, 0, DragPhase::Ended));
    assert_eq!(
        tab_titles(&app, main_id),
        ["second.txt", "first.txt", "third.txt"]
    );
    let ids_after: Vec<_> = app.with(|state| {
        state
            .window(main_id)
            .unwrap()
            .tabs
            .iter()
            .map(|doc| doc.id)
            .collect()
    });
    assert_eq!(ids_after, vec![ids_before[1], ids_before[0], ids_before[2]]);
    assert!(!app.with(ChordApp::has_active_tab_drag));
}

#[test]
fn tab_drag_detaches_to_independent_window_reattaches_and_rolls_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch_app();
    open_named_files(&mut app, dir.path(), &["alpha.txt", "beta.txt"]);
    let main_id = app.with(|state| state.main_window().id);
    app.send(Message::SelectTab(main_id, 0));
    assert_eq!(app.window_count(), 1);

    app.send(Message::DragTab(main_id, 1, DragPhase::Began));
    app.send(Message::DetachTab);
    app.send(Message::DetachTab);
    assert_eq!(app.window_count(), 2);
    let detached_id = app.with(|state| state.windows_list()[1].id);
    assert_eq!(tab_titles(&app, main_id), ["alpha.txt"]);
    assert_eq!(tab_titles(&app, detached_id), ["beta.txt"]);

    app.send(Message::TabOver(main_id, 0));
    assert_eq!(app.window_count(), 1);
    assert_eq!(tab_titles(&app, main_id), ["beta.txt", "alpha.txt"]);

    app.send(Message::DetachTab);
    assert_eq!(app.window_count(), 2);
    app.send(Message::DragTab(main_id, 1, DragPhase::Refused));
    assert_eq!(app.window_count(), 1);
    assert_eq!(tab_titles(&app, main_id), ["alpha.txt", "beta.txt"]);
    assert_eq!(
        app.with(|state| state.window(main_id).unwrap().active_tab),
        0
    );
    assert!(!app.with(ChordApp::has_active_tab_drag));

    app.send(Message::DragTab(main_id, 1, DragPhase::Began));
    app.send(Message::DetachTab);
    app.send(Message::DragTab(main_id, 1, DragPhase::Ended));
    assert_eq!(app.window_count(), 2);
    assert!(!app.with(ChordApp::has_active_tab_drag));
}

#[test]
fn cross_window_tab_transfer_handles_single_tab_windows_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch_app();
    open_named_files(&mut app, dir.path(), &["one.txt", "two.txt"]);
    let main_id = app.with(|state| state.main_window().id);

    app.send(Message::NewWindow);
    assert_eq!(app.window_count(), 2);
    let second_id = app.with(|state| state.windows_list()[1].id);
    assert_eq!(
        app.with(|state| state.window(second_id).unwrap().tabs.len()),
        1
    );
    let untitled_labels = |driver: &AppDriver<ChordApp>| {
        driver
            .texts()
            .iter()
            .filter(|label| label.as_str() == "Untitled Document")
            .count()
    };
    assert_eq!(untitled_labels(&app), 1);

    // Refusing a drag that temporarily emptied a single-tab secondary window restores its live surface.
    app.send(Message::DragTab(second_id, 0, DragPhase::Began));
    app.send(Message::TabOver(main_id, 0));
    assert_eq!(app.window_count(), 1);
    app.send(Message::DragTab(second_id, 0, DragPhase::Refused));
    assert_eq!(app.window_count(), 2);
    assert_eq!(tab_titles(&app, second_id), ["Untitled Document"]);
    assert_eq!(untitled_labels(&app), 1);

    // Single-tab windows expose their tab bar while another window's tab drag is active.
    app.send(Message::DragTab(main_id, 0, DragPhase::Began));
    assert!(app.with(ChordApp::has_active_tab_drag));
    assert_eq!(untitled_labels(&app), 2);
    app.send(Message::TabOver(second_id, 1));
    app.send(Message::DragTab(main_id, 0, DragPhase::Ended));

    assert_eq!(tab_titles(&app, main_id), ["two.txt"]);
    assert_eq!(
        tab_titles(&app, second_id),
        ["Untitled Document", "one.txt"]
    );
    assert_eq!(
        app.with(|state| state.window(second_id).unwrap().active_tab),
        1
    );

    // Dragging the only tab of a window does not detach into an empty window, and
    // dropping it into another window closes the emptied source window cleanly.
    app.send(Message::DragTab(main_id, 0, DragPhase::Began));
    app.send(Message::DetachTab);
    assert_eq!(app.window_count(), 2);
    assert_eq!(tab_titles(&app, main_id), ["two.txt"]);

    app.send(Message::TabOver(second_id, 0));
    assert_eq!(app.window_count(), 1);
    assert!(app.with(|state| state.window(main_id).is_none()));
    assert_eq!(
        tab_titles(&app, second_id),
        ["two.txt", "Untitled Document", "one.txt"]
    );

    // Refusal rolls back even when the single-tab source window was temporarily closed.
    app.send(Message::DragTab(main_id, 0, DragPhase::Refused));
    assert_eq!(app.window_count(), 2);
    assert_eq!(tab_titles(&app, main_id), ["two.txt"]);
    assert_eq!(
        tab_titles(&app, second_id),
        ["Untitled Document", "one.txt"]
    );

    app.send(Message::DragTab(main_id, 0, DragPhase::Began));
    app.send(Message::TabOver(second_id, 0));
    app.send(Message::DragTab(main_id, 0, DragPhase::Ended));
    assert_eq!(app.window_count(), 1);
    assert!(app.with(|state| state.window(main_id).is_none()));
    assert_eq!(
        tab_titles(&app, second_id),
        ["two.txt", "Untitled Document", "one.txt"]
    );
}

#[test]
fn closing_main_window_keeps_secondary_window_open_and_preserves_active_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch_app();
    open_named_files(
        &mut app,
        dir.path(),
        &["first.txt", "second.txt", "third.txt"],
    );
    let main_id = app.with(|state| state.main_window().id);
    assert_eq!(
        app.with(|state| state.window(main_id).unwrap().active_tab),
        2
    );

    // Closing a non-active earlier tab keeps the active document selected.
    app.send(Message::RequestCloseTab(main_id, 0));
    assert_eq!(tab_titles(&app, main_id), ["second.txt", "third.txt"]);
    assert_eq!(
        app.with(|state| {
            state
                .window(main_id)
                .unwrap()
                .active_document()
                .unwrap()
                .title()
                .to_owned()
        }),
        "third.txt"
    );

    app.send(Message::MoveTabToNewWindow(main_id, 0));
    assert_eq!(app.window_count(), 2);
    let win2 = app.with(|state| state.windows_list()[1].id);
    assert_eq!(tab_titles(&app, win2), ["second.txt"]);

    app.with(|state| {
        state
            .window(win2)
            .unwrap()
            .active_document()
            .unwrap()
            .handle
            .insert("edited ");
    });
    let win2_doc = app.with(|state| state.window(win2).unwrap().active_document().unwrap().id);
    app.send(Message::BufferChanged(win2, win2_doc));
    assert!(app.shows("• second.txt"));

    app.send(Message::RequestCloseWindow(main_id));
    assert!(!app.closed());
    assert_eq!(app.window_count(), 1);
    assert!(app.with(|state| state.window(main_id).is_none() && state.window(win2).is_some()));

    // Opening a file:// URI target while the main window is closed routes to the remaining window.
    let fourth = dir.path().join("fourth.txt");
    fs::write(&fourth, "opened later\n").unwrap();
    let uri = format!("file://{}", fourth.display());
    app.send(Message::OpenTargets(vec![OpenTarget::Uri(uri)]));
    assert_eq!(tab_titles(&app, win2), ["second.txt", "fourth.txt"]);

    app.send(Message::RequestCloseWindow(win2));
    assert!(app.shows("Save Changes?"));
    app.press("Discard");
    assert!(app.closed());
}

#[test]
fn file_drag_drop_opens_files_and_toggles_concentric_drop_halo() {
    let dir = tempfile::tempdir().unwrap();
    let dropped = dir.path().join("dropped note.txt");
    fs::write(&dropped, "dropped content").unwrap();
    let uri = format!("file://{}", dropped.to_string_lossy().replace(' ', "%20"));

    let mut app = launch_app();
    let main_id = app.with(|state| state.main_window().id);

    app.send(Message::FileDropHover(main_id, true));
    assert!(app.with(|state| state.window(main_id).unwrap().drop_hover));

    let mut maximized = WindowState::default();
    maximized.maximized = true;
    app.set_window_state(maximized);
    assert!(app.with(|state| state.window(main_id).unwrap().drop_hover));

    let mut fullscreen = WindowState::default();
    fullscreen.fullscreen = true;
    app.set_window_state(fullscreen);
    assert!(app.with(|state| state.window(main_id).unwrap().drop_hover));

    app.send(Message::FileDropHover(main_id, false));
    assert!(!app.with(|state| state.window(main_id).unwrap().drop_hover));

    app.drop_files("Document Editor", &[&uri]);
    assert!(!app.with(|state| state.window(main_id).unwrap().drop_hover));
    assert_eq!(tab_titles(&app, main_id), ["dropped note.txt"]);
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().handle.text()),
        "dropped content"
    );
}

#[test]
fn large_file_search_windows_highlights_debounces_edits_and_skips_noop_updates() {
    let mut text = String::new();
    for idx in 0..2_500 {
        let _ = writeln!(text, "let token_{idx} = token + {idx};");
    }
    let dir = tempfile::tempdir().unwrap();
    let big_path = dir.path().join("big.rs");
    fs::write(&big_path, &text).unwrap();

    let mut app = launch_app();
    app.send(Message::OpenTargets(vec![OpenTarget::Path(big_path)]));
    let main_id = app.with(|state| state.main_window().id);
    let doc_id = app.with(|state| state.main_window().active_document().unwrap().id);

    app.shortcut("<Control>f");
    app.type_into("Find", "token");
    app.run_until("debounced search results", |driver| {
        driver.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .search_debounce_timer
                .is_none()
        })
    });
    app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        assert_eq!(doc.search.matches.len(), 5_000);
        assert!(doc.uses_windowed_highlights());
        let (visible_slice, active) = doc.visible_search_highlights();
        assert_ne!(visible_slice, Vec::new());
        assert!(visible_slice.len() < HIGHLIGHT_WINDOW_THRESHOLD * 2);
        assert!(active.is_some());
    });

    // Editing a >2000-line file with Find open debounces search recomputation.
    let version_before = app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .search
            .buffer_version
    });
    app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        doc.handle.set_cursor(0, 0);
        doc.handle.insert("token ");
    });
    app.send(Message::BufferChanged(main_id, doc_id));
    let version_immediately = app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .search
            .buffer_version
    });
    assert_eq!(version_immediately, version_before);
    app.run_until("debounced search refresh", |app| {
        app.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .search
                .matches
                .len()
                == 5_001
        })
    });

    // Pasting a multi-line shebang into an untitled tab detects syntax even when cursor moves off line 0.
    app.shortcut("<Control>t");
    let untitled_id = app.with(|state| state.main_window().active_document().unwrap().id);
    app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .handle
            .insert("#!/usr/bin/env bash\necho ok\n");
    });
    app.send(Message::BufferChanged(main_id, untitled_id));
    assert!(app.with(|state| {
        let name = state
            .main_window()
            .active_document()
            .unwrap()
            .highlighter
            .syntax_name();
        name.contains("Bourne Again Shell") || name.contains("Bash")
    }));

    // Verify no-op messages return false from update_changed to avoid redundant body rebuilds.
    let sender = app.sender();
    let mut probe = ChordApp::new(sender, Config::default(), false);
    assert!(!probe.update_changed(Message::DragTab(WindowId(1), 0, DragPhase::Moved)));
    assert!(!probe.update_changed(Message::FileDropHover(WindowId(1), false)));
    assert!(probe.update_changed(Message::FileDropHover(WindowId(1), true)));
    assert!(!probe.update_changed(Message::FileDropHover(WindowId(1), true)));
    assert!(!probe.update_changed(Message::SelectTab(WindowId(1), 0)));
    assert!(!probe.update_changed(Message::PollDiskChanges));
    assert!(!probe.update_changed(Message::DiskChangesChecked(Vec::new())));
    assert!(!probe.update_changed(Message::WindowGeometryChanged(
        WindowId(1),
        WindowGeometry::new(900.0, 640.0),
    )));
}

#[test]
fn quit_with_multiple_unsaved_windows_closes_discarded_window_without_clearing_dirty_state() {
    let mut app = launch_app();
    let win1 = app.with(|state| state.main_window().id);
    app.type_into("Document Editor", "unsaved one");

    app.send(Message::NewWindow);
    let win2 = app.with(|state| state.windows_list()[1].id);
    app.with(|state| {
        state
            .window(win2)
            .unwrap()
            .active_document()
            .unwrap()
            .handle
            .insert("unsaved two");
    });

    app.send(Message::RequestQuit);
    assert!(app.shows("Save Changes?"));
    assert!(app.with(|state| state.window(win1).unwrap().pending_close.is_some()));

    app.send(Message::DiscardPendingClose(win1));
    assert!(app.with(|state| state.window(win1).is_none()));
    assert!(app.with(|state| state.window(win2).unwrap().pending_close.is_some()));

    app.send(Message::CancelPendingClose(win2));
    assert!(!app.closed());
    assert_eq!(app.window_count(), 1);
    assert!(app.with(|state| {
        state
            .window(win2)
            .unwrap()
            .active_document()
            .unwrap()
            .is_modified()
    }));
}

#[test]
fn find_next_after_closing_search_and_editing_refreshes_stale_matches() {
    let mut app = launch_app();
    app.type_into("Document Editor", "alpha one\nalpha two\n");

    app.shortcut("<Control>f");
    app.type_into("Find", "alpha");
    assert!(app.shows("1 of 2"));

    app.send(Message::CloseSearch(WindowId(1)));
    let doc_id = app.with(|state| state.main_window().active_document().unwrap().id);
    app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        doc.handle
            .replace_range(CodePos::new(0, 0), CodePos::new(0, 5), "zzzzzzzzzz");
        doc.handle.set_cursor(0, 0);
    });
    app.send(Message::BufferChanged(WindowId(1), doc_id));

    app.shortcut("<Control>g");
    assert_eq!(
        app.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .handle
                .selected_text()
        })
        .as_deref(),
        Some("alpha")
    );
    assert_eq!(
        app.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .handle
                .cursor_line_col()
        }),
        (2, 6)
    );
}

#[test]
fn undo_after_replace_and_cursor_return_after_goto_trigger_rebuilds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("track.txt");
    fs::write(&path, "alpha\nbeta\ngamma\n").unwrap();

    let app = launch_app();
    let mut probe = ChordApp::new(app.sender(), Config::default(), false);
    assert!(probe.update_changed(Message::OpenTargets(vec![OpenTarget::Path(path)])));
    let win_id = probe.main_window().id;
    let doc_id = probe.main_window().active_document().unwrap().id;

    assert!(probe.update_changed(Message::ShowFind(win_id, true)));
    assert!(probe.update_changed(Message::SearchQueryChanged(win_id, "alpha".to_owned())));
    assert!(probe.update_changed(Message::ReplaceTextChanged(win_id, "omega".to_owned())));
    assert!(probe.update_changed(Message::ReplaceAll(win_id)));
    assert!(probe.main_window().active_document().unwrap().is_modified());

    assert!(probe.update_changed(Message::CloseSearch(win_id)));
    assert!(probe.main_window().active_document().unwrap().handle.undo());
    assert!(
        probe.update_changed(Message::BufferChanged(win_id, doc_id)),
        "undoing back to saved state after Replace All must trigger UI rebuild"
    );

    assert!(probe.update_changed(Message::ShowGoToLine(win_id)));
    assert!(probe.update_changed(Message::GoToLineInput(win_id, "3:1".to_owned())));
    assert!(probe.update_changed(Message::GoToLineConfirm(win_id)));
    assert_eq!(
        probe
            .main_window()
            .active_document()
            .unwrap()
            .handle
            .cursor_line_col(),
        (3, 1)
    );

    probe
        .main_window()
        .active_document()
        .unwrap()
        .handle
        .set_cursor(0, 0);
    assert!(
        probe.update_changed(Message::CursorMoved(win_id, doc_id)),
        "returning cursor to (1, 1) after Go to Line must trigger UI rebuild"
    );
}

#[test]
fn normalize_path_deduplicates_bare_relative_nonexistent_filename() {
    let cwd = fs::canonicalize(".").unwrap();
    let bare = std::path::PathBuf::from("chord-bare-relative-nonexistent.txt");
    let full = cwd.join(&bare);

    let mut app = launch_app();
    app.send(Message::OpenTargets(vec![OpenTarget::Path(bare)]));
    app.send(Message::OpenTargets(vec![OpenTarget::Path(full)]));
    assert_eq!(app.with(|state| state.main_window().tabs.len()), 1);
}

#[test]
fn toolbar_find_button_toggles_search_and_reports_active_state() {
    use meridian_toolkit::{CheckState, Role};

    let mut app = launch_app();
    assert_eq!(app.check_state("Find"), Some(CheckState::Unchecked));
    assert!(app.drawn_background_of_key(("find-toggle", 1u64)).is_none());

    app.press_as(Role::Button, "Find");
    assert!(app.with(|state| state.main_window().active_document().unwrap().search.open));
    assert!(app.drawn_background_of_key(("find-toggle", 1u64)).is_some());

    app.press_as(Role::Button, "Find");
    assert!(!app.with(|state| state.main_window().active_document().unwrap().search.open));
    assert_eq!(app.check_state("Find"), Some(CheckState::Unchecked));
    assert!(app.drawn_background_of_key(("find-toggle", 1u64)).is_none());
}

fn active_handle(app: &AppDriver<ChordApp>) -> CodeEditorHandle {
    app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .handle
            .clone()
    })
}

#[test]
fn long_line_wraps_by_default_maps_clicks_and_reflows_on_resize() {
    let mut app = AppDriver::with_size(420.0, 260.0, |sender| {
        ChordApp::new(sender, Config::default(), false).with_test_fonts(test_fonts())
    });
    assert!(app.with(|state| state.config().word_wrap));
    let handle = active_handle(&app);
    handle.load_text(&"alpha beta gamma delta epsilon zeta eta theta ".repeat(35));
    app.resize(420.0, 260.0);

    app.scroll(80.0);
    let scrolled = handle.scroll_offset();
    assert!(scrolled.0.abs() < f32::EPSILON);
    assert!(
        scrolled.1 > 40.0,
        "long single line must wrap and scroll vertically by default, got {scrolled:?}"
    );

    app.scroll(-200.0);
    app.click_at(120.0, 72.0);
    let (line_top, col_top) = handle.cursor_line_col();
    app.click_at(120.0, 132.0);
    let (line_lower, col_lower) = handle.cursor_line_col();
    assert_eq!((line_top, line_lower), (1, 1));
    assert!(col_lower > col_top + 15);

    app.drag_pointer((100.0, 72.0), (180.0, 132.0));
    let selected = handle.selected_text().expect("multi-row wrapped selection");
    assert!(selected.len() > 20 && !selected.contains('\n'));

    app.send(Message::ToggleLineNumbers);
    app.scroll(60.0);
    app.resize(1600.0, 700.0);
    assert!(handle.scroll_offset().1.abs() < f32::EPSILON);

    app.resize(420.0, 260.0);
    app.send(Message::ToggleWordWrap);
    handle.set_scroll_offset(120.0, 0.0);
    app.resize(420.0, 260.0);
    assert!(handle.scroll_offset().0 > 50.0);
}

fn active_highlights(app: &AppDriver<ChordApp>) -> (Vec<CodeMatch>, Option<usize>) {
    app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .visible_search_highlights()
    })
}

#[test]
fn search_highlight_window_tracks_scrolled_viewport_and_reflow() {
    let mut text = String::new();
    for idx in 0..2_500 {
        let _ = writeln!(text, "let token_{idx} = token + {idx};");
    }
    let mut app = launch_app();
    let handle = active_handle(&app);
    handle.load_text(&text);
    app.resize(960.0, 480.0);

    app.shortcut("<Control>f");
    app.type_into("Find", "token");
    app.run_until("debounced search results", |driver| {
        driver.with(|state| {
            state
                .main_window()
                .active_document()
                .unwrap()
                .search_debounce_timer
                .is_none()
        })
    });
    app.scroll(22_000.0);

    let visible = handle.visible_line_range();
    assert!(visible.start > 800);
    assert_eq!(
        app.with(|s| s
            .main_window()
            .active_document()
            .unwrap()
            .search
            .active_match),
        Some(0)
    );
    let (slice, active) = active_highlights(&app);
    assert!(slice.iter().any(|m| m.start.line == visible.start));
    assert!(slice.iter().any(|m| m.start.line + 1 == visible.end));
    assert_eq!(active, None);

    let win_id = app.with(|state| state.main_window().id);
    app.send(Message::ToggleSearchCase(win_id));
    let (slice, _) = active_highlights(&app);
    assert!(slice.iter().any(|m| m.start.line == visible.start));

    app.send(Message::FindNext(win_id));
    assert!(handle.visible_line_range().contains(&0));
    let (slice, active) = active_highlights(&app);
    assert!(active.is_some());
    assert!(slice.iter().any(|m| m.start.line == 0));

    app.scroll(22_000.0);
    app.send(Message::ZoomOut);
    let after_zoom = handle.visible_line_range();
    let (slice, _) = active_highlights(&app);
    assert!(slice.iter().any(|m| m.start.line == after_zoom.start));
}

#[test]
fn editor_scrolls_under_floating_toolbar_and_suppresses_band_when_pinned_open() {
    let mut text = String::new();
    for idx in 1..=80 {
        let _ = writeln!(text, "line {idx}");
    }
    let mut app = launch_app();
    let handle = active_handle(&app);
    handle.load_text(&text);
    app.resize(800.0, 400.0);

    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_none(),
        "unscrolled editor must not mount scrolled-header-band"
    );

    app.scroll(120.0);
    assert!(handle.scroll_offset().1 > 0.5);
    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_some(),
        "scrolled editor under_toolbar must mount frosted scrolled-header-band"
    );

    app.shortcut("<Control>f");
    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_none(),
        "opening pinned search bar must suppress toolbar scrolled-header-band"
    );
    app.send(Message::CloseSearch(app.with(|s| s.main_window().id)));
    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_some(),
        "closing pinned search bar must restore toolbar scrolled-header-band while scrolled"
    );

    // Opening a second tab pins the tab bar and suppresses scrolled-header-band.
    let win_id = app.with(|s| s.main_window().id);
    app.send(Message::NewTab(win_id));
    app.send(Message::SelectTab(win_id, 0));
    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_none(),
        "pinned tab bar must suppress toolbar scrolled-header-band"
    );

    // Narrow layout still applies live bottom clearance cleanly alongside under_toolbar.
    app.resize(420.0, 500.0);
    assert!(
        app.drawn_background_of_key("scrolled-header-band")
            .is_none()
    );
}

#[test]
fn disk_poll_pauses_while_suspended_and_resumes_when_unsuspended() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("watched.txt");
    fs::write(&path, "version one").unwrap();

    let mut app = AppDriver::with_size(960.0, 640.0, |sender| {
        ChordApp::new(sender, Config::default(), false)
            .with_test_fonts(test_fonts())
            .with_disk_poll_interval(Duration::from_millis(30))
    });
    app.send(Message::OpenTargets(vec![OpenTarget::Path(path.clone())]));

    let mut suspended = WindowState::default();
    suspended.suspended = true;
    app.set_window_state(suspended);

    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "version two!").unwrap();

    let deadline = Instant::now() + Duration::from_millis(180);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(15));
        app.settle();
    }
    assert!(
        !app.shows("The file changed on disk"),
        "disk poll timer must not fire while suspended"
    );

    app.set_window_state(WindowState::default());
    app.run_until("disk poll after resume", |app| {
        app.shows("The file changed on disk")
    });

    app.press("Reload");
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().handle.text()),
        "version two!"
    );

    thread::sleep(Duration::from_millis(20));
    fs::write(&path, "version three").unwrap();
    app.run_until("periodic disk poll after resume", |app| {
        app.shows("The file changed on disk")
    });
}

#[test]
fn fresh_window_gutter_starts_below_floating_toolbar_pills() {
    let mut app = launch_app();
    let doc_id = app.with(|state| state.main_window().active_document().unwrap().id);
    let toolbar_bottom =
        meridian_toolkit::toolbar_height(meridian_toolkit::style::Choices::default().corner_scale);

    let (fill, rule) = app
        .drawn_code_editor_gutter_of_key(("editor", doc_id.0))
        .expect("fresh window line-number gutter drawn");
    assert!(fill.width > 0.0 && fill.height > 0.0);
    assert!(
        fill.y >= toolbar_bottom - 0.5,
        "fresh window gutter fill {fill:?} overlaps floating toolbar ending at {toolbar_bottom}"
    );
    assert!(
        rule.y >= toolbar_bottom - 0.5,
        "fresh window gutter rule {rule:?} overlaps floating toolbar ending at {toolbar_bottom}"
    );

    let mut text = String::new();
    for idx in 1..=80 {
        let _ = writeln!(text, "line {idx}");
    }
    let handle = active_handle(&app);
    handle.load_text(&text);
    app.resize(800.0, 400.0);

    let (loaded_fill, loaded_rule) = app
        .drawn_code_editor_gutter_of_key(("editor", doc_id.0))
        .expect("unscrolled document gutter drawn");
    assert!(
        loaded_fill.y >= toolbar_bottom - 0.5 && loaded_rule.y >= toolbar_bottom - 0.5,
        "unscrolled gutter ({loaded_fill:?}, {loaded_rule:?}) overlaps floating toolbar ({toolbar_bottom})"
    );

    let text_click_x = loaded_fill.x + loaded_fill.width + 12.0;
    app.click_at(text_click_x, toolbar_bottom + 60.0);
    assert!(handle.cursor_line_col().0 > 1);
    app.click_at(text_click_x, toolbar_bottom + 12.0);
    assert_eq!(handle.cursor_line_col().0, 1);

    app.scroll(120.0);
    assert!(handle.scroll_offset().1 >= toolbar_bottom);
    let (scrolled_fill, scrolled_rule) = app
        .drawn_code_editor_gutter_of_key(("editor", doc_id.0))
        .expect("scrolled document gutter drawn");
    assert!(
        scrolled_fill.y <= 0.5 && scrolled_rule.y <= 0.5,
        "scrolled gutter ({scrolled_fill:?}, {scrolled_rule:?}) must extend behind scrolled toolbar band"
    );

    app.scroll(-10_000.0);
    let (restored_fill, restored_rule) = app
        .drawn_code_editor_gutter_of_key(("editor", doc_id.0))
        .expect("restored top gutter drawn");
    assert!(
        restored_fill.y >= toolbar_bottom - 0.5 && restored_rule.y >= toolbar_bottom - 0.5,
        "gutter must clear floating toolbar again at scroll_y == 0: ({restored_fill:?}, {restored_rule:?})"
    );

    let win_id = app.with(|state| state.main_window().id);
    app.send(Message::NewTab(win_id));
    let tab2_id = app.with(|state| state.main_window().active_document().unwrap().id);
    let (pinned_fill, _) = app
        .drawn_code_editor_gutter_of_key(("editor", tab2_id.0))
        .expect("pinned-header tab gutter drawn");
    assert!(
        pinned_fill.y > toolbar_bottom + 8.0,
        "gutter with pinned tab bar must start below tab bar, got {pinned_fill:?}"
    );
}

#[test]
fn go_to_line_shows_inline_error_on_invalid_input() {
    let mut app = launch_app();
    app.type_into("Document Editor", "one\ntwo\nthree");
    app.shortcut("<Control>l");
    assert!(app.shows("Go to Line"));
    assert!(!app.shows("Enter a positive line number, or line:column."));

    app.type_into("Line or line:column", "abc");
    assert!(
        app.shows("Enter a positive line number, or line:column."),
        "invalid go-to-line input must show inline error"
    );

    app.type_into("Line or line:column", "0");
    assert!(
        app.shows("Enter a positive line number, or line:column."),
        "zero line must show inline error"
    );

    app.type_into("Line or line:column", "2:1");
    assert!(!app.shows("Enter a positive line number, or line:column."));
}

#[test]
fn find_entry_return_and_shift_return_step_matches() {
    let mut app = launch_app();
    app.type_into("Document Editor", "alpha beta alpha gamma alpha");
    app.shortcut("<Control>f");
    app.type_into("Find", "alpha");
    assert!(app.shows("1 of 3"));

    app.shortcut("Return");
    assert!(app.shows("2 of 3"));

    app.shortcut("<Shift>Return");
    assert!(
        app.shows("1 of 3"),
        "Shift+Return in Find must step to previous match"
    );

    app.shortcut("<Shift>Return");
    assert!(
        app.shows("3 of 3"),
        "Shift+Return from first match must wrap to last match"
    );
}

#[test]
fn large_document_find_query_debounces_and_clears_immediately_when_empty() {
    let mut text = String::new();
    for idx in 0..2_200 {
        let _ = writeln!(text, "line {idx} needle_{}", idx % 10);
    }
    let mut app = launch_app();
    let handle = active_handle(&app);
    handle.load_text(&text);

    app.shortcut("<Control>f");
    let win_id = app.with(|state| state.main_window().id);
    let doc_id = app.with(|state| state.main_window().active_document().unwrap().id);
    let version = app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .handle
            .version()
    });

    app.send(Message::SearchQueryChanged(win_id, "needle_5".to_owned()));
    assert!(
        app.with(|state| {
            let doc = state.main_window().active_document().unwrap();
            doc.search_debounce_timer.is_some() && doc.search.matches.is_empty()
        }),
        "large-document search query should arm debounce timer before scanning"
    );

    app.send(Message::SearchDebounceFired(win_id, doc_id, version, true));
    assert!(app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        doc.search_debounce_timer.is_none()
            && doc.search.matches.len() == 220
            && doc.search.active_match == Some(0)
    }));

    app.send(Message::SearchQueryChanged(win_id, String::new()));
    assert!(app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        doc.search_debounce_timer.is_none() && doc.search.matches.is_empty()
    }));
}
