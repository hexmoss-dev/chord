use std::fs;

use meridian_toolkit::testing::AppDriver;

use super::{window::DiskPollResult, *};
use crate::document::DiskNotice;

#[test]
fn window_geometry_burst_coalesces_off_thread_and_flushes_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");

    {
        let mut app = AppDriver::with_size(960.0, 640.0, |sender| {
            ChordApp::new(sender, Config::default(), false)
                .with_config_saver(ConfigSaver::background(config_path.clone()))
        });
        let main_id = app.with(|state| state.main_window().id);
        for step in 0..40_u32 {
            let mut geom = WindowGeometry::default();
            geom.width = 960.0 + step as f32;
            geom.height = 640.0 + step as f32;
            app.send(Message::WindowGeometryChanged(main_id, geom));
        }
    }

    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.window_width, 999);
    assert_eq!(persisted.window_height, 679);
    assert!(!persisted.window_maximized);
}

#[test]
fn stale_disk_poll_after_save_does_not_flag_external_modification() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    fs::write(&path, "v1").unwrap();

    let mut app = AppDriver::with_size(960.0, 640.0, |sender| {
        ChordApp::new(sender, Config::default(), false)
    });
    let main_id = app.with(|state| state.main_window().id);
    app.send(Message::FilesChosen(main_id, Ok(vec![path])));

    let (doc_id, doc_path, old_stamp) = app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        (doc.id, doc.path.clone().unwrap(), doc.disk_stamp.unwrap())
    });

    app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .handle
            .insert(" updated");
    });
    app.send(Message::SaveActive(main_id, false));

    let new_stamp = app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .disk_stamp
            .unwrap()
    });
    assert_ne!(old_stamp, new_stamp);

    app.send(Message::DiskChangesChecked(vec![DiskPollResult {
        win_id: main_id,
        doc_id,
        path: doc_path,
        expected: old_stamp,
        stamp: Some(old_stamp),
    }]));

    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().notice),
        None,
        "stale disk poll from before save must not flag ExternallyModified"
    );
}

#[test]
fn stale_disk_poll_after_reload_is_ignored_and_live_change_still_flags() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reload.txt");
    fs::write(&path, "v1").unwrap();

    let mut app = AppDriver::with_size(960.0, 640.0, |sender| {
        ChordApp::new(sender, Config::default(), false)
    });
    let main_id = app.with(|state| state.main_window().id);
    app.send(Message::FilesChosen(main_id, Ok(vec![path.clone()])));

    let (doc_id, doc_path, old_stamp) = app.with(|state| {
        let doc = state.main_window().active_document().unwrap();
        (doc.id, doc.path.clone().unwrap(), doc.disk_stamp.unwrap())
    });

    fs::write(&path, "v2 externally written").unwrap();
    app.send(Message::ReloadActive(main_id));

    let reloaded_stamp = app.with(|state| {
        state
            .main_window()
            .active_document()
            .unwrap()
            .disk_stamp
            .unwrap()
    });
    assert_ne!(old_stamp, reloaded_stamp);

    app.send(Message::DiskChangesChecked(vec![DiskPollResult {
        win_id: main_id,
        doc_id,
        path: doc_path.clone(),
        expected: old_stamp,
        stamp: Some(old_stamp),
    }]));
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().notice),
        None,
        "stale disk poll from before reload must be ignored"
    );

    app.send(Message::DiskChangesChecked(vec![DiskPollResult {
        win_id: main_id,
        doc_id,
        path: doc_path,
        expected: reloaded_stamp,
        stamp: None,
    }]));
    assert_eq!(
        app.with(|state| state.main_window().active_document().unwrap().notice),
        Some(DiskNotice::DeletedOnDisk)
    );
}
