//! Persistent editor preferences stored under `$XDG_CONFIG_HOME/org.hexmoss.Chord/config.toml`.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
use std::os::unix::fs::OpenOptionsExt as _;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const APP_ID: &str = "org.hexmoss.Chord";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Caps `config.toml` reads so a corrupted or adversarial file cannot exhaust memory.
pub const MAX_CONFIG_BYTES: u64 = 64 * 1024;
/// Coalesces bursts of window-resize and preference writes into one atomic disk write
/// while `flush` and `Drop` still persist immediately.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(150);
/// Bounds retries when generating a unique sibling temporary filename in the config folder.
const MAX_TMP_ATTEMPTS: usize = 64;
static CONFIG_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Linux `O_NONBLOCK` flag so opening a FIFO returns immediately before `fstat` rejects it.
#[cfg(target_os = "linux")]
pub(crate) const O_NONBLOCK: i32 = {
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    {
        0x0080
    }
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    {
        0x4000
    }
    #[cfg(not(any(
        target_arch = "mips",
        target_arch = "mips64",
        target_arch = "sparc",
        target_arch = "sparc64"
    )))]
    {
        0o4000
    }
};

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
            word_wrap: true,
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
    /// but cannot be read, is not a regular file, exceeds [`MAX_CONFIG_BYTES`], or
    /// cannot be decoded as TOML.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let Some(content) = read_config_bounded(path, MAX_CONFIG_BYTES)? else {
            return Ok(Self::default());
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

    /// Writes configuration atomically to `path` via a unique sibling temporary file and `sync_all`.
    ///
    /// # Errors
    /// Returns [`ConfigError`] when serialization, directory creation, or file writes fail.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        let write_err = |source| ConfigError::Write {
            path: path.to_owned(),
            source,
        };
        let file_name = path
            .file_name()
            .ok_or_else(|| {
                write_err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "path has no file name",
                ))
            })?
            .to_string_lossy();
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|source| ConfigError::Write {
            path: parent.to_owned(),
            source,
        })?;
        let encoded = toml::to_string_pretty(self)?;
        let (mut file, mut guard) = create_temp_file(parent, &file_name).map_err(write_err)?;
        file.write_all(encoded.as_bytes()).map_err(write_err)?;
        file.sync_all().map_err(write_err)?;
        drop(file);
        fs::rename(guard.path(), path).map_err(write_err)?;
        guard.disarm();
        // Best-effort directory sync; the atomic rename has already succeeded.
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    }
}

pub(crate) fn open_regular_nonblocking(path: &Path) -> io::Result<Option<(File, fs::Metadata)>> {
    let mut open = OpenOptions::new();
    open.read(true);
    #[cfg(target_os = "linux")]
    open.custom_flags(O_NONBLOCK);
    let file = match open.open(path) {
        Ok(file) => file,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(source),
    };
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    Ok(Some((file, meta)))
}

fn read_config_bounded(path: &Path, max_bytes: u64) -> Result<Option<String>, ConfigError> {
    let read_err = |source| ConfigError::Read {
        path: path.to_owned(),
        source,
    };
    let Some((file, meta)) = open_regular_nonblocking(path).map_err(read_err)? else {
        return Ok(None);
    };
    if meta.len() > max_bytes {
        return Err(read_err(config_too_large_error(max_bytes)));
    }
    let initial_cap = usize::try_from(meta.len().min(max_bytes)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_cap);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_err)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(read_err(config_too_large_error(max_bytes)));
    }
    let text = String::from_utf8(bytes)
        .map_err(|error| read_err(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    Ok(Some(text))
}

fn config_too_large_error(max_bytes: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!("config exceeds maximum size of {max_bytes} bytes"),
    )
}

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn path(&self) -> &Path {
        self.path.as_deref().unwrap_or_else(|| Path::new(""))
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn create_temp_file(parent: &Path, file_name: &str) -> io::Result<(File, TempFileGuard)> {
    let pid = std::process::id();
    for _ in 0..MAX_TMP_ATTEMPTS {
        let seq = CONFIG_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.tmp-{pid}-{seq}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                return Ok((
                    file,
                    TempFileGuard {
                        path: Some(candidate),
                    },
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate unique temporary config file",
    ))
}

enum SaveCommand {
    Write(Config),
    #[cfg(test)]
    Flush(mpsc::Sender<()>),
    Shutdown,
}

/// Debounced background writer that keeps config persistence off the UI thread,
/// coalescing bursts of updates into one atomic disk write and flushing cleanly on drop.
pub struct ConfigSaver {
    path: PathBuf,
    tx: Option<mpsc::Sender<SaveCommand>>,
    thread: Option<JoinHandle<()>>,
}

impl ConfigSaver {
    pub fn background(path: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker_path = path.clone();
        let thread = thread::Builder::new()
            .name("chord-config".to_owned())
            .spawn(move || run_saver(&worker_path, &rx))
            .ok();
        Self {
            path,
            tx: thread.as_ref().map(|_| tx),
            thread,
        }
    }

    pub fn save(&self, config: Config) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(SaveCommand::Write(config));
        } else if let Err(error) = config.save_to(&self.path) {
            tracing::warn!("{error}");
        }
    }

    #[cfg(test)]
    pub fn flush(&self) {
        if let Some(tx) = &self.tx {
            let (done_tx, done_rx) = mpsc::channel();
            if tx.send(SaveCommand::Flush(done_tx)).is_ok() {
                let _ = done_rx.recv();
            }
        }
    }
}

impl Drop for ConfigSaver {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(SaveCommand::Shutdown);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
struct SaverBatch {
    latest: Option<Config>,
    #[cfg(test)]
    flushers: Vec<mpsc::Sender<()>>,
    shutdown: bool,
}

impl SaverBatch {
    fn absorb(&mut self, msg: SaveCommand) {
        match msg {
            SaveCommand::Write(snapshot) => self.latest = Some(snapshot),
            #[cfg(test)]
            SaveCommand::Flush(done) => self.flushers.push(done),
            SaveCommand::Shutdown => self.shutdown = true,
        }
    }

    fn drain_ready(&mut self, rx: &mpsc::Receiver<SaveCommand>) {
        while let Ok(next) = rx.try_recv() {
            self.absorb(next);
        }
    }

    fn needs_immediate_flush(&self) -> bool {
        #[cfg(test)]
        if !self.flushers.is_empty() {
            return true;
        }
        self.shutdown
    }

    fn wait_debounce(&mut self, rx: &mpsc::Receiver<SaveCommand>, delay: Duration) {
        let deadline = Instant::now() + delay;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match rx.recv_timeout(remaining) {
                Ok(next) => {
                    self.absorb(next);
                    if self.needs_immediate_flush() {
                        self.drain_ready(rx);
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    self.shutdown = true;
                    break;
                }
            }
        }
    }
}

fn run_saver(path: &Path, rx: &mpsc::Receiver<SaveCommand>) {
    while let Ok(cmd) = rx.recv() {
        let mut batch = SaverBatch::default();
        batch.absorb(cmd);
        batch.drain_ready(rx);
        if batch.latest.is_some() && !batch.needs_immediate_flush() {
            batch.wait_debounce(rx, SAVE_DEBOUNCE);
        }
        if let Some(snapshot) = batch.latest
            && let Err(error) = snapshot.save_to(path)
        {
            tracing::warn!("{error}");
        }
        #[cfg(test)]
        for done in batch.flushers {
            let _ = done.send(());
        }
        if batch.shutdown {
            break;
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
mod tests;
