//! Chord application state, multi-window and multi-tab lifecycle, file I/O
//! workflows, shortcuts, and `meridian_toolkit::App` implementation.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use meridian_toolkit::{files, prelude::*, subscription};

use crate::{
    config::{Config, ZOOM_STEP, clamp_zoom},
    document::{Document, DocumentId, SaveOutcome, parse_line_col},
    preferences::preferences_dialog,
    tr, views,
};

const DISK_POLL_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Default)]
pub struct GoToLineState {
    pub input: String,
}

#[derive(Debug, Clone, Copy)]
pub enum PendingClose {
    Tab(DocumentId),
    OtherTabs(DocumentId),
    Window,
    QuitAll,
}

#[derive(Debug, Clone)]
pub struct OverwriteConfirm {
    pub doc_id: DocumentId,
    pub file_name: String,
    pub resume_close: Option<PendingClose>,
}

pub struct EditorWindow {
    pub id: WindowId,
    pub tabs: Vec<Document>,
    pub active_tab: usize,
    pub width: f32,
    pub go_to_line: Option<GoToLineState>,
    pub pending_close: Option<PendingClose>,
    pub pending_overwrite: Option<OverwriteConfirm>,
}

impl EditorWindow {
    fn new(id: WindowId, initial_doc: Document, width: f32) -> Self {
        Self {
            id,
            tabs: vec![initial_doc],
            active_tab: 0,
            width,
            go_to_line: None,
            pending_close: None,
            pending_overwrite: None,
        }
    }

    pub fn active_document(&self) -> Option<&Document> {
        self.tabs.get(self.active_tab)
    }

    pub fn active_document_mut(&mut self) -> Option<&mut Document> {
        self.tabs.get_mut(self.active_tab)
    }

    fn doc_index(&self, doc_id: DocumentId) -> Option<usize> {
        self.tabs.iter().position(|doc| doc.id == doc_id)
    }

    fn document_mut(&mut self, doc_id: DocumentId) -> Option<&mut Document> {
        self.tabs.iter_mut().find(|doc| doc.id == doc_id)
    }

    fn select_clamped(&mut self, index: usize) {
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else {
            self.active_tab = index.min(self.tabs.len() - 1);
        }
    }

    fn unsaved_ids_for(&self, pending: &PendingClose) -> Vec<DocumentId> {
        match pending {
            PendingClose::Tab(doc_id) => self
                .tabs
                .iter()
                .filter(|doc| doc.id == *doc_id && doc.is_modified())
                .map(|doc| doc.id)
                .collect(),
            PendingClose::OtherTabs(keep_id) => self
                .tabs
                .iter()
                .filter(|doc| doc.id != *keep_id && doc.is_modified())
                .map(|doc| doc.id)
                .collect(),
            PendingClose::Window | PendingClose::QuitAll => self
                .tabs
                .iter()
                .filter(|doc| doc.is_modified())
                .map(|doc| doc.id)
                .collect(),
        }
    }

    fn unsaved_names(&self, pending: &PendingClose) -> Vec<String> {
        let ids = self.unsaved_ids_for(pending);
        self.tabs
            .iter()
            .filter(|doc| ids.contains(&doc.id))
            .map(Document::title)
            .collect()
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    OpenTargets(Vec<OpenTarget>),
    ChooseFiles(WindowId),
    FilesChosen(WindowId, Result<Vec<PathBuf>, String>),
    NewTab(WindowId),
    NewWindow,
    SelectTab(WindowId, usize),
    NextTab(WindowId),
    PreviousTab(WindowId),
    RequestCloseTab(WindowId, usize),
    RequestCloseActiveTab(WindowId),
    RequestCloseOtherTabs(WindowId, usize),
    MoveTabToNewWindow(WindowId, usize),
    RequestCloseWindow(WindowId),
    RequestQuit,
    CancelPendingClose(WindowId),
    DiscardPendingClose(WindowId),
    SavePendingClose(WindowId),
    SaveActive(WindowId, bool),
    SavePathChosen(
        WindowId,
        DocumentId,
        Option<PendingClose>,
        Result<Option<PathBuf>, String>,
    ),
    ConfirmOverwrite(WindowId),
    CancelOverwrite(WindowId),
    ReloadActive(WindowId),
    DismissNotice(WindowId),
    CheckDiskChanges,
    BufferChanged(WindowId, DocumentId),
    CursorMoved(WindowId, DocumentId),
    ShowFind(WindowId, bool),
    CloseSearch(WindowId),
    ToggleReplaceBar(WindowId),
    SearchQueryChanged(WindowId, String),
    ReplaceTextChanged(WindowId, String),
    ToggleSearchCase(WindowId),
    ToggleSearchWholeWord(WindowId),
    ToggleSearchRegex(WindowId),
    FindNext(WindowId),
    FindPrevious(WindowId),
    ReplaceOne(WindowId),
    ReplaceAll(WindowId),
    ShowGoToLine(WindowId),
    GoToLineInput(WindowId, String),
    GoToLineConfirm(WindowId),
    GoToLineDismiss(WindowId),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenPreferences(WindowId),
    ClosePreferences,
    FontSearchChanged(String),
    SetFontFamily(Option<String>),
    SetFontSize(f32),
    ToggleLineNumbers,
    ToggleHighlightCurrentLine,
    ToggleWordWrap,
    ToggleShadeAlternateLines,
    SetTabWidth(usize),
    ToggleInsertSpaces,
    ToggleAutoIndent,
    WindowGeometryChanged(WindowId, WindowGeometry),
}

pub struct ChordApp {
    sender: Sender<Message>,
    config: Config,
    persist_config: bool,
    zoom: f32,
    windows: Vec<EditorWindow>,
    next_window_id: u64,
    next_doc_id: u64,
    preferences_window: Option<WindowId>,
    font_search: String,
    font_catalog_override: Option<Vec<FontFamilyInfo>>,
}

impl ChordApp {
    pub fn new(sender: Sender<Message>, config: Config, persist_config: bool) -> Self {
        let initial_width = config.window_width as f32;
        let first_doc = Document::new_empty(DocumentId(1), &config);
        let main_window = EditorWindow::new(WindowId(1), first_doc, initial_width);
        Self {
            sender,
            config,
            persist_config,
            zoom: 1.0,
            windows: vec![main_window],
            next_window_id: 2,
            next_doc_id: 2,
            preferences_window: None,
            font_search: String::new(),
            font_catalog_override: None,
        }
    }

    #[cfg(test)]
    pub fn with_test_fonts(mut self, families: Vec<FontFamilyInfo>) -> Self {
        self.font_catalog_override = Some(families);
        self
    }

    #[cfg(test)]
    pub fn config(&self) -> &Config {
        &self.config
    }

    #[cfg(test)]
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    #[cfg(test)]
    pub fn main_window(&self) -> &EditorWindow {
        &self.windows[0]
    }

    fn alloc_doc_id(&mut self) -> DocumentId {
        let id = DocumentId(self.next_doc_id);
        self.next_doc_id += 1;
        id
    }

    fn alloc_window_id(&mut self) -> WindowId {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        id
    }

    fn window_index(&self, win_id: WindowId) -> Option<usize> {
        self.windows.iter().position(|win| win.id == win_id)
    }

    fn window_mut(&mut self, win_id: WindowId) -> Option<&mut EditorWindow> {
        self.windows.iter_mut().find(|win| win.id == win_id)
    }

    fn main_window_id(&self) -> WindowId {
        self.windows[0].id
    }

    fn persist_if_enabled(&self) {
        if self.persist_config {
            self.config.save();
        }
    }

    fn sync_all_documents_to_config(&self) {
        for window in &self.windows {
            for doc in &window.tabs {
                doc.apply_editor_settings(&self.config);
            }
        }
    }

    fn focus_active_editor(&self, win_id: WindowId) {
        if let Some(win) = self.windows.iter().find(|win| win.id == win_id)
            && let Some(doc) = win.active_document()
        {
            self.sender.focus(("editor", doc.id.0));
        }
    }

    fn open_targets(&mut self, targets: Vec<OpenTarget>) {
        let paths: Vec<PathBuf> = targets
            .into_iter()
            .filter_map(|target| match target {
                OpenTarget::Path(path) => Some(path),
                OpenTarget::Uri(_) => None,
            })
            .collect();
        if paths.is_empty() {
            return;
        }
        let target_window = self.main_window_id();
        self.open_paths(target_window, paths);
    }

    fn find_open_path(&self, candidate: &Path) -> Option<(WindowId, usize)> {
        let normalized = normalize_path(candidate);
        for window in &self.windows {
            for (idx, doc) in window.tabs.iter().enumerate() {
                if let Some(existing) = &doc.path
                    && normalize_path(existing) == normalized
                {
                    return Some((window.id, idx));
                }
            }
        }
        None
    }

    fn open_paths(&mut self, win_id: WindowId, paths: Vec<PathBuf>) {
        let mut focus_win = None;
        for path in paths {
            if let Some((existing_win, existing_idx)) = self.find_open_path(&path) {
                if let Some(win) = self.window_mut(existing_win) {
                    win.active_tab = existing_idx;
                    if let Some(doc) = win.active_document_mut() {
                        doc.check_disk_change();
                    }
                }
                focus_win = Some(existing_win);
                continue;
            }

            let doc_id = self.alloc_doc_id();
            match Document::open_path(doc_id, path.clone(), &self.config) {
                Ok(doc) => {
                    if let Some(win) = self.window_mut(win_id) {
                        if win.active_document().is_some_and(Document::is_blank) {
                            let active = win.active_tab;
                            win.tabs[active] = doc;
                        } else {
                            win.tabs.push(doc);
                            win.active_tab = win.tabs.len() - 1;
                        }
                    }
                    focus_win = Some(win_id);
                }
                Err(error) => {
                    let name = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    self.sender.toast(tr!(
                        "error-open-file",
                        name = name,
                        reason = error.to_string()
                    ));
                }
            }
        }
        if let Some(target_win) = focus_win {
            self.focus_active_editor(target_win);
        }
    }

    fn spawn_file_open_dialog(&self, win_id: WindowId) {
        let folder = self
            .windows
            .iter()
            .find(|win| win.id == win_id)
            .and_then(|win| win.active_document())
            .and_then(|doc| doc.path.as_deref())
            .and_then(Path::parent)
            .map(Path::to_owned);
        let mut asked = files::Asked::new(tr!("dialog-open-files"))
            .multiple(true)
            .filter(tr!("dialog-filter-text"), ["text/plain"])
            .filter(tr!("dialog-filter-all"), ["*"]);
        if let Some(dir) = folder {
            asked = asked.current_folder(dir);
        }
        let sender = self.sender.clone();
        meridian_loop::Task::start(async move {
            let outcome = files::open(asked).await.map_err(|error| error.to_string());
            sender.send(Message::FilesChosen(win_id, outcome));
        })
        .detach();
    }

    fn spawn_save_as_dialog(
        &self,
        win_id: WindowId,
        doc_id: DocumentId,
        resume_close: Option<PendingClose>,
    ) {
        let Some(win) = self.windows.iter().find(|win| win.id == win_id) else {
            return;
        };
        let Some(doc) = win.tabs.iter().find(|doc| doc.id == doc_id) else {
            return;
        };
        let mut saving = files::Saving::new(tr!("dialog-save-as"), doc.title());
        if let Some(dir) = doc.path.as_deref().and_then(Path::parent) {
            saving = saving.folder(dir.to_owned());
        }
        let sender = self.sender.clone();
        meridian_loop::Task::start(async move {
            let outcome = files::save(saving).await.map_err(|error| error.to_string());
            sender.send(Message::SavePathChosen(
                win_id,
                doc_id,
                resume_close,
                outcome,
            ));
        })
        .detach();
    }

    fn new_tab(&mut self, win_id: WindowId) {
        let doc_id = self.alloc_doc_id();
        let doc = Document::new_empty(doc_id, &self.config);
        if let Some(win) = self.window_mut(win_id) {
            win.tabs.push(doc);
            win.active_tab = win.tabs.len() - 1;
        }
        self.focus_active_editor(win_id);
    }

    fn new_window(&mut self) {
        let win_id = self.alloc_window_id();
        let doc_id = self.alloc_doc_id();
        let doc = Document::new_empty(doc_id, &self.config);
        self.windows.push(EditorWindow::new(
            win_id,
            doc,
            self.config.window_width as f32,
        ));
    }

    fn move_tab_to_new_window(&mut self, win_id: WindowId, tab_idx: usize) {
        let Some(win_pos) = self.window_index(win_id) else {
            return;
        };
        if self.windows[win_pos].tabs.len() <= 1 || tab_idx >= self.windows[win_pos].tabs.len() {
            return;
        }
        let moved = self.windows[win_pos].tabs.remove(tab_idx);
        let next_active = self.windows[win_pos].active_tab;
        self.windows[win_pos].select_clamped(next_active);

        let next_win_id = self.alloc_window_id();
        self.windows.push(EditorWindow::new(
            next_win_id,
            moved,
            self.config.window_width as f32,
        ));
    }

    fn request_close_tab(&mut self, win_id: WindowId, idx: usize) {
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(doc) = win.tabs.get(idx) else {
            return;
        };
        let doc_id = doc.id;
        if doc.is_modified() {
            win.active_tab = idx;
            win.pending_close = Some(PendingClose::Tab(doc_id));
        } else {
            self.finish_close_action(win_id, PendingClose::Tab(doc_id));
        }
    }

    fn request_close_other_tabs(&mut self, win_id: WindowId, keep_idx: usize) {
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(keep_id) = win.tabs.get(keep_idx).map(|doc| doc.id) else {
            return;
        };
        let pending = PendingClose::OtherTabs(keep_id);
        if win.unsaved_ids_for(&pending).is_empty() {
            self.finish_close_action(win_id, pending);
        } else {
            win.pending_close = Some(pending);
        }
    }

    fn request_close_window(&mut self, win_id: WindowId) {
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        if win.unsaved_ids_for(&PendingClose::Window).is_empty() {
            self.finish_close_action(win_id, PendingClose::Window);
        } else {
            win.pending_close = Some(PendingClose::Window);
        }
    }

    fn request_quit(&mut self) {
        let first_unsaved = self
            .windows
            .iter()
            .find(|win| !win.unsaved_ids_for(&PendingClose::QuitAll).is_empty())
            .map(|win| win.id);
        if let Some(win_id) = first_unsaved {
            if let Some(win) = self.window_mut(win_id) {
                win.pending_close = Some(PendingClose::QuitAll);
            }
        } else {
            self.sender.close();
            self.sender.quit();
        }
    }

    fn finish_close_action(&mut self, win_id: WindowId, action: PendingClose) {
        match action {
            PendingClose::Tab(doc_id) => {
                if let Some(win) = self.window_mut(win_id)
                    && let Some(idx) = win.doc_index(doc_id)
                {
                    win.tabs.remove(idx);
                    win.select_clamped(idx);
                }
                self.focus_active_editor(win_id);
            }
            PendingClose::OtherTabs(keep_id) => {
                if let Some(win) = self.window_mut(win_id) {
                    win.tabs.retain(|doc| doc.id == keep_id);
                    win.active_tab = 0;
                }
                self.focus_active_editor(win_id);
            }
            PendingClose::Window => {
                if let Some(pos) = self.window_index(win_id) {
                    if pos == 0 {
                        if self.windows.len() > 1 {
                            self.windows.remove(0);
                        } else {
                            self.sender.close();
                        }
                    } else {
                        self.windows.remove(pos);
                        self.sender.close_window(win_id);
                    }
                }
            }
            PendingClose::QuitAll => {
                if let Some(win) = self.window_mut(win_id) {
                    for doc in &win.tabs {
                        doc.handle.mark_saved();
                    }
                }
                self.request_quit();
            }
        }
    }

    fn save_pending_close(&mut self, win_id: WindowId) {
        let Some(pending) = self
            .window_mut(win_id)
            .and_then(|win| win.pending_close.take())
        else {
            return;
        };
        self.continue_saving_pending(win_id, pending);
    }

    fn continue_saving_pending(&mut self, win_id: WindowId, pending: PendingClose) {
        let unsaved_ids = match self.windows.iter().find(|win| win.id == win_id) {
            Some(win) => win.unsaved_ids_for(&pending),
            None => return,
        };
        for doc_id in unsaved_ids {
            let needs_path = self
                .windows
                .iter()
                .find(|win| win.id == win_id)
                .and_then(|win| win.tabs.iter().find(|doc| doc.id == doc_id))
                .is_some_and(|doc| doc.path.is_none());
            if needs_path {
                if let Some(win) = self.window_mut(win_id)
                    && let Some(idx) = win.doc_index(doc_id)
                {
                    win.active_tab = idx;
                }
                self.spawn_save_as_dialog(win_id, doc_id, Some(pending));
                return;
            }
            if !self.save_document(win_id, doc_id, None, false, Some(pending)) {
                return;
            }
        }
        self.finish_close_action(win_id, pending);
    }

    fn save_active(&mut self, win_id: WindowId, save_as: bool) {
        let Some((doc_id, has_path)) = self
            .windows
            .iter()
            .find(|win| win.id == win_id)
            .and_then(|win| win.active_document())
            .map(|doc| (doc.id, doc.path.is_some()))
        else {
            return;
        };
        if save_as || !has_path {
            self.spawn_save_as_dialog(win_id, doc_id, None);
        } else {
            let _ = self.save_document(win_id, doc_id, None, false, None);
        }
    }

    fn save_document(
        &mut self,
        win_id: WindowId,
        doc_id: DocumentId,
        target: Option<PathBuf>,
        force_overwrite: bool,
        resume_close: Option<PendingClose>,
    ) -> bool {
        let config = self.config.clone();
        let Some(win) = self.window_mut(win_id) else {
            return false;
        };
        let Some(doc) = win.document_mut(doc_id) else {
            return false;
        };
        let display_name = target
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| doc.title(), |name| name.to_string_lossy().into_owned());
        match doc.save_to_disk(target, force_overwrite, &config) {
            Ok(SaveOutcome::Saved) => true,
            Ok(SaveOutcome::NeedsOverwriteConfirm) => {
                win.pending_overwrite = Some(OverwriteConfirm {
                    doc_id,
                    file_name: display_name,
                    resume_close,
                });
                false
            }
            Err(error) => {
                self.sender.toast(tr!(
                    "error-save-file",
                    name = display_name,
                    reason = error.to_string()
                ));
                false
            }
        }
    }

    fn show_find(&mut self, win_id: WindowId, replace: bool) {
        let mut focus_replace = false;
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.active_document_mut()
        {
            if let Some(selected) = doc.handle.selected_text()
                && !selected.contains('\n')
                && !selected.is_empty()
            {
                doc.search.params.query = selected;
            }
            doc.search.open = true;
            doc.search.replace_open = replace;
            doc.refresh_search();
            focus_replace = replace && !doc.search.params.query.is_empty();
        }
        let target = if focus_replace {
            ("replace-entry", win_id.0)
        } else {
            ("find-entry", win_id.0)
        };
        self.sender.focus(target);
    }

    fn set_search_query(&mut self, win_id: WindowId, text: String) {
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(doc) = win.active_document_mut() else {
            return;
        };
        doc.search.params.query = text;
        doc.refresh_search();
        if !doc.search.matches.is_empty() {
            let cursor = doc.handle.cursor();
            let selection = doc.handle.selection().map(|(start, _)| (start, start));
            if let Some(idx) =
                crate::search::next_match_index(&doc.search.matches, cursor, selection)
            {
                doc.select_match_at(idx);
            }
        }
    }

    fn update_active_search(&mut self, win_id: WindowId, apply: impl FnOnce(&mut Document)) {
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.active_document_mut()
        {
            apply(doc);
        }
    }

    fn update_search(&mut self, message: Message) {
        match message {
            Message::ShowFind(win_id, replace) => self.show_find(win_id, replace),
            Message::CloseSearch(win_id) => {
                self.update_active_search(win_id, |doc| {
                    doc.search.open = false;
                    doc.search.replace_open = false;
                });
                self.focus_active_editor(win_id);
            }
            Message::ToggleReplaceBar(win_id) => {
                let mut focus_replace = false;
                self.update_active_search(win_id, |doc| {
                    doc.search.replace_open = !doc.search.replace_open;
                    focus_replace = doc.search.replace_open && !doc.search.params.query.is_empty();
                });
                if focus_replace {
                    self.sender.focus(("replace-entry", win_id.0));
                }
            }
            Message::SearchQueryChanged(win_id, text) => self.set_search_query(win_id, text),
            Message::ReplaceTextChanged(win_id, text) => {
                self.update_active_search(win_id, |doc| doc.search.replacement = text);
            }
            Message::ToggleSearchCase(win_id) => {
                self.update_active_search(win_id, |doc| {
                    doc.search.params.case_sensitive = !doc.search.params.case_sensitive;
                    doc.refresh_search();
                });
            }
            Message::ToggleSearchWholeWord(win_id) => {
                self.update_active_search(win_id, |doc| {
                    doc.search.params.whole_word = !doc.search.params.whole_word;
                    doc.refresh_search();
                });
            }
            Message::ToggleSearchRegex(win_id) => {
                self.update_active_search(win_id, |doc| {
                    doc.search.params.regex = !doc.search.params.regex;
                    doc.refresh_search();
                });
            }
            Message::FindNext(win_id) => self.update_active_search(win_id, Document::find_next),
            Message::FindPrevious(win_id) => {
                self.update_active_search(win_id, Document::find_previous);
            }
            Message::ReplaceOne(win_id) => {
                self.update_active_search(win_id, Document::replace_current);
            }
            Message::ReplaceAll(win_id) => {
                self.update_active_search(win_id, |doc| {
                    let _ = doc.replace_all();
                });
            }
            _ => {}
        }
    }

    fn update_preferences(&mut self, message: Message) {
        match message {
            Message::OpenPreferences(win_id) => self.preferences_window = Some(win_id),
            Message::ClosePreferences => {
                self.preferences_window = None;
                self.font_search.clear();
            }
            Message::FontSearchChanged(query) => self.font_search = query,
            Message::SetFontFamily(family) => {
                self.config.font_family = family
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty());
                self.font_search.clear();
                self.persist_if_enabled();
            }
            Message::SetFontSize(points) => {
                self.config.font_size = points;
                self.config = self.config.clone().sanitized();
                self.persist_if_enabled();
            }
            Message::ZoomIn => self.zoom = clamp_zoom(self.zoom + ZOOM_STEP),
            Message::ZoomOut => self.zoom = clamp_zoom(self.zoom - ZOOM_STEP),
            Message::ZoomReset => self.zoom = 1.0,
            other => self.update_editor_option(&other),
        }
    }

    fn update_editor_option(&mut self, message: &Message) {
        match *message {
            Message::ToggleLineNumbers => {
                self.config.show_line_numbers = !self.config.show_line_numbers;
            }
            Message::ToggleHighlightCurrentLine => {
                self.config.highlight_current_line = !self.config.highlight_current_line;
            }
            Message::ToggleWordWrap => self.config.word_wrap = !self.config.word_wrap,
            Message::ToggleShadeAlternateLines => {
                self.config.shade_alternate_lines = !self.config.shade_alternate_lines;
            }
            Message::SetTabWidth(width) => {
                self.config.tab_width = width;
                self.config = self.config.clone().sanitized();
                self.sync_all_documents_to_config();
            }
            Message::ToggleInsertSpaces => {
                self.config.insert_spaces = !self.config.insert_spaces;
                self.sync_all_documents_to_config();
            }
            Message::ToggleAutoIndent => {
                self.config.auto_indent = !self.config.auto_indent;
                self.sync_all_documents_to_config();
            }
            _ => return,
        }
        self.persist_if_enabled();
    }

    fn update_go_to_line(&mut self, message: Message) {
        match message {
            Message::ShowGoToLine(win_id) => {
                if let Some(win) = self.window_mut(win_id)
                    && let Some(doc) = win.active_document()
                {
                    let (line, _) = doc.handle.cursor_line_col();
                    win.go_to_line = Some(GoToLineState {
                        input: line.to_string(),
                    });
                }
            }
            Message::GoToLineInput(win_id, text) => {
                if let Some(win) = self.window_mut(win_id)
                    && let Some(state) = &mut win.go_to_line
                {
                    state.input = text;
                }
            }
            Message::GoToLineConfirm(win_id) => {
                let target = self
                    .window_mut(win_id)
                    .and_then(|win| win.go_to_line.take())
                    .and_then(|state| parse_line_col(&state.input));
                if let Some((line, col)) = target
                    && let Some(win) = self.window_mut(win_id)
                    && let Some(doc) = win.active_document()
                {
                    doc.handle.go_to_line(line, col.unwrap_or(1));
                }
                self.focus_active_editor(win_id);
            }
            Message::GoToLineDismiss(win_id) => {
                if let Some(win) = self.window_mut(win_id) {
                    win.go_to_line = None;
                }
                self.focus_active_editor(win_id);
            }
            _ => {}
        }
    }

    fn build_window_page(&self, window: &EditorWindow) -> Page<Message> {
        let win_id = window.id;
        let content = views::build_editor_area(window, &self.config, self.zoom);
        let mut page = Page::new(content)
            .leading(
                icon_button("document-open-symbolic", tr!("action-open"))
                    .on_press(Message::ChooseFiles(win_id)),
            )
            .leading(
                icon_button("document-new-symbolic", tr!("action-new-document"))
                    .on_press(Message::NewTab(win_id)),
            );

        if let Some(doc) = window.active_document() {
            let page_title = if window.tabs.len() == 1 && doc.is_modified() {
                format!("• {}", doc.title())
            } else {
                doc.title()
            };
            page = page.title(page_title);
            let folder = doc.folder();
            if !folder.is_empty() {
                page = page.subtitle(folder);
            }
            page = page
                .action(
                    icon_button("document-save-symbolic", tr!("action-save"))
                        .on_press(Message::SaveActive(win_id, false)),
                )
                .action(
                    icon_button("edit-find-symbolic", tr!("action-find"))
                        .on_press(Message::ShowFind(win_id, false)),
                );
        } else {
            page = page.title(tr!("app-name"));
        }

        if let Some(pinned) = views::build_pinned_header(window) {
            page = page.pinned(pinned);
        }
        page
    }

    fn build_window_body(&self, win_index: usize) -> Body<Message> {
        let window = &self.windows[win_index];
        let win_id = window.id;
        let has_doc = window.active_document().is_some();
        let page = self.build_window_page(window);

        let window_title = window.active_document().map_or_else(
            || tr!("app-name"),
            |doc| {
                if doc.is_modified() {
                    format!("• {}", doc.title())
                } else {
                    doc.title()
                }
            },
        );

        let body = Body::page(page)
            .window_title(window_title)
            .menu(self.build_window_menu(win_id, has_doc))
            .on_close(Message::RequestCloseWindow(win_id))
            .over(self.build_window_overlays(window));

        attach_shortcuts(body, win_id)
            .on_window_change(move |geom| Message::WindowGeometryChanged(win_id, geom))
    }

    fn build_window_menu(&self, win_id: WindowId, has_doc: bool) -> Vec<Vec<MenuItem<Message>>> {
        let mut file_section = vec![
            MenuItem::new(tr!("action-new-window"), Message::NewWindow)
                .shortcut("<Control><Shift>n"),
            MenuItem::new(tr!("action-open-ellipsis"), Message::ChooseFiles(win_id))
                .shortcut("<Control>o"),
        ];
        if has_doc {
            file_section.push(
                MenuItem::new(tr!("action-save-as"), Message::SaveActive(win_id, true))
                    .shortcut("<Control><Shift>s"),
            );
        }

        let mut sections = vec![file_section];
        if has_doc {
            sections.push(vec![
                MenuItem::new(tr!("action-find-replace"), Message::ShowFind(win_id, true))
                    .shortcut("<Control>h"),
                MenuItem::new(tr!("action-go-to-line"), Message::ShowGoToLine(win_id))
                    .shortcut("<Control>l"),
            ]);
        }
        sections.push(vec![
            MenuItem::new(tr!("action-wrap-text"), Message::ToggleWordWrap)
                .checked(self.config.word_wrap),
            MenuItem::new(tr!("action-show-line-numbers"), Message::ToggleLineNumbers)
                .checked(self.config.show_line_numbers),
        ]);
        sections.push(vec![
            MenuItem::new(tr!("action-preferences"), Message::OpenPreferences(win_id))
                .shortcut("<Control>comma"),
        ]);
        sections
    }

    fn build_window_overlays(&self, window: &EditorWindow) -> Vec<View<Message>> {
        let mut overlays = Vec::new();
        if self.preferences_window == Some(window.id) {
            overlays.push(preferences_dialog(
                &self.config,
                &self.font_search,
                self.font_catalog_override.as_deref(),
            ));
        }
        if let Some(goto) = &window.go_to_line
            && let Some(doc) = window.active_document()
        {
            let (line, _) = doc.handle.cursor_line_col();
            overlays.push(views::build_go_to_line_dialog(
                window.id,
                goto,
                line,
                doc.handle.line_count(),
            ));
        }
        if let Some(pending) = &window.pending_close {
            let names = window.unsaved_names(pending);
            if !names.is_empty() {
                overlays.push(views::build_unsaved_close_alert(window.id, &names));
            }
        }
        if let Some(confirm) = &window.pending_overwrite {
            overlays.push(views::build_overwrite_alert(window.id, confirm));
        }
        overlays
    }

    fn update_tab_events(&mut self, message: &Message) {
        match *message {
            Message::NewTab(win_id) => self.new_tab(win_id),
            Message::NewWindow => self.new_window(),
            Message::SelectTab(win_id, idx) => self.select_tab(win_id, idx),
            Message::NextTab(win_id) => self.step_tab(win_id, 1),
            Message::PreviousTab(win_id) => self.step_tab(win_id, -1),
            Message::RequestCloseTab(win_id, idx) => self.request_close_tab(win_id, idx),
            Message::RequestCloseActiveTab(win_id) => self.request_close_active_tab(win_id),
            Message::RequestCloseOtherTabs(win_id, idx) => {
                self.request_close_other_tabs(win_id, idx);
            }
            Message::MoveTabToNewWindow(win_id, idx) => {
                self.move_tab_to_new_window(win_id, idx);
            }
            Message::RequestCloseWindow(win_id) => self.request_close_window(win_id),
            Message::RequestQuit => self.request_quit(),
            _ => {}
        }
    }

    fn select_tab(&mut self, win_id: WindowId, idx: usize) {
        if let Some(win) = self.window_mut(win_id) {
            win.select_clamped(idx);
            if let Some(doc) = win.active_document_mut() {
                doc.check_disk_change();
            }
        }
        self.focus_active_editor(win_id);
    }

    fn request_close_active_tab(&mut self, win_id: WindowId) {
        if let Some(active) = self
            .windows
            .iter()
            .find(|win| win.id == win_id)
            .filter(|win| !win.tabs.is_empty())
            .map(|win| win.active_tab)
        {
            self.request_close_tab(win_id, active);
        } else {
            self.request_close_window(win_id);
        }
    }

    fn update_file_events(&mut self, message: Message) {
        match message {
            Message::OpenTargets(targets) => self.open_targets(targets),
            Message::ChooseFiles(win_id) => self.spawn_file_open_dialog(win_id),
            Message::FilesChosen(win_id, Ok(paths)) => self.open_paths(win_id, paths),
            Message::FilesChosen(_, Err(reason))
            | Message::SavePathChosen(_, _, _, Err(reason)) => {
                self.sender.toast(tr!("error-chooser", reason = reason));
            }
            Message::SaveActive(win_id, save_as) => self.save_active(win_id, save_as),
            Message::SavePathChosen(win_id, doc_id, resume_close, Ok(Some(path))) => {
                if self.save_document(win_id, doc_id, Some(path), false, resume_close)
                    && let Some(pending) = resume_close
                {
                    self.continue_saving_pending(win_id, pending);
                }
            }
            Message::ReloadActive(win_id) => self.reload_active(win_id),
            Message::DismissNotice(win_id) => {
                if let Some(win) = self.window_mut(win_id)
                    && let Some(doc) = win.active_document_mut()
                {
                    doc.notice = None;
                }
            }
            Message::CheckDiskChanges => self.poll_disk_changes(),
            other => self.update_confirmation_events(&other),
        }
    }

    fn update_confirmation_events(&mut self, message: &Message) {
        match *message {
            Message::CancelPendingClose(win_id) => {
                if let Some(win) = self.window_mut(win_id) {
                    win.pending_close = None;
                }
            }
            Message::DiscardPendingClose(win_id) => {
                if let Some(pending) = self
                    .window_mut(win_id)
                    .and_then(|win| win.pending_close.take())
                {
                    self.finish_close_action(win_id, pending);
                }
            }
            Message::SavePendingClose(win_id) => self.save_pending_close(win_id),
            Message::ConfirmOverwrite(win_id) => {
                if let Some(confirm) = self
                    .window_mut(win_id)
                    .and_then(|win| win.pending_overwrite.take())
                    && self.save_document(win_id, confirm.doc_id, None, true, None)
                    && let Some(pending) = confirm.resume_close
                {
                    self.continue_saving_pending(win_id, pending);
                }
            }
            Message::CancelOverwrite(win_id) => {
                if let Some(win) = self.window_mut(win_id) {
                    win.pending_overwrite = None;
                }
            }
            _ => {}
        }
    }

    fn poll_disk_changes(&mut self) {
        for win in &mut self.windows {
            if let Some(doc) = win.active_document_mut() {
                doc.check_disk_change();
            }
        }
    }

    fn record_window_geometry(&mut self, win_id: WindowId, geom: &WindowGeometry) {
        if geom.width > 0.0
            && let Some(win) = self.window_mut(win_id)
        {
            win.width = geom.width;
        }
        if win_id != self.main_window_id() {
            return;
        }
        let width = geom.width.round() as u32;
        let height = geom.height.round() as u32;
        let maximized = geom.state.maximized;
        if width == 0 || height == 0 {
            return;
        }
        let changed = self.config.window_maximized != maximized
            || (!maximized
                && (self.config.window_width != width || self.config.window_height != height));
        if changed {
            self.config.window_maximized = maximized;
            if !maximized {
                self.config.window_width = width;
                self.config.window_height = height;
                self.config = self.config.clone().sanitized();
            }
            self.persist_if_enabled();
        }
    }

    fn step_tab(&mut self, win_id: WindowId, delta: isize) {
        if let Some(win) = self.window_mut(win_id)
            && win.tabs.len() > 1
        {
            let count = win.tabs.len();
            let next = if delta >= 0 {
                (win.active_tab + delta.unsigned_abs()) % count
            } else {
                let back = delta.unsigned_abs() % count;
                (win.active_tab + count - back) % count
            };
            win.active_tab = next;
            if let Some(doc) = win.active_document_mut() {
                doc.check_disk_change();
            }
        }
        self.focus_active_editor(win_id);
    }

    fn reload_active(&mut self, win_id: WindowId) {
        let config = self.config.clone();
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(doc) = win.active_document_mut() else {
            return;
        };
        let name = doc.title();
        if let Err(error) = doc.reload_from_disk(&config) {
            self.sender.toast(tr!(
                "error-reload-file",
                name = name,
                reason = error.to_string()
            ));
        }
    }
    fn on_buffer_changed(&mut self, win_id: WindowId, doc_id: DocumentId) {
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.document_mut(doc_id)
        {
            if doc.search.open {
                doc.refresh_search();
            }
            if doc.path.is_none() && doc.cursor_pos().line == 0 {
                doc.refresh_highlighter_if_changed();
            }
        }
    }

    fn on_cursor_moved(&mut self, win_id: WindowId, doc_id: DocumentId) {
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.document_mut(doc_id)
        {
            doc.sync_search_selection();
        }
    }
}

impl Message {
    fn is_search(&self) -> bool {
        matches!(
            self,
            Self::ShowFind(..)
                | Self::CloseSearch(_)
                | Self::ToggleReplaceBar(_)
                | Self::SearchQueryChanged(..)
                | Self::ReplaceTextChanged(..)
                | Self::ToggleSearchCase(_)
                | Self::ToggleSearchWholeWord(_)
                | Self::ToggleSearchRegex(_)
                | Self::FindNext(_)
                | Self::FindPrevious(_)
                | Self::ReplaceOne(_)
                | Self::ReplaceAll(_)
        )
    }

    fn is_preference(&self) -> bool {
        matches!(
            self,
            Self::OpenPreferences(_)
                | Self::ClosePreferences
                | Self::FontSearchChanged(_)
                | Self::SetFontFamily(_)
                | Self::SetFontSize(_)
                | Self::ToggleLineNumbers
                | Self::ToggleHighlightCurrentLine
                | Self::ToggleWordWrap
                | Self::ToggleShadeAlternateLines
                | Self::SetTabWidth(_)
                | Self::ToggleInsertSpaces
                | Self::ToggleAutoIndent
                | Self::ZoomIn
                | Self::ZoomOut
                | Self::ZoomReset
        )
    }

    fn is_go_to_line(&self) -> bool {
        matches!(
            self,
            Self::ShowGoToLine(_)
                | Self::GoToLineInput(..)
                | Self::GoToLineConfirm(_)
                | Self::GoToLineDismiss(_)
        )
    }

    fn is_tab_event(&self) -> bool {
        matches!(
            self,
            Self::NewTab(_)
                | Self::NewWindow
                | Self::SelectTab(..)
                | Self::NextTab(_)
                | Self::PreviousTab(_)
                | Self::RequestCloseTab(..)
                | Self::RequestCloseActiveTab(_)
                | Self::RequestCloseOtherTabs(..)
                | Self::MoveTabToNewWindow(..)
                | Self::RequestCloseWindow(_)
                | Self::RequestQuit
        )
    }
}

impl App for ChordApp {
    type Message = Message;

    fn update(&mut self, message: Message) {
        match message {
            Message::BufferChanged(win_id, doc_id) => self.on_buffer_changed(win_id, doc_id),
            Message::CursorMoved(win_id, doc_id) => self.on_cursor_moved(win_id, doc_id),
            Message::WindowGeometryChanged(win_id, geom) => {
                self.record_window_geometry(win_id, &geom);
            }
            msg if msg.is_search() => self.update_search(msg),
            msg if msg.is_preference() => self.update_preferences(msg),
            msg if msg.is_go_to_line() => self.update_go_to_line(msg),
            msg if msg.is_tab_event() => self.update_tab_events(&msg),
            other => self.update_file_events(other),
        }
    }

    fn body(&self, _cx: &Context) -> Body<Message> {
        self.build_window_body(0)
    }

    fn windows(&self) -> Vec<ExtraWindow<Message>> {
        self.windows
            .iter()
            .enumerate()
            .skip(1)
            .map(|(index, win)| {
                let win_id = win.id;
                let title = win
                    .active_document()
                    .map_or_else(|| tr!("app-name"), Document::title);
                let body = self.build_window_body(index);
                ExtraWindow::new(win_id, title, move |_cx| body)
                    .size(self.config.window_width, self.config.window_height)
                    .min_size(360, 294)
                    .independent()
            })
            .collect()
    }

    fn subscriptions(&self, _cx: &Context) -> Vec<Subscription<Message>> {
        let has_backed_file = self
            .windows
            .iter()
            .any(|win| win.active_document().is_some_and(|doc| doc.path.is_some()));
        if has_backed_file {
            vec![subscription::every(DISK_POLL_INTERVAL).map(|_| Message::CheckDiskChanges)]
        } else {
            Vec::new()
        }
    }
}

fn attach_shortcuts(body: Body<Message>, win_id: WindowId) -> Body<Message> {
    let body = attach_document_shortcuts(body, win_id);
    let body = attach_editing_shortcuts(body, win_id);
    attach_view_and_window_shortcuts(body, win_id)
}

fn attach_document_shortcuts(body: Body<Message>, win_id: WindowId) -> Body<Message> {
    let docs = tr!("shortcuts-documents");
    body.shortcut_in(
        &docs,
        tr!("action-new-document"),
        "<Control>t",
        Message::NewTab(win_id),
    )
    .shortcut("<Control>n", Message::NewTab(win_id))
    .shortcut_in(
        &docs,
        tr!("action-open"),
        "<Control>o",
        Message::ChooseFiles(win_id),
    )
    .shortcut_in(
        &docs,
        tr!("action-save"),
        "<Control>s",
        Message::SaveActive(win_id, false),
    )
    .shortcut_in(
        &docs,
        tr!("action-save-as"),
        "<Control><Shift>s",
        Message::SaveActive(win_id, true),
    )
    .shortcut_in(
        &docs,
        tr!("action-close-tab"),
        "<Control>w",
        Message::RequestCloseActiveTab(win_id),
    )
    .shortcut_in(
        &docs,
        tr!("shortcut-next-tab"),
        "<Control>Tab",
        Message::NextTab(win_id),
    )
    .shortcut_in(
        &docs,
        tr!("shortcut-previous-tab"),
        "<Control><Shift>Tab",
        Message::PreviousTab(win_id),
    )
}

fn attach_editing_shortcuts(body: Body<Message>, win_id: WindowId) -> Body<Message> {
    let editing = tr!("shortcuts-editing");
    body.shortcut_in(
        &editing,
        tr!("action-find"),
        "<Control>f",
        Message::ShowFind(win_id, false),
    )
    .shortcut_in(
        &editing,
        tr!("action-find-replace"),
        "<Control>h",
        Message::ShowFind(win_id, true),
    )
    .shortcut_in(
        &editing,
        tr!("shortcut-find-next"),
        "<Control>g",
        Message::FindNext(win_id),
    )
    .shortcut_in(
        &editing,
        tr!("shortcut-find-previous"),
        "<Control><Shift>g",
        Message::FindPrevious(win_id),
    )
    .shortcut_in(
        &editing,
        tr!("action-go-to-line"),
        "<Control>l",
        Message::ShowGoToLine(win_id),
    )
}

fn attach_view_and_window_shortcuts(body: Body<Message>, win_id: WindowId) -> Body<Message> {
    let view = tr!("shortcuts-view");
    let general = tr!("shortcuts-general");
    body.shortcut_in(
        &view,
        tr!("shortcut-zoom-in"),
        "<Control>plus",
        Message::ZoomIn,
    )
    .shortcut("<Control>equal", Message::ZoomIn)
    .shortcut("<Control>KP_Add", Message::ZoomIn)
    .shortcut_in(
        &view,
        tr!("shortcut-zoom-out"),
        "<Control>minus",
        Message::ZoomOut,
    )
    .shortcut("<Control>KP_Subtract", Message::ZoomOut)
    .shortcut_in(
        &view,
        tr!("shortcut-zoom-reset"),
        "<Control>0",
        Message::ZoomReset,
    )
    .shortcut("<Control>KP_0", Message::ZoomReset)
    .shortcut_in(
        &general,
        tr!("action-new-window"),
        "<Control><Shift>n",
        Message::NewWindow,
    )
    .shortcut_in(
        &general,
        tr!("action-preferences"),
        "<Control>comma",
        Message::OpenPreferences(win_id),
    )
    .shortcut_in(
        &general,
        tr!("shortcut-close-window"),
        "<Control><Shift>w",
        Message::RequestCloseWindow(win_id),
    )
    .shortcut_in(
        &general,
        tr!("shortcut-quit"),
        "<Control>q",
        Message::RequestQuit,
    )
}

fn normalize_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| {
        if let Some(parent) = path.parent()
            && let Some(name) = path.file_name()
            && let Ok(canon_parent) = fs::canonicalize(parent)
        {
            return canon_parent.join(name);
        }
        path.to_path_buf()
    })
}
