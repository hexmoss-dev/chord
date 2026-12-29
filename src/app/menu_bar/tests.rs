use std::fs;

use meridian_toolkit::{About, prelude::*, testing::AppDriver};

use crate::{
    app::{ChordApp, message::Message},
    config::Config,
    tr,
};

fn driven_menu_app() -> AppDriver<ChordApp> {
    let about = About::default().name(tr!("window-title"));
    AppDriver::with_about(about, 960.0, 640.0, |sender| {
        ChordApp::new(sender, Config::default(), false)
    })
}

fn find_item(
    driver: &AppDriver<ChordApp>,
    menu_label: &str,
    item_label: &str,
) -> (u32, bool, String, Option<String>, String) {
    let snapshot = driver.app_menu_snapshot().expect("global menu snapshot");
    let menu = snapshot
        .menus
        .iter()
        .find(|m| m.label == menu_label)
        .unwrap_or_else(|| panic!("menu {menu_label:?} missing"));
    let item = menu
        .items
        .iter()
        .find(|i| i.label == item_label)
        .unwrap_or_else(|| panic!("item {item_label:?} missing in {menu_label:?}"));
    (
        item.id,
        item.enabled,
        format!("{:?}", item.toggle),
        item.accelerator.clone(),
        format!("{:?}", item.kind),
    )
}

fn active_text(driver: &AppDriver<ChordApp>) -> String {
    driver.with(|app| app.main_window().active_document().unwrap().handle.text())
}

#[test]
fn snapshot_publishes_app_menu_and_four_top_menus_with_mnemonics() {
    let driver = driven_menu_app();
    let snapshot = driver.app_menu_snapshot().expect("global menu snapshot");

    let headers: Vec<(&str, Option<char>)> = snapshot
        .menus
        .iter()
        .map(|menu| (menu.label.as_str(), menu.mnemonic))
        .collect();
    let expected = [
        (tr!("window-title"), None),
        (tr!("menu-file"), Some('f')),
        (tr!("menu-edit"), Some('e')),
        (tr!("menu-view"), Some('v')),
        (tr!("menu-window"), Some('w')),
    ];
    let expected_refs: Vec<(&str, Option<char>)> = expected
        .iter()
        .map(|(label, mnemonic)| (label.as_str(), *mnemonic))
        .collect();
    assert_eq!(headers, expected_refs);

    let (_, prefs_enabled, _, prefs_accel, _) =
        find_item(&driver, &tr!("window-title"), &tr!("action-preferences"));
    assert!(prefs_enabled);
    assert_eq!(prefs_accel.as_deref(), Some("Ctrl+,"));

    let (_, save_enabled, _, save_accel, _) =
        find_item(&driver, &tr!("menu-file"), &tr!("action-save"));
    assert!(save_enabled);
    assert_eq!(save_accel.as_deref(), Some("Ctrl+S"));
    assert!(!find_item(&driver, &tr!("menu-file"), &tr!("action-reload")).1);
}

#[test]
fn edit_menu_tracks_undo_redo_and_selection_buffer_actions() {
    let mut driver = driven_menu_app();
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-undo")).1);
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-redo")).1);
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-cut")).1);
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-copy")).1);
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("action-paste")).1);
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-select-all")).1);

    driver.type_into("Document Editor", "hello world");
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("action-undo")).1);
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("action-select-all")).1);

    let select_all_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-select-all")).0;
    assert!(driver.activate_global_menu_item(select_all_id));
    let copy_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-copy")).0;
    assert!(driver.activate_global_menu_item(copy_id));

    let cut_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-cut")).0;
    assert!(driver.activate_global_menu_item(cut_id));
    assert_eq!(active_text(&driver), "");
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("action-cut")).1);

    let undo_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-undo")).0;
    assert!(driver.activate_global_menu_item(undo_id));
    assert_eq!(active_text(&driver), "hello world");
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("action-redo")).1);

    let redo_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-redo")).0;
    assert!(driver.activate_global_menu_item(redo_id));
    assert_eq!(active_text(&driver), "");
}

#[test]
fn paste_strips_control_characters_and_rejects_stale_tab() {
    let mut driver = driven_menu_app();
    let (win_id, first_doc_id) = driver.with(|app| {
        (
            app.main_window().id,
            app.main_window().active_document().unwrap().id,
        )
    });

    driver.send(Message::PasteText(win_id, first_doc_id, None));
    driver.send(Message::PasteText(
        win_id,
        first_doc_id,
        Some("\x00\x07\x1b".to_owned()),
    ));
    assert_eq!(active_text(&driver), "");

    driver.send(Message::PasteText(
        win_id,
        first_doc_id,
        Some("a\x00b\tc\x1bd\ne".to_owned()),
    ));
    assert_eq!(active_text(&driver), "ab\tcd\ne");

    // Empty cleaned paste clears an active selection matching CodeEditor behavior.
    let select_all_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-select-all")).0;
    assert!(driver.activate_global_menu_item(select_all_id));
    driver.send(Message::PasteText(
        win_id,
        first_doc_id,
        Some("\x00\x07".to_owned()),
    ));
    assert_eq!(active_text(&driver), "");

    // Switching tabs before async clipboard delivery drops the stale paste.
    driver.send(Message::NewTab(win_id));
    driver.send(Message::PasteText(
        win_id,
        first_doc_id,
        Some("late paste".to_owned()),
    ));
    assert_eq!(active_text(&driver), "");
    assert_eq!(
        driver.with(|app| app.main_window().tabs[0].handle.text()),
        ""
    );
}

#[test]
fn edit_menu_search_goto_and_modal_suppression() {
    let mut driver = driven_menu_app();
    assert!(!find_item(&driver, &tr!("menu-edit"), &tr!("shortcut-find-next")).1);

    driver.type_into("Document Editor", "hello world");
    let find_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-find")).0;
    assert!(driver.activate_global_menu_item(find_id));
    driver.type_into("Find", "world");
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("shortcut-find-next")).1);
    assert!(find_item(&driver, &tr!("menu-edit"), &tr!("shortcut-find-previous")).1);

    let goto_id = find_item(&driver, &tr!("menu-edit"), &tr!("action-go-to-line")).0;
    assert!(driver.activate_global_menu_item(goto_id));
    assert!(driver.with(|app| app.main_window().go_to_line.is_some()));

    let new_doc_id = find_item(&driver, &tr!("menu-file"), &tr!("action-new-document")).0;
    assert!(!driver.activate_global_menu_item(new_doc_id));
    assert_eq!(driver.with(|app| app.main_window().tabs.len()), 1);
}

#[test]
fn file_and_view_menus_drive_reload_toggles_zoom_and_indentation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.txt");
    fs::write(&path, "original").unwrap();

    let mut driver = driven_menu_app();
    driver.send(Message::OpenTargets(vec![OpenTarget::Path(path.clone())]));
    assert!(find_item(&driver, &tr!("menu-file"), &tr!("action-reload")).1);

    fs::write(&path, "updated on disk").unwrap();
    let reload_id = find_item(&driver, &tr!("menu-file"), &tr!("action-reload")).0;
    assert!(driver.activate_global_menu_item(reload_id));
    assert_eq!(active_text(&driver), "updated on disk");

    assert_eq!(
        find_item(&driver, &tr!("menu-view"), &tr!("action-wrap-text")).2,
        "Checkbox(true)"
    );
    let wrap_id = find_item(&driver, &tr!("menu-view"), &tr!("action-wrap-text")).0;
    assert!(driver.activate_global_menu_item(wrap_id));
    assert!(!driver.with(|app| app.config().word_wrap));
    assert_eq!(
        find_item(&driver, &tr!("menu-view"), &tr!("action-wrap-text")).2,
        "Checkbox(false)"
    );

    assert!(!find_item(&driver, &tr!("menu-view"), &tr!("shortcut-zoom-reset")).1);
    let zoom_in_id = find_item(&driver, &tr!("menu-view"), &tr!("shortcut-zoom-in")).0;
    assert!(driver.activate_global_menu_item(zoom_in_id));
    assert!(driver.with(ChordApp::zoom) > 1.05);
    assert!(find_item(&driver, &tr!("menu-view"), &tr!("shortcut-zoom-reset")).1);

    let zoom_reset_id = find_item(&driver, &tr!("menu-view"), &tr!("shortcut-zoom-reset")).0;
    assert!(driver.activate_global_menu_item(zoom_reset_id));
    assert!((driver.with(ChordApp::zoom) - 1.0).abs() < 0.001);

    let (_, indent_enabled, _, _, indent_kind) = find_item(
        &driver,
        &tr!("menu-view"),
        &tr!("prefs-section-indentation"),
    );
    assert!(indent_enabled);
    assert!(indent_kind.contains("Radio(true)"));

    driver.press("Window Menu");
    driver.press(&tr!("menu-view"));
    driver.press(&tr!("prefs-section-indentation"));
    driver.press("2");
    assert_eq!(driver.with(|app| app.config().tab_width), 2);
}

#[test]
fn window_menu_enables_tab_actions_with_multiple_tabs() {
    let mut driver = driven_menu_app();
    assert!(!find_item(&driver, &tr!("menu-window"), &tr!("shortcut-next-tab")).1);
    assert!(
        !find_item(
            &driver,
            &tr!("menu-window"),
            &tr!("action-move-to-new-window")
        )
        .1
    );

    let new_tab_id = find_item(&driver, &tr!("menu-file"), &tr!("action-new-document")).0;
    assert!(driver.activate_global_menu_item(new_tab_id));
    assert_eq!(driver.with(|app| app.main_window().tabs.len()), 2);
    assert!(find_item(&driver, &tr!("menu-window"), &tr!("shortcut-next-tab")).1);
    assert!(
        find_item(
            &driver,
            &tr!("menu-window"),
            &tr!("action-move-to-new-window")
        )
        .1
    );

    let prev_tab_id = find_item(&driver, &tr!("menu-window"), &tr!("shortcut-previous-tab")).0;
    assert!(driver.activate_global_menu_item(prev_tab_id));
    assert_eq!(driver.with(|app| app.main_window().active_tab), 0);
}

#[test]
fn fallback_window_menu_keeps_compact_quick_actions_and_folds_top_menus() {
    let mut driver = driven_menu_app();

    let before = driver.texts();
    driver.press("Window Menu");
    let after = driver.texts();
    for expected in [
        tr!("action-go-to-line"),
        tr!("action-wrap-text"),
        tr!("action-show-line-numbers"),
        tr!("menu-file"),
        tr!("menu-edit"),
        tr!("menu-view"),
        tr!("menu-window"),
        tr!("action-preferences"),
    ] {
        let added = after
            .iter()
            .filter(|text| text.as_str() == expected.as_str())
            .count()
            - before
                .iter()
                .filter(|text| text.as_str() == expected.as_str())
                .count();
        assert_eq!(
            added, 1,
            "expected exactly one {expected:?} entry in fallback window menu"
        );
    }
    assert!(!driver.shows(&tr!("action-new-window")));
    assert!(!driver.shows(&tr!("action-save-as")));

    driver.press(&tr!("action-preferences"));
    assert!(driver.shows(&tr!("prefs-title")));
    driver.send(Message::ClosePreferences);

    driver.set_global_menu_active(true);
    driver.press("Window Menu");
    assert!(driver.shows(&tr!("action-wrap-text")));
    assert!(!driver.shows(&tr!("menu-file")));
    assert!(!driver.shows(&tr!("action-preferences")));
}
