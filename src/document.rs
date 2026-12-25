//! Document state: text buffer, file path, encoding, syntax highlighter,
//! external disk-change tracking, and per-tab find/replace state.

mod search;

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    ops::Range,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};

use meridian_toolkit::{CodeEditorHandle, CodeMatch, LineEnding, Timer};
use regex::Regex;
use thiserror::Error;

use crate::{
    config::Config,
    search::{self as text_search, SearchParams},
    syntax::{SyntectHighlighter, is_makefile_path},
    tr,
};

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
/// Limits opened documents so huge binary or log files cannot exhaust memory.
pub const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
/// Matches Linux's symlink traversal limit to reject cyclic links.
const MAX_SYMLINK_HOPS: usize = 40;
/// Caps the filename prefix in temporary sibling names to stay under Linux's 255-byte `NAME_MAX`.
const MAX_TMP_PREFIX_BYTES: usize = 160;
/// Bounds retries when generating an unused temporary sibling filename.
const MAX_TMP_ATTEMPTS: usize = 64;
static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);
pub const HIGHLIGHT_WINDOW_THRESHOLD: usize = 512;
const HIGHLIGHT_OVERSCAN_LINES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DocumentId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileEncoding {
    #[default]
    Utf8,
    Utf8Bom,
}

impl FileEncoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskStamp {
    pub modified: SystemTime,
    pub len: u64,
}

impl DiskStamp {
    fn from_metadata(meta: &fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: meta.modified()?,
            len: meta.len(),
        })
    }

    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self::from_metadata(&meta)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskNotice {
    ExternallyModified,
    ExternallyModifiedUnsaved,
    DeletedOnDisk,
    LossyUtf8,
}

impl DiskNotice {
    pub fn offers_reload(self) -> bool {
        matches!(
            self,
            Self::ExternallyModified | Self::ExternallyModifiedUnsaved
        )
    }
}

#[derive(Debug, Error)]
pub enum DocumentError {
    #[error("cannot read {}: {source}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {}: {source}", path.display())]
    Write { path: PathBuf, source: io::Error },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    NeedsOverwriteConfirm,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentSearch {
    pub open: bool,
    pub replace_open: bool,
    pub params: SearchParams,
    pub replacement: String,
    pub matches: Vec<CodeMatch>,
    pub active_match: Option<usize>,
    pub regex_error: Option<String>,
    pub buffer_version: u64,
    pub highlight_window: Range<usize>,
    cached_regex: Option<(SearchParams, Result<Regex, regex::Error>)>,
}

impl DocumentSearch {
    fn compiled_regex(&mut self) -> Result<Option<&Regex>, regex::Error> {
        if !self.params.regex || self.params.query.is_empty() {
            self.cached_regex = None;
            return Ok(None);
        }
        let stale = self
            .cached_regex
            .as_ref()
            .is_none_or(|(params, _)| *params != self.params);
        if stale {
            let compiled = text_search::compile_regex(&self.params);
            self.cached_regex = Some((self.params.clone(), compiled));
        }
        match self.cached_regex.as_ref() {
            Some((_, Ok(regex))) => Ok(Some(regex)),
            Some((_, Err(error))) => Err(error.clone()),
            None => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObservedDiskState {
    Modified(DiskStamp),
    Missing,
}

pub struct Document {
    pub id: DocumentId,
    pub path: Option<PathBuf>,
    pub handle: CodeEditorHandle,
    pub highlighter: Rc<SyntectHighlighter>,
    pub encoding: FileEncoding,
    pub disk_stamp: Option<DiskStamp>,
    pub notice: Option<DiskNotice>,
    pub search: DocumentSearch,
    pub search_debounce_timer: Option<Timer>,
    cached_title: String,
    cached_folder: String,
    cached_tooltip: String,
    first_line_version: u64,
    last_modified: bool,
    last_cursor_line_col: (usize, usize),
    last_disk_state: Option<ObservedDiskState>,
    dismissed_disk_state: Option<ObservedDiskState>,
}

impl Document {
    pub fn new_empty(id: DocumentId, config: &Config) -> Self {
        let handle = CodeEditorHandle::new();
        let highlighter = Rc::new(SyntectHighlighter::for_document(None, None));
        let first_line_version = handle.with_buffer(|buffer| buffer.line_version(0).unwrap_or(0));
        let last_cursor_line_col = handle.cursor_line_col();
        let mut doc = Self {
            id,
            path: None,
            handle,
            highlighter,
            encoding: FileEncoding::Utf8,
            disk_stamp: None,
            notice: None,
            search: DocumentSearch::default(),
            search_debounce_timer: None,
            cached_title: String::new(),
            cached_folder: String::new(),
            cached_tooltip: String::new(),
            first_line_version,
            last_modified: false,
            last_cursor_line_col,
            last_disk_state: None,
            dismissed_disk_state: None,
        };
        doc.refresh_path_labels();
        doc.apply_editor_settings(config);
        doc
    }

    /// Opens `path`, creating an empty document bound to `path` when the file does not exist yet.
    ///
    /// # Errors
    /// Returns [`DocumentError::Read`] when reading an existing file fails.
    pub fn open_path(
        id: DocumentId,
        path: PathBuf,
        config: &Config,
    ) -> Result<Self, DocumentError> {
        let (text, encoding, disk_stamp, notice) = read_file_contents(&path)?;
        let handle = CodeEditorHandle::new();
        handle.load_text(&text);
        let first_line = handle.line(0);
        let first_line_version = handle.with_buffer(|buffer| buffer.line_version(0).unwrap_or(0));
        let last_cursor_line_col = handle.cursor_line_col();
        let highlighter = Rc::new(SyntectHighlighter::for_document(
            Some(&path),
            first_line.as_deref(),
        ));
        let mut doc = Self {
            id,
            path: Some(path),
            handle,
            highlighter,
            encoding,
            disk_stamp,
            notice,
            search: DocumentSearch::default(),
            search_debounce_timer: None,
            cached_title: String::new(),
            cached_folder: String::new(),
            cached_tooltip: String::new(),
            first_line_version,
            last_modified: false,
            last_cursor_line_col,
            last_disk_state: None,
            dismissed_disk_state: None,
        };
        doc.refresh_path_labels();
        doc.apply_editor_settings(config);
        Ok(doc)
    }

    /// Reloads the document from its file on disk, keeping the current line number.
    ///
    /// # Errors
    /// Returns [`DocumentError::Read`] when the file cannot be read.
    pub fn reload_from_disk(&mut self, config: &Config) -> Result<(), DocumentError> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        let (line, _) = self.handle.cursor_line_col();
        let (text, encoding, disk_stamp, notice) = read_file_contents(&path)?;
        self.handle.load_text(&text);
        self.handle.go_to_line(line, 1);
        self.encoding = encoding;
        self.disk_stamp = disk_stamp;
        self.notice = notice;
        self.last_disk_state = None;
        self.dismissed_disk_state = None;
        self.last_modified = self.handle.is_modified();
        self.last_cursor_line_col = self.handle.cursor_line_col();
        self.first_line_version = self
            .handle
            .with_buffer(|buffer| buffer.line_version(0).unwrap_or(0));
        self.refresh_highlighter();
        self.apply_editor_settings(config);
        self.refresh_search();
        Ok(())
    }

    /// Saves the document to `target` or its existing path.
    ///
    /// When `force_overwrite` is false and the backing file changed on disk since the last load
    /// or save, returns [`SaveOutcome::NeedsOverwriteConfirm`] without overwriting.
    ///
    /// # Errors
    /// Returns [`DocumentError::Write`] on filesystem failure.
    pub fn save_to_disk(
        &mut self,
        target: Option<PathBuf>,
        force_overwrite: bool,
        config: &Config,
    ) -> Result<SaveOutcome, DocumentError> {
        let saving_to_new_path = target.is_some();
        let dest = match target {
            Some(path) => path,
            None => match self.path.clone() {
                Some(path) => path,
                None => {
                    return Err(DocumentError::Write {
                        path: PathBuf::new(),
                        source: io::Error::new(io::ErrorKind::InvalidInput, "no target path"),
                    });
                }
            },
        };

        if !force_overwrite && !saving_to_new_path && self.is_externally_modified(&dest) {
            return Ok(SaveOutcome::NeedsOverwriteConfirm);
        }

        write_file_contents(&dest, &self.handle.text(), self.encoding)?;
        self.path = Some(dest.clone());
        self.handle.mark_saved();
        self.last_modified = false;
        self.disk_stamp = DiskStamp::read(&dest).ok().flatten();
        self.notice = None;
        self.last_disk_state = None;
        self.dismissed_disk_state = None;
        if saving_to_new_path {
            self.refresh_path_labels();
            self.refresh_highlighter();
            self.apply_editor_settings(config);
        }
        Ok(SaveOutcome::Saved)
    }

    fn is_externally_modified(&self, path: &Path) -> bool {
        let Some(known) = self.disk_stamp else {
            return false;
        };
        match DiskStamp::read(path) {
            Ok(Some(current)) => current != known,
            Ok(None) | Err(_) => false,
        }
    }

    /// Reconciles an externally read [`DiskStamp`] against the document's baseline stamp.
    pub fn apply_disk_stamp(&mut self, current: Option<DiskStamp>) -> bool {
        let Some(known) = self.disk_stamp else {
            return false;
        };
        if current == Some(known) {
            self.last_disk_state = None;
            self.dismissed_disk_state = None;
            if matches!(
                self.notice,
                Some(
                    DiskNotice::ExternallyModified
                        | DiskNotice::ExternallyModifiedUnsaved
                        | DiskNotice::DeletedOnDisk
                )
            ) {
                self.notice = None;
                return true;
            }
            return false;
        }
        let observed = current.map_or(ObservedDiskState::Missing, ObservedDiskState::Modified);
        self.last_disk_state = Some(observed);
        if self.dismissed_disk_state == Some(observed) {
            return false;
        }
        let next = match observed {
            ObservedDiskState::Modified(_) if self.handle.is_modified() => {
                DiskNotice::ExternallyModifiedUnsaved
            }
            ObservedDiskState::Modified(_) => DiskNotice::ExternallyModified,
            ObservedDiskState::Missing => DiskNotice::DeletedOnDisk,
        };
        if self.notice != Some(next) {
            self.notice = Some(next);
            return true;
        }
        false
    }

    #[cfg(test)]
    pub fn check_disk_change(&mut self) -> bool {
        let Some(path) = self.path.as_deref() else {
            return false;
        };
        if self.disk_stamp.is_none() {
            return false;
        }
        let Ok(current) = DiskStamp::read(path) else {
            return false;
        };
        self.apply_disk_stamp(current)
    }

    /// Dismisses the active banner without re-showing it for the same disk state.
    pub fn dismiss_notice(&mut self) -> bool {
        if self.notice.take().is_some() {
            self.dismissed_disk_state = self.last_disk_state;
            return true;
        }
        false
    }

    pub fn is_makefile(&self) -> bool {
        self.highlighter.is_makefile() || self.path.as_deref().is_some_and(is_makefile_path)
    }

    pub fn effective_indent_with_spaces(&self, insert_spaces: bool) -> bool {
        insert_spaces && !self.is_makefile()
    }

    pub fn apply_editor_settings(&self, config: &Config) {
        self.handle
            .set_indent_with_spaces(self.effective_indent_with_spaces(config.insert_spaces));
        self.handle.set_tab_width(config.tab_width);
        self.handle.set_auto_indent(config.auto_indent);
    }

    pub fn refresh_highlighter(&mut self) {
        let first_line = self.handle.line(0);
        self.highlighter = Rc::new(SyntectHighlighter::for_document(
            self.path.as_deref(),
            first_line.as_deref(),
        ));
        self.handle.invalidate_highlights();
    }

    pub fn refresh_highlighter_if_first_line_changed(&mut self) -> bool {
        if self.path.is_some() {
            return false;
        }
        let ver = self
            .handle
            .with_buffer(|buffer| buffer.line_version(0).unwrap_or(0));
        if ver == self.first_line_version {
            return false;
        }
        self.first_line_version = ver;
        let first_line = self.handle.line(0);
        let detected = crate::syntax::detect_syntax_name(None, first_line.as_deref());
        if detected != self.highlighter.syntax_name() {
            self.highlighter = Rc::new(SyntectHighlighter::for_document(
                None,
                first_line.as_deref(),
            ));
            self.handle.invalidate_highlights();
            return true;
        }
        false
    }

    pub fn take_modified_changed(&mut self) -> bool {
        let modified = self.handle.is_modified();
        let changed = modified != self.last_modified;
        self.last_modified = modified;
        changed
    }

    pub fn take_cursor_changed(&mut self) -> bool {
        let pos = self.handle.cursor_line_col();
        let changed = pos != self.last_cursor_line_col;
        self.last_cursor_line_col = pos;
        changed
    }

    pub fn is_blank(&self) -> bool {
        self.path.is_none() && self.handle.is_empty() && !self.handle.is_modified()
    }

    pub fn is_modified(&self) -> bool {
        self.handle.is_modified()
    }

    fn refresh_path_labels(&mut self) {
        self.cached_title = self.path.as_deref().and_then(Path::file_name).map_or_else(
            || tr!("untitled-document"),
            |name| name.to_string_lossy().into_owned(),
        );
        self.cached_folder = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(String::new, |parent| {
                shorten_home(parent, &meridian_dirs::home())
            });
        self.cached_tooltip = self
            .path
            .as_deref()
            .map_or_else(String::new, |path| path.display().to_string());
    }

    pub fn title(&self) -> &str {
        &self.cached_title
    }

    pub fn folder(&self) -> &str {
        &self.cached_folder
    }

    pub fn tooltip(&self) -> &str {
        &self.cached_tooltip
    }

    pub fn line_ending_label(&self) -> &'static str {
        match self.handle.line_ending() {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        }
    }

    pub fn go_to_line(&mut self, line: usize, col: usize) {
        self.handle.go_to_line(line, col);
        self.last_cursor_line_col = self.handle.cursor_line_col();
        let _ = self.sync_search_selection();
    }

    fn sync_tracking(&mut self) {
        self.last_modified = self.handle.is_modified();
        self.last_cursor_line_col = self.handle.cursor_line_col();
    }
}

fn file_too_large_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!(
            "file exceeds maximum size of {} MiB",
            MAX_DOCUMENT_BYTES / (1024 * 1024)
        ),
    )
}

fn open_regular_file(path: &Path) -> Result<Option<(File, fs::Metadata)>, DocumentError> {
    let read_err = |source| DocumentError::Read {
        path: path.to_owned(),
        source,
    };
    let non_regular = || {
        read_err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ))
    };
    // Stat before opening so FIFOs and devices are rejected without blocking in open(2).
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(non_regular()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(read_err(source)),
    }
    let file = match File::open(path) {
        Ok(file) => file,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(read_err(source)),
    };
    let meta = file.metadata().map_err(read_err)?;
    if !meta.is_file() {
        return Err(non_regular());
    }
    Ok(Some((file, meta)))
}

struct ReadBytes {
    bytes: Vec<u8>,
    disk_stamp: Option<DiskStamp>,
}

fn read_bounded_bytes(path: &Path, max_bytes: u64) -> Result<Option<ReadBytes>, DocumentError> {
    let Some((file, meta)) = open_regular_file(path)? else {
        return Ok(None);
    };
    let read_err = |source| DocumentError::Read {
        path: path.to_owned(),
        source,
    };
    if meta.len() > max_bytes {
        return Err(read_err(file_too_large_error()));
    }
    let disk_stamp = DiskStamp::from_metadata(&meta).ok();
    let initial_cap = usize::try_from(meta.len().min(1024 * 1024)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(initial_cap);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_err)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(read_err(file_too_large_error()));
    }
    Ok(Some(ReadBytes { bytes, disk_stamp }))
}

fn read_file_contents(
    path: &Path,
) -> Result<(String, FileEncoding, Option<DiskStamp>, Option<DiskNotice>), DocumentError> {
    read_file_contents_bounded(path, MAX_DOCUMENT_BYTES)
}

fn read_file_contents_bounded(
    path: &Path,
    max_bytes: u64,
) -> Result<(String, FileEncoding, Option<DiskStamp>, Option<DiskNotice>), DocumentError> {
    let Some(ReadBytes { bytes, disk_stamp }) = read_bounded_bytes(path, max_bytes)? else {
        return Ok((String::new(), FileEncoding::Utf8, None, None));
    };
    let (encoding, body) = match bytes.strip_prefix(UTF8_BOM) {
        Some(rest) => (FileEncoding::Utf8Bom, rest),
        None => (FileEncoding::Utf8, bytes.as_slice()),
    };
    match std::str::from_utf8(body) {
        Ok(valid) => Ok((valid.to_owned(), encoding, disk_stamp, None)),
        Err(_) => Ok((
            String::from_utf8_lossy(body).into_owned(),
            encoding,
            disk_stamp,
            Some(DiskNotice::LossyUtf8),
        )),
    }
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

fn resolve_write_target(path: &Path) -> io::Result<PathBuf> {
    if let Ok(canonical) = fs::canonicalize(path) {
        return Ok(canonical);
    }
    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINK_HOPS {
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return Ok(current);
        };
        if !meta.file_type().is_symlink() {
            return Ok(current);
        }
        let target = fs::read_link(&current)?;
        current = if target.is_absolute() {
            target
        } else {
            current
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .join(target)
        };
        if let Ok(canonical) = fs::canonicalize(&current) {
            return Ok(canonical);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "too many levels of symbolic links",
    ))
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn create_temp_file(parent: &Path, file_name: &str) -> io::Result<(File, TempFileGuard)> {
    let prefix = truncate_utf8(file_name, MAX_TMP_PREFIX_BYTES);
    let pid = std::process::id();
    for _ in 0..MAX_TMP_ATTEMPTS {
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{prefix}.chord-tmp-{pid}-{seq}"));
        match fs::OpenOptions::new()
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
        "could not allocate unique temporary file",
    ))
}

fn existing_file_permissions(target: &Path) -> Result<Option<fs::Permissions>, DocumentError> {
    match fs::metadata(target) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.permissions())),
        Ok(_) => Err(DocumentError::Write {
            path: target.to_owned(),
            source: io::Error::new(io::ErrorKind::InvalidInput, "target is not a regular file"),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DocumentError::Write {
            path: target.to_owned(),
            source,
        }),
    }
}

fn write_file_contents(
    path: &Path,
    text: &str,
    encoding: FileEncoding,
) -> Result<(), DocumentError> {
    let target = resolve_write_target(path).map_err(|source| DocumentError::Write {
        path: path.to_owned(),
        source,
    })?;
    let write_err = |source| DocumentError::Write {
        path: target.clone(),
        source,
    };
    let file_name = target
        .file_name()
        .ok_or_else(|| {
            write_err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "path has no file name",
            ))
        })?
        .to_string_lossy()
        .into_owned();
    let parent = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| DocumentError::Write {
        path: parent.to_owned(),
        source,
    })?;
    let existing_permissions = existing_file_permissions(&target)?;
    let (mut file, mut guard) = create_temp_file(parent, &file_name).map_err(write_err)?;
    if encoding == FileEncoding::Utf8Bom {
        file.write_all(UTF8_BOM).map_err(write_err)?;
    }
    file.write_all(text.as_bytes()).map_err(write_err)?;
    if let Some(permissions) = existing_permissions {
        file.set_permissions(permissions).map_err(write_err)?;
    }
    file.sync_all().map_err(write_err)?;
    drop(file);
    fs::rename(guard.path(), &target).map_err(write_err)?;
    guard.disarm();
    // Best-effort directory flush; the rename has already succeeded.
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Formats `path` with the user's home folder replaced by `~`.
pub fn shorten_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Decodes a `file://` URI (or plain local path) into a filesystem path, rejecting remote schemes.
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    let Some(rest) = trimmed.strip_prefix("file://") else {
        return (!trimmed.is_empty() && !trimmed.contains("://")).then(|| PathBuf::from(trimmed));
    };
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    path.starts_with('/').then(|| percent_decode_path(path))
}

fn percent_decode_path(text: &str) -> PathBuf {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|&b| char::from(b).to_digit(16));
        if bytes[idx] == b'%'
            && let (Some(high), Some(low)) = (hex(idx + 1), hex(idx + 2))
        {
            decoded.push(u8::try_from(high * 16 + low).unwrap_or(b'%'));
            idx += 3;
        } else {
            decoded.push(bytes[idx]);
            idx += 1;
        }
    }
    PathBuf::from(OsString::from_vec(decoded))
}

/// Parses a 1-based line or `line:column` target (such as `"12"` or `"12:4"`).
pub fn parse_line_col(text: &str) -> Option<(usize, Option<usize>)> {
    let (line_text, col_text) = match text.trim().split_once(':') {
        Some((line, col)) => (line, Some(col.trim())),
        None => (text, None),
    };
    let line = line_text.trim().parse::<usize>().ok().filter(|&n| n > 0)?;
    let col = match col_text {
        Some("") | None => None,
        Some(raw) => Some(raw.parse::<usize>().ok().filter(|&n| n > 0)?),
    };
    Some((line, col))
}

#[cfg(test)]
mod tests;
