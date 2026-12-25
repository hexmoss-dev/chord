use meridian_toolkit::testing::AppDriver;

use super::*;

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
