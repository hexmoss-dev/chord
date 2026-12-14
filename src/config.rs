//! Persistent editor preferences stored under `$XDG_CONFIG_HOME/io.github.meridian_de.chord/config.toml`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const APP_ID: &str = "io.github.meridian_de.chord";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const DEFAULT_FONT_SIZE: f32 = 11.0;
pub const MIN_FONT_SIZE: f32 = 6.0;
pub const MAX_FONT_SIZE: f32 = 72.0;

pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 3.0;
pub const ZOOM_STEP: f32 = 0.1;

pub const MIN_TAB_WIDTH: usize = 1;
pub const MAX_TAB_WIDTH: usize = 16;

pub const DEFAULT_WINDOW_WIDTH: u32 = 900;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 640;
pub const MIN_WINDOW_WIDTH: u32 = 360;
pub const MIN_WINDOW_HEIGHT: u32 = 294;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read config {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot parse config {}: {source}", path.display())]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("cannot serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("cannot write config {}: {source}", path.display())]
    Write { path: PathBuf, source: io::Error },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "TOML configuration schema storing independent boolean editor preferences"
)]
pub struct Config {
    pub font_family: Option<String>,
    pub font_size: f32,
    pub show_line_numbers: bool,
    pub highlight_current_line: bool,
    pub word_wrap: bool,
    pub shade_alternate_lines: bool,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub auto_indent: bool,
    pub window_width: u32,
    pub window_height: u32,
    pub window_maximized: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: DEFAULT_FONT_SIZE,
            show_line_numbers: true,
            highlight_current_line: true,
            word_wrap: false,
            shade_alternate_lines: true,
            tab_width: 4,
            insert_spaces: true,
            auto_indent: true,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            window_maximized: false,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        meridian_dirs::config_home()
            .join(APP_ID)
            .join("config.toml")
    }

    pub fn sanitize_in_place(&mut self) {
        self.font_family = self
            .font_family
            .take()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        self.font_size = if self.font_size.is_finite() {
            self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
        } else {
            DEFAULT_FONT_SIZE
        };
        self.tab_width = self.tab_width.clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
        self.window_width = self.window_width.max(MIN_WINDOW_WIDTH);
        self.window_height = self.window_height.max(MIN_WINDOW_HEIGHT);
    }

    pub fn sanitized(mut self) -> Self {
        self.sanitize_in_place();
        self
    }

    /// Loads configuration from `path`, returning defaults if the file does not exist.
    ///
    /// # Errors
    /// Returns [`ConfigError::Read`] or [`ConfigError::Parse`] when the file exists
    /// but cannot be read or decoded as TOML.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let parsed: Self = toml::from_str(&content).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        Ok(parsed.sanitized())
    }

    /// Loads configuration from the XDG path, falling back to defaults on error.
    pub fn load() -> Self {
        let path = Self::path();
        match Self::load_from(&path) {
            Ok(config) => config,
            Err(error) => {
                tracing::warn!("{error}");
                Self::default()
            }
        }
    }

    /// Writes configuration atomically to `path`.
    ///
    /// # Errors
    /// Returns [`ConfigError`] when serialization, directory creation, or file writes fail.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
                path: parent.to_owned(),
                source,
            })?;
        }
        let encoded = toml::to_string_pretty(self)?;
        let temp_path = path.with_extension("toml.tmp");
        fs::write(&temp_path, encoded).map_err(|source| ConfigError::Write {
            path: temp_path.clone(),
            source,
        })?;
        fs::rename(&temp_path, path).map_err(|source| ConfigError::Write {
            path: path.to_owned(),
            source,
        })?;
        Ok(())
    }

    pub fn save(&self) {
        if let Err(error) = self.save_to(&Self::path()) {
            tracing::warn!("{error}");
        }
    }
}

/// Clamps and rounds `zoom` to tenths so stepping up and down returns cleanly.
pub fn clamp_zoom(zoom: f32) -> f32 {
    if !zoom.is_finite() {
        return 1.0;
    }
    (zoom.clamp(MIN_ZOOM, MAX_ZOOM) * 10.0).round() / 10.0
}

/// Computes the scaled editor font size in typographic points.
pub fn effective_font_size(base_points: f32, zoom: f32) -> f32 {
    (base_points * clamp_zoom(zoom)).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
}

#[cfg(test)]
mod tests {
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
            word_wrap: true,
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
}
