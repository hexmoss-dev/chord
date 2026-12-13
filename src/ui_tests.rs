//! Headless `AppDriver` UI integration tests covering multi-tab editing,
//! syntax highlighting, find and replace, go-to-line, zoom, preferences font
//! picker, external disk-change alerts, and single-instance file deduplication.

use std::{fs, thread, time::Duration};

use meridian_toolkit::{SyntaxHighlighter, prelude::*, testing::AppDriver};

use crate::{
    app::{ChordApp, Message},
    config::Config,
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

    app.shortcut("<Control>comma");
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

    app.send(Message::CheckDiskChanges);
    assert!(app.shows("The file changed on disk"));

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
