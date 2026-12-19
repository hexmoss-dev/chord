//! Document state: text buffer, file path, encoding, syntax highlighter,
//! external disk-change tracking, and per-tab find/replace state.

use std::{
    ffi::OsString,
    fs, io,
    ops::Range,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

use meridian_toolkit::{CodeEditorHandle, CodeMatch, LineEnding, Timer};
use regex::Regex;
use thiserror::Error;

use crate::{
    config::Config,
    search::{self, SearchParams},
    syntax::{SyntectHighlighter, is_makefile_path},
    tr,
};

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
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
    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self {
                modified: meta.modified()?,
                len: meta.len(),
            })),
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
    cached_regex: Option<(SearchParams, Result<Regex, String>)>,
}

impl DocumentSearch {
    fn compiled_regex(&mut self) -> Result<Option<&Regex>, String> {
        if !self.params.regex || self.params.query.is_empty() {
            self.cached_regex = None;
            return Ok(None);
        }
        let stale = self
            .cached_regex
            .as_ref()
            .is_none_or(|(params, _)| *params != self.params);
        if stale {
            let compiled = search::compile_regex(&self.params).map_err(|err| err.to_string());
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

    pub fn refresh_search(&mut self) {
        let version = self.handle.version();
        let compiled = match self.search.compiled_regex() {
            Ok(regex) => regex.cloned(),
            Err(error) => {
                self.search.matches.clear();
                self.search.regex_error = Some(error);
                self.search.buffer_version = version;
                self.search.active_match = None;
                self.search.highlight_window = 0..0;
                return;
            }
        };
        let outcome = self.handle.with_buffer(|buffer| {
            search::find_all_with_compiled(buffer, &self.search.params, compiled.as_ref())
        });
        self.search.matches = outcome.matches;
        self.search.regex_error = outcome.regex_error;
        self.search.buffer_version = version;
        self.search.active_match =
            search::active_match_index(&self.search.matches, self.handle.selection());
        self.search.highlight_window = 0..0;
        let _ = self.sync_highlight_window();
    }

    /// Updates `search.active_match` (or refreshes stale matches) and reports whether UI state changed.
    pub fn sync_search_selection(&mut self) -> bool {
        if !self.search.open {
            return false;
        }
        if self.search.buffer_version != self.handle.version() {
            self.refresh_search();
            return true;
        }
        let next = search::active_match_index(&self.search.matches, self.handle.selection());
        let match_changed = next != self.search.active_match;
        self.search.active_match = next;
        match_changed | self.sync_highlight_window()
    }

    /// Ensures `search.highlight_window` covers the current visible viewport.
    pub fn sync_highlight_window(&mut self) -> bool {
        if !self.uses_windowed_highlights() {
            let had = !self.search.highlight_window.is_empty();
            self.search.highlight_window = 0..0;
            return had;
        }
        let line_count = self.handle.line_count();
        let visible = self.handle.visible_line_range();
        let start = visible.start.min(line_count);
        let end = visible.end.max(start.saturating_add(1)).min(line_count);
        self.expand_highlight_window_for(start..end, line_count)
    }

    fn sync_highlight_window_for_match(&mut self, found: CodeMatch) -> bool {
        if !self.uses_windowed_highlights() {
            let had = !self.search.highlight_window.is_empty();
            self.search.highlight_window = 0..0;
            return had;
        }
        let line_count = self.handle.line_count();
        let visible = self.handle.visible_line_range();
        let match_end = found.end.line.saturating_add(1).min(line_count);
        let match_start = found.start.line.min(match_end);
        let target = if visible.start <= match_start && match_start < visible.end {
            visible.start.min(match_start)..visible.end.max(match_end).min(line_count)
        } else {
            match_start..match_end.max(match_start.saturating_add(1)).min(line_count)
        };
        self.expand_highlight_window_for(target, line_count)
    }

    fn expand_highlight_window_for(&mut self, target: Range<usize>, line_count: usize) -> bool {
        if line_count == 0 || target.is_empty() {
            return false;
        }
        let cur = &self.search.highlight_window;
        if !cur.is_empty() && cur.start <= target.start && target.end <= cur.end {
            return false;
        }
        let start = target.start.saturating_sub(HIGHLIGHT_OVERSCAN_LINES);
        let end = target
            .end
            .saturating_add(HIGHLIGHT_OVERSCAN_LINES)
            .min(line_count);
        self.search.highlight_window = start..end;
        true
    }

    pub fn invalidate_highlight_window(&mut self) {
        if self.uses_windowed_highlights() {
            self.search.highlight_window = 0..0;
        }
    }

    /// Returns the search match slice and remapped active index for the editor view.
    pub fn visible_search_highlights(&self) -> (Vec<CodeMatch>, Option<usize>) {
        if !self.search.open || self.search.matches.is_empty() {
            return (Vec::new(), None);
        }
        if self.search.matches.len() <= HIGHLIGHT_WINDOW_THRESHOLD {
            return (self.search.matches.clone(), self.search.active_match);
        }
        let window = if self.search.highlight_window.is_empty() {
            let vis = self.handle.visible_line_range();
            let line_count = self.handle.line_count();
            vis.start.saturating_sub(HIGHLIGHT_OVERSCAN_LINES)
                ..vis
                    .end
                    .saturating_add(HIGHLIGHT_OVERSCAN_LINES)
                    .min(line_count)
        } else {
            self.search.highlight_window.clone()
        };
        search::matches_in_line_range(&self.search.matches, window, self.search.active_match)
    }

    pub fn uses_windowed_highlights(&self) -> bool {
        self.search.open && self.search.matches.len() > HIGHLIGHT_WINDOW_THRESHOLD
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

    fn ensure_search_current(&mut self) {
        if self.search.params.query.is_empty() {
            return;
        }
        if self.search.buffer_version == self.handle.version() {
            let _ = self.sync_search_selection();
        } else {
            self.refresh_search();
        }
    }

    pub fn select_match_at(&mut self, index: usize) {
        let Some(found) = self.search.matches.get(index).copied() else {
            return;
        };
        self.handle.set_selection(found.start, found.end);
        self.last_cursor_line_col = self.handle.cursor_line_col();
        self.search.active_match = Some(index);
        let _ = self.sync_highlight_window_for_match(found);
    }

    pub fn find_next(&mut self) {
        self.ensure_search_current();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::next_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn find_previous(&mut self) {
        self.ensure_search_current();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::prev_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn replace_current(&mut self) {
        self.ensure_search_current();
        let compiled = self.search.compiled_regex().ok().flatten().cloned();
        if let Some(index) = self.search.active_match
            && let Some(target) = self.search.matches.get(index).copied()
            && let Some(end) = search::replace_match_with_compiled(
                &self.handle,
                target,
                &self.search.replacement,
                &self.search.params,
                compiled.as_ref(),
            )
        {
            self.handle.set_cursor(end.line, end.col);
            self.sync_tracking();
            let _ = self.refresh_highlighter_if_first_line_changed();
            self.refresh_search();
            self.find_next();
            return;
        }
        self.find_next();
    }

    pub fn replace_all(&mut self) -> usize {
        self.ensure_search_current();
        let compiled = self.search.compiled_regex().ok().flatten().cloned();
        let count = search::replace_all_with_compiled(
            &self.handle,
            &self.search.matches,
            &self.search.replacement,
            &self.search.params,
            compiled.as_ref(),
        );
        self.sync_tracking();
        let _ = self.refresh_highlighter_if_first_line_changed();
        self.refresh_search();
        count
    }
}

fn read_file_contents(
    path: &Path,
) -> Result<(String, FileEncoding, Option<DiskStamp>, Option<DiskNotice>), DocumentError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            return Ok((String::new(), FileEncoding::Utf8, None, None));
        }
        Err(source) => {
            return Err(DocumentError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let disk_stamp = DiskStamp::read(path).ok().flatten();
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

fn write_file_contents(
    path: &Path,
    text: &str,
    encoding: FileEncoding,
) -> Result<(), DocumentError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| DocumentError::Write {
            path: parent.to_owned(),
            source,
        })?;
    }
    let mut bytes = Vec::with_capacity(text.len() + UTF8_BOM.len());
    if encoding == FileEncoding::Utf8Bom {
        bytes.extend_from_slice(UTF8_BOM);
    }
    bytes.extend_from_slice(text.as_bytes());
    fs::write(path, bytes).map_err(|source| DocumentError::Write {
        path: path.to_owned(),
        source,
    })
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
mod tests {
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn shorten_home_replaces_prefix_only_on_directory_boundary() {
        let home = Path::new("/home/me");
        assert_eq!(shorten_home(Path::new("/home/me"), home), "~");
        assert_eq!(shorten_home(Path::new("/home/me/notes"), home), "~/notes");
        assert_eq!(
            shorten_home(Path::new("/home/meadow"), home),
            "/home/meadow"
        );
        assert_eq!(shorten_home(Path::new("/etc"), home), "/etc");
    }

    #[test]
    fn parse_line_col_accepts_one_based_line_and_optional_column() {
        assert_eq!(parse_line_col("12"), Some((12, None)));
        assert_eq!(parse_line_col(" 12:4 "), Some((12, Some(4))));
        assert_eq!(parse_line_col("12:"), Some((12, None)));
        assert_eq!(parse_line_col("0"), None);
        assert_eq!(parse_line_col("3:0"), None);
        assert_eq!(parse_line_col(""), None);
        assert_eq!(parse_line_col("abc"), None);
        assert_eq!(parse_line_col("3:x"), None);
    }

    #[test]
    fn makefile_forces_tabs_even_when_insert_spaces_is_enabled() {
        let config = Config {
            insert_spaces: true,
            ..Config::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let make_path = dir.path().join("Makefile");
        let rust_path = dir.path().join("main.rs");

        let make_doc = Document::open_path(DocumentId(1), make_path, &config).unwrap();
        assert!(make_doc.is_makefile());
        assert!(!make_doc.effective_indent_with_spaces(true));

        let rust_doc = Document::open_path(DocumentId(2), rust_path, &config).unwrap();
        assert!(!rust_doc.is_makefile());
        assert!(rust_doc.effective_indent_with_spaces(true));
    }

    #[test]
    fn preserves_utf8_bom_and_crlf_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("win.txt");
        let mut raw = UTF8_BOM.to_vec();
        raw.extend_from_slice(b"first\r\nsecond\r\n");
        fs::write(&path, &raw).unwrap();

        let config = Config::default();
        let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
        assert_eq!(doc.encoding, FileEncoding::Utf8Bom);
        assert_eq!(doc.handle.line_ending(), LineEnding::CrLf);

        doc.handle.set_cursor(0, 5);
        doc.handle.insert("!");
        assert_eq!(
            doc.save_to_disk(None, false, &config).unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(
            fs::read(&path).unwrap(),
            b"\xEF\xBB\xBFfirst!\r\nsecond\r\n"
        );
    }

    #[test]
    fn nonexistent_path_opens_empty_and_creates_file_on_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brand-new.txt");
        let config = Config::default();

        let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
        assert!(doc.handle.is_empty());
        assert!(!path.exists());

        doc.handle.insert("hello");
        assert_eq!(
            doc.save_to_disk(None, false, &config).unwrap(),
            SaveOutcome::Saved
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello");
    }

    #[test]
    fn detects_external_disk_changes_and_blocks_blind_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        fs::write(&path, "initial").unwrap();
        let config = Config::default();

        let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
        thread::sleep(Duration::from_millis(20));
        fs::write(&path, "changed externally").unwrap();

        assert!(doc.check_disk_change());
        assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));
        assert_eq!(
            doc.save_to_disk(None, false, &config).unwrap(),
            SaveOutcome::NeedsOverwriteConfirm
        );

        doc.reload_from_disk(&config).unwrap();
        assert_eq!(doc.handle.text(), "changed externally");
        assert_eq!(doc.notice, None);

        fs::remove_file(&path).unwrap();
        assert!(doc.check_disk_change());
        assert_eq!(doc.notice, Some(DiskNotice::DeletedOnDisk));
    }

    #[test]
    fn flags_invalid_utf8_with_lossy_notice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("binary.bin");
        fs::write(&path, [0x61, 0xff, 0x62]).unwrap();
        let config = Config::default();

        let doc = Document::open_path(DocumentId(1), path, &config).unwrap();
        assert_eq!(doc.notice, Some(DiskNotice::LossyUtf8));
        assert!(doc.handle.text().contains('\u{FFFD}'));
    }

    #[test]
    fn path_from_uri_decodes_local_file_uris_and_rejects_remote_schemes() {
        assert_eq!(
            path_from_uri("file:///home/user/My%20Notes/caf%C3%A9.txt"),
            Some(PathBuf::from("/home/user/My Notes/café.txt"))
        );
        assert_eq!(
            path_from_uri("file://localhost/tmp/test.rs"),
            Some(PathBuf::from("/tmp/test.rs"))
        );
        assert_eq!(path_from_uri("https://example.com/a.txt"), None);
        assert_eq!(path_from_uri("file://remote-host/tmp/a.txt"), None);
        assert_eq!(path_from_uri(""), None);
    }

    #[test]
    fn dismissed_disk_notice_stays_hidden_until_file_changes_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dismiss.txt");
        fs::write(&path, "v1").unwrap();
        let config = Config::default();

        let mut doc = Document::open_path(DocumentId(1), path.clone(), &config).unwrap();
        thread::sleep(Duration::from_millis(20));
        fs::write(&path, "v2-changed").unwrap();
        assert!(doc.check_disk_change());
        assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));

        assert!(doc.dismiss_notice());
        assert_eq!(doc.notice, None);
        assert!(!doc.check_disk_change());
        assert_eq!(doc.notice, None);

        thread::sleep(Duration::from_millis(20));
        fs::write(&path, "v3-changed-again").unwrap();
        assert!(doc.check_disk_change());
        assert_eq!(doc.notice, Some(DiskNotice::ExternallyModified));
    }
}
