use std::{
    fs::OpenOptions,
    os::unix::fs::MetadataExt as _,
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use super::*;

#[test]
fn config_round_trips_and_sanitizes_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chord").join("config.toml");

    assert_eq!(Config::load_from(&path).unwrap(), Config::default());

    let custom = Config {
        font_family: Some("JetBrains Mono".to_owned()),
        font_size: 14.0,
        show_line_numbers: false,
        highlight_current_line: false,
        word_wrap: false,
        shade_alternate_lines: false,
        tab_width: 2,
        insert_spaces: false,
        auto_indent: false,
        window_width: 1200,
        window_height: 800,
        window_maximized: true,
    };
    custom.save_to(&path).unwrap();
    let loaded = Config::load_from(&path).unwrap();
    assert_eq!(loaded, custom);
}

#[test]
fn config_sanitizes_out_of_range_and_empty_font_values() {
    let dirty = Config {
        font_family: Some("   ".to_owned()),
        font_size: 200.0,
        tab_width: 0,
        window_width: 100,
        window_height: 50,
        ..Config::default()
    }
    .sanitized();

    assert_eq!(dirty.font_family, None);
    assert!((dirty.font_size - MAX_FONT_SIZE).abs() < f32::EPSILON);
    assert_eq!(dirty.tab_width, MIN_TAB_WIDTH);
    assert_eq!(dirty.window_width, MIN_WINDOW_WIDTH);
    assert_eq!(dirty.window_height, MIN_WINDOW_HEIGHT);
}

#[test]
fn config_reports_parse_error_for_malformed_toml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.toml");
    fs::write(&path, "tab_width = \"not-a-number\"").unwrap();

    let error = Config::load_from(&path).unwrap_err();
    assert!(matches!(error, ConfigError::Parse { .. }));
}

#[test]
fn zoom_rounds_to_tenths_and_scales_font_size() {
    assert!((clamp_zoom(1.0 + ZOOM_STEP - ZOOM_STEP) - 1.0).abs() < f32::EPSILON);
    assert!((clamp_zoom(0.1) - MIN_ZOOM).abs() < f32::EPSILON);
    assert!((clamp_zoom(9.0) - MAX_ZOOM).abs() < f32::EPSILON);
    assert!((clamp_zoom(f32::NAN) - 1.0).abs() < f32::EPSILON);
    assert!((effective_font_size(12.0, 1.5) - 18.0).abs() < 0.001);
    assert!((effective_font_size(40.0, 3.0) - MAX_FONT_SIZE).abs() < f32::EPSILON);
}

#[test]
fn config_load_rejects_non_regular_files_without_blocking() {
    let dir = tempfile::tempdir().unwrap();

    let dir_err = Config::load_from(dir.path()).unwrap_err();
    assert!(matches!(
        dir_err,
        ConfigError::Read { ref source, .. } if source.kind() == io::ErrorKind::InvalidInput
    ));

    let dev_err = Config::load_from(Path::new("/dev/null")).unwrap_err();
    assert!(matches!(
        dev_err,
        ConfigError::Read { ref source, .. } if source.kind() == io::ErrorKind::InvalidInput
    ));

    let fifo_path = dir.path().join("config.fifo");
    let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");

    let (tx, rx) = mpsc::channel();
    let fifo_for_thread = fifo_path.clone();
    let handle = thread::spawn(move || {
        let outcome = Config::load_from(&fifo_for_thread)
            .err()
            .map(|err| match err {
                ConfigError::Read { source, .. } => Ok(source.kind()),
                other => Err(other.to_string()),
            });
        let _ = tx.send(outcome);
    });

    let kind = if let Ok(outcome) = rx.recv_timeout(Duration::from_millis(500)) {
        handle.join().unwrap();
        outcome
    } else {
        let _writer = OpenOptions::new().write(true).open(&fifo_path);
        let _ = handle.join();
        panic!("loading a FIFO blocked instead of rejecting immediately");
    };
    assert_eq!(kind, Some(Ok(io::ErrorKind::InvalidInput)));
}

#[test]
fn config_load_rejects_oversized_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("oversized.toml");
    let oversized = "#".repeat(128 * 1024);
    fs::write(&path, oversized).unwrap();

    let err = Config::load_from(&path).unwrap_err();
    assert!(
        matches!(
            err,
            ConfigError::Read { ref source, .. } if source.kind() == io::ErrorKind::FileTooLarge
        ),
        "expected FileTooLarge, got {err:?}"
    );
}

#[test]
fn config_save_ignores_preexisting_fixed_tmp_collision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::create_dir(path.with_extension("toml.tmp")).unwrap();

    let custom = Config {
        window_width: 1100,
        window_height: 750,
        ..Config::default()
    };
    custom.save_to(&path).unwrap();
    assert_eq!(Config::load_from(&path).unwrap(), custom);
}

#[test]
fn config_load_bounded_accepts_exact_limit_and_rejects_streaming_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let exact = dir.path().join("exact.toml");
    fs::write(&exact, "tab_width = 8\n").unwrap();
    let len = fs::metadata(&exact).unwrap().len();
    assert_eq!(
        read_config_bounded(&exact, len).unwrap().as_deref(),
        Some("tab_width = 8\n")
    );

    let over_err = read_config_bounded(&exact, len - 1).unwrap_err();
    assert!(matches!(
        over_err,
        ConfigError::Read { ref source, .. } if source.kind() == io::ErrorKind::FileTooLarge
    ));

    // /proc/self/stat reports st_size == 0 while streaming bytes, exercising File::take(max + 1).
    let proc_stat = Path::new("/proc/self/stat");
    if proc_stat.exists() {
        let proc_err = read_config_bounded(proc_stat, 8).unwrap_err();
        assert!(matches!(
            proc_err,
            ConfigError::Read { ref source, .. } if source.kind() == io::ErrorKind::FileTooLarge
        ));
    }
}

#[test]
fn config_save_replaces_inode_and_leaves_no_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");

    Config::default().save_to(&path).unwrap();
    let old_ino = fs::metadata(&path).unwrap().ino();

    let updated = Config {
        tab_width: 2,
        ..Config::default()
    };
    updated.save_to(&path).unwrap();

    let new_ino = fs::metadata(&path).unwrap().ino();
    assert_ne!(new_ino, old_ino, "atomic save must replace inode");
    assert_eq!(Config::load_from(&path).unwrap(), updated);

    let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert_eq!(entries.len(), 1, "no temporary files may remain after save");
}

#[test]
fn config_saver_coalesces_writes_and_flushes_on_flush_and_drop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");

    {
        let saver = ConfigSaver::background(path.clone());
        for step in 0..40_u32 {
            saver.save(Config {
                window_width: 800 + step,
                window_height: 600 + step,
                ..Config::default()
            });
        }
        let start = Instant::now();
        saver.flush();
        assert!(
            start.elapsed() < Duration::from_millis(120),
            "flush must persist without waiting for the debounce window"
        );
        let flushed = Config::load_from(&path).unwrap();
        assert_eq!(flushed.window_width, 839);
        assert_eq!(flushed.window_height, 639);

        saver.save(Config {
            window_width: 1280,
            window_height: 720,
            window_maximized: true,
            ..Config::default()
        });
    }

    let on_drop = Config::load_from(&path).unwrap();
    assert_eq!(on_drop.window_width, 1280);
    assert_eq!(on_drop.window_height, 720);
    assert!(on_drop.window_maximized);
}
