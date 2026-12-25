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
