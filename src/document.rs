//! Document state: text buffer, file path, encoding, syntax highlighter,
//! external disk-change tracking, and per-tab find/replace state.

use std::{
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

use meridian_toolkit::{CodeEditorHandle, CodeMatch, CodePos, LineEnding};
use thiserror::Error;

use crate::{
    config::Config,
    search::{self, SearchParams},
    syntax::{SyntectHighlighter, is_makefile_path},
    tr,
};

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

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
}

impl Document {
    pub fn new_empty(id: DocumentId, config: &Config) -> Self {
        let handle = CodeEditorHandle::new();
        let highlighter = Rc::new(SyntectHighlighter::for_document(None, None));
        let doc = Self {
            id,
            path: None,
            handle,
            highlighter,
            encoding: FileEncoding::Utf8,
            disk_stamp: None,
            notice: None,
            search: DocumentSearch::default(),
        };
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
        let highlighter = Rc::new(SyntectHighlighter::for_document(
            Some(&path),
            first_line.as_deref(),
        ));
        let doc = Self {
            id,
            path: Some(path),
            handle,
            highlighter,
            encoding,
            disk_stamp,
            notice,
            search: DocumentSearch::default(),
        };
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
        self.disk_stamp = DiskStamp::read(&dest).ok().flatten();
        self.notice = None;
        if saving_to_new_path {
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

    /// Checks whether the backing file changed or disappeared on disk and updates `self.notice`.
    pub fn check_disk_change(&mut self) -> bool {
        let (Some(path), Some(known)) = (&self.path, self.disk_stamp) else {
            return false;
        };
        let Ok(current) = DiskStamp::read(path) else {
            return false;
        };
        let next = match current {
            Some(stamp) if stamp == known => None,
            Some(_) if self.handle.is_modified() => Some(DiskNotice::ExternallyModifiedUnsaved),
            Some(_) => Some(DiskNotice::ExternallyModified),
            None => Some(DiskNotice::DeletedOnDisk),
        };
        if next.is_some() && self.notice != next {
            self.notice = next;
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

    pub fn refresh_highlighter_if_changed(&mut self) {
        let first_line = self.handle.line(0);
        let detected =
            crate::syntax::detect_syntax_name(self.path.as_deref(), first_line.as_deref());
        if detected != self.highlighter.syntax_name() {
            self.highlighter = Rc::new(SyntectHighlighter::for_document(
                self.path.as_deref(),
                first_line.as_deref(),
            ));
            self.handle.invalidate_highlights();
        }
    }

    pub fn is_blank(&self) -> bool {
        self.path.is_none() && self.handle.is_empty() && !self.handle.is_modified()
    }

    pub fn is_modified(&self) -> bool {
        self.handle.is_modified()
    }

    pub fn title(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || tr!("untitled-document"),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    pub fn folder(&self) -> String {
        let Some(parent) = self.path.as_deref().and_then(Path::parent) else {
            return String::new();
        };
        if parent.as_os_str().is_empty() {
            return String::new();
        }
        shorten_home(parent, &meridian_dirs::home())
    }

    pub fn tooltip(&self) -> String {
        self.path
            .as_deref()
            .map_or_else(String::new, |path| path.display().to_string())
    }

    pub fn line_ending_label(&self) -> &'static str {
        match self.handle.line_ending() {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        }
    }

    pub fn refresh_search(&mut self) {
        let version = self.handle.version();
        let outcome = self
            .handle
            .with_buffer(|buffer| search::find_all(buffer, &self.search.params));
        self.search.matches = outcome.matches;
        self.search.regex_error = outcome.regex_error;
        self.search.buffer_version = version;
        self.search.active_match =
            search::active_match_index(&self.search.matches, self.handle.selection());
    }

    pub fn sync_search_selection(&mut self) {
        if !self.search.open {
            return;
        }
        if self.search.buffer_version == self.handle.version() {
            self.search.active_match =
                search::active_match_index(&self.search.matches, self.handle.selection());
        } else {
            self.refresh_search();
        }
    }

    pub fn select_match_at(&mut self, index: usize) {
        let Some(found) = self.search.matches.get(index).copied() else {
            return;
        };
        self.handle.set_selection(found.start, found.end);
        self.search.active_match = Some(index);
    }

    pub fn find_next(&mut self) {
        self.sync_search_selection();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::next_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn find_previous(&mut self) {
        self.sync_search_selection();
        let cursor = self.handle.cursor();
        let selection = self.handle.selection();
        if let Some(index) = search::prev_match_index(&self.search.matches, cursor, selection) {
            self.select_match_at(index);
        }
    }

    pub fn replace_current(&mut self) {
        self.sync_search_selection();
        if let Some(index) = self.search.active_match
            && let Some(target) = self.search.matches.get(index).copied()
            && let Some(end) = search::replace_match(
                &self.handle,
                target,
                &self.search.replacement,
                &self.search.params,
            )
        {
            self.handle.set_cursor(end.line, end.col);
            self.refresh_search();
            self.find_next();
            return;
        }
        self.find_next();
    }

    pub fn replace_all(&mut self) -> usize {
        self.sync_search_selection();
        let count = search::replace_all_matches(
            &self.handle,
            &self.search.matches,
            &self.search.replacement,
            &self.search.params,
        );
        self.refresh_search();
        count
    }

    pub fn cursor_pos(&self) -> CodePos {
        self.handle.cursor()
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
}
