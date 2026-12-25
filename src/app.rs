//! Chord application state, multi-window and multi-tab lifecycle, file I/O
//! workflows, shortcuts, and `meridian_toolkit::App` implementation.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use meridian_toolkit::{files, prelude::*, subscription};

use crate::{
    config::{Config, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, ZOOM_STEP, clamp_zoom},
    document::{DiskStamp, Document, DocumentId, SaveOutcome, parse_line_col, path_from_uri},
    preferences::preferences_dialog,
    tr, views,
};

const DISK_POLL_INTERVAL: Duration = Duration::from_secs(3);
const SEARCH_DEBOUNCE_LINE_THRESHOLD: usize = 2_000;
const SEARCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TabDrag {
    from: (WindowId, usize),
    shown: usize,
    at: (WindowId, usize),
    detached: Option<WindowId>,
}

#[derive(Debug, Clone)]
pub struct DiskPollResult {
    pub win_id: WindowId,
    pub doc_id: DocumentId,
    pub path: PathBuf,
    pub stamp: Option<DiskStamp>,
}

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
    pub drop_hover: bool,
    pub window_state: WindowState,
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
            drop_hover: false,
            window_state: WindowState::default(),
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

    fn remove_tab_at(&mut self, index: usize) -> Option<Document> {
        if index >= self.tabs.len() {
            return None;
        }
        let doc = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if index < self.active_tab {
            self.active_tab -= 1;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.clear_stale_pending_for(doc.id);
        Some(doc)
    }

    fn clear_stale_pending_for(&mut self, doc_id: DocumentId) {
        if matches!(self.pending_close, Some(PendingClose::Tab(id) | PendingClose::OtherTabs(id)) if id == doc_id)
        {
            self.pending_close = None;
        }
        if self
            .pending_overwrite
            .as_ref()
            .is_some_and(|confirm| confirm.doc_id == doc_id)
        {
            self.pending_overwrite = None;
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

    fn apply_geometry(&mut self, geom: &WindowGeometry) -> bool {
        let mut needs_rebuild = false;
        if geom.width > 0.0 {
            let prev_search_narrow = self.width < views::NARROW_SEARCH_WIDTH;
            let prev_status_narrow = self.width < views::NARROW_STATUS_WIDTH;
            self.width = geom.width;
            let next_search_narrow = self.width < views::NARROW_SEARCH_WIDTH;
            let next_status_narrow = self.width < views::NARROW_STATUS_WIDTH;
            let search_open = self.active_document().is_some_and(|doc| doc.search.open);
            needs_rebuild = (prev_search_narrow != next_search_narrow && search_open)
                || prev_status_narrow != next_status_narrow;
        }
        let prev_edge = self.window_state.fullscreen || self.window_state.maximized;
        let next_edge = geom.state.fullscreen || geom.state.maximized;
        self.window_state = geom.state;
        let highlight_changed = self
            .active_document_mut()
            .is_some_and(Document::sync_highlight_window);
        needs_rebuild || highlight_changed || (self.drop_hover && prev_edge != next_edge)
    }

    fn unsaved_names(&self, pending: &PendingClose) -> Vec<String> {
        let ids = self.unsaved_ids_for(pending);
        self.tabs
            .iter()
            .filter(|doc| ids.contains(&doc.id))
            .map(|doc| doc.title().to_owned())
            .collect()
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    OpenTargets(Vec<OpenTarget>),
    ChooseFiles(WindowId),
    FilesChosen(WindowId, Result<Vec<PathBuf>, String>),
    FileDropHover(WindowId, bool),
    FilesDropped(WindowId, Vec<PathBuf>),
    NewTab(WindowId),
    NewWindow,
    SelectTab(WindowId, usize),
    NextTab(WindowId),
    PreviousTab(WindowId),
    DragTab(WindowId, usize, DragPhase),
    TabOver(WindowId, usize),
    DetachTab,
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
    PollDiskChanges,
    DiskChangesChecked(Vec<DiskPollResult>),
    BufferChanged(WindowId, DocumentId),
    CursorMoved(WindowId, DocumentId),
    ViewportScrolled(WindowId, DocumentId),
    SearchDebounceFired(WindowId, DocumentId, u64),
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
    main_window_id: WindowId,
    active_window: Option<WindowId>,
    windows: Vec<EditorWindow>,
    next_window_id: u64,
    next_doc_id: u64,
    tab_drag: Option<TabDrag>,
    disk_poll_task: Option<Task>,
    disk_poll_interval: Duration,
    preferences_window: Option<WindowId>,
    font_search: String,
    font_catalog_override: Option<Vec<FontFamilyInfo>>,
}

impl ChordApp {
    pub fn new(sender: Sender<Message>, config: Config, persist_config: bool) -> Self {
        let initial_width = config.window_width as f32;
        let main_id = WindowId(1);
        let first_doc = Document::new_empty(DocumentId(1), &config);
        let main_window = EditorWindow::new(main_id, first_doc, initial_width);
        Self {
            sender,
            config,
            persist_config,
            zoom: 1.0,
            main_window_id: main_id,
            active_window: Some(main_id),
            windows: vec![main_window],
            next_window_id: 2,
            next_doc_id: 2,
            tab_drag: None,
            disk_poll_task: None,
            disk_poll_interval: DISK_POLL_INTERVAL,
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
    pub fn with_disk_poll_interval(mut self, interval: Duration) -> Self {
        self.disk_poll_interval = interval;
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
        self.window(self.main_window_id).unwrap_or(&self.windows[0])
    }

    #[cfg(test)]
    pub fn windows_list(&self) -> &[EditorWindow] {
        &self.windows
    }

    #[cfg(test)]
    pub fn window(&self, win_id: WindowId) -> Option<&EditorWindow> {
        self.windows.iter().find(|win| win.id == win_id)
    }

    #[cfg(test)]
    pub fn has_active_tab_drag(&self) -> bool {
        self.tab_drag.is_some()
    }

    #[cfg(not(test))]
    fn window(&self, win_id: WindowId) -> Option<&EditorWindow> {
        self.windows.iter().find(|win| win.id == win_id)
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

    fn window_mut(&mut self, win_id: WindowId) -> Option<&mut EditorWindow> {
        self.windows.iter_mut().find(|win| win.id == win_id)
    }

    fn preferred_window(&self) -> Option<WindowId> {
        self.active_window
            .filter(|&id| self.window(id).is_some())
            .or_else(|| self.windows.last().map(|win| win.id))
    }

    fn find_document_window(&self, doc_id: DocumentId) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|win| win.tabs.iter().any(|doc| doc.id == doc_id))
            .map(|win| win.id)
    }

    fn resolve_doc_window(&self, win_id: WindowId, doc_id: DocumentId) -> Option<WindowId> {
        self.window(win_id)
            .filter(|win| win.doc_index(doc_id).is_some())
            .map(|win| win.id)
            .or_else(|| self.find_document_window(doc_id))
    }

    fn toast_on_window(&self, win_id: WindowId, text: String) {
        let target = if self.window(win_id).is_some() {
            Some(win_id)
        } else {
            self.preferred_window()
        };
        match target {
            Some(id) if id == self.main_window_id => self.sender.toast(text),
            Some(id) => self.sender.toast_on(id, text),
            None => self.sender.toast(text),
        }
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

    fn invalidate_all_highlight_windows(&mut self) {
        for window in &mut self.windows {
            for doc in &mut window.tabs {
                doc.invalidate_highlight_window();
            }
        }
    }

    fn activate_switched_tab(&mut self, win_id: WindowId) {
        if let Some(doc) = self
            .window_mut(win_id)
            .and_then(EditorWindow::active_document_mut)
        {
            doc.invalidate_highlight_window();
        }
        self.active_window = Some(win_id);
        self.spawn_disk_poll_for(win_id);
        self.focus_active_editor(win_id);
    }

    fn focus_active_editor(&self, win_id: WindowId) {
        if let Some(win) = self.window(win_id)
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
                OpenTarget::Uri(uri) => path_from_uri(&uri),
            })
            .collect();
        if paths.is_empty() {
            return;
        }
        let target_window = match self.preferred_window() {
            Some(win_id) => win_id,
            None => self.open_empty_window(),
        };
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
                }
                self.spawn_disk_poll_for(existing_win);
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
                    self.toast_on_window(
                        win_id,
                        tr!("error-open-file", name = name, reason = error.to_string()),
                    );
                }
            }
        }
        if let Some(target_win) = focus_win {
            self.active_window = Some(target_win);
            self.focus_active_editor(target_win);
        }
    }

    fn spawn_file_open_dialog(&self, win_id: WindowId) {
        let folder = self
            .window(win_id)
            .and_then(EditorWindow::active_document)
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
        let Some(win) = self.window(win_id) else {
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

    fn open_empty_window(&mut self) -> WindowId {
        let win_id = self.alloc_window_id();
        let doc_id = self.alloc_doc_id();
        let doc = Document::new_empty(doc_id, &self.config);
        self.open_window_holding(win_id, doc);
        win_id
    }

    fn open_window_holding(&mut self, win_id: WindowId, doc: Document) {
        self.windows.push(EditorWindow::new(
            win_id,
            doc,
            self.config.window_width as f32,
        ));
        self.active_window = Some(win_id);
        self.focus_active_editor(win_id);
    }

    fn new_tab(&mut self, win_id: WindowId) {
        let doc_id = self.alloc_doc_id();
        let doc = Document::new_empty(doc_id, &self.config);
        if let Some(win) = self.window_mut(win_id) {
            win.tabs.push(doc);
            win.active_tab = win.tabs.len() - 1;
        }
        self.active_window = Some(win_id);
        self.focus_active_editor(win_id);
    }

    fn new_window(&mut self) {
        let _ = self.open_empty_window();
    }

    fn move_tab_to_new_window(&mut self, win_id: WindowId, tab_idx: usize) {
        let moved = self.window_mut(win_id).and_then(|win| {
            if win.tabs.len() <= 1 || tab_idx >= win.tabs.len() {
                return None;
            }
            win.remove_tab_at(tab_idx)
        });
        if let Some(doc) = moved {
            let next_win_id = self.alloc_window_id();
            self.open_window_holding(next_win_id, doc);
        }
    }

    fn on_drag_tab(&mut self, win_id: WindowId, index: usize, phase: DragPhase) -> bool {
        match phase {
            DragPhase::Began => {
                let Some(win) = self.window(win_id).filter(|w| index < w.tabs.len()) else {
                    return false;
                };
                self.tab_drag = Some(TabDrag {
                    from: (win_id, index),
                    shown: win.active_tab,
                    at: (win_id, index),
                    detached: None,
                });
                true
            }
            DragPhase::Moved => false,
            DragPhase::Ended => {
                let Some(drag) = self.tab_drag.take() else {
                    return false;
                };
                self.active_window = Some(drag.at.0);
                self.focus_active_editor(drag.at.0);
                true
            }
            DragPhase::Refused => self.rollback_tab_drag(),
        }
    }

    fn rollback_tab_drag(&mut self) -> bool {
        let Some(drag) = self.tab_drag.take() else {
            return false;
        };
        let from_win = drag.from.0;
        if self.window(from_win).is_some() {
            let _ = self.move_tab_to(drag.at, drag.from);
        } else if let Some(doc) = self.take_tab_closing_if_empty(drag.at.0, drag.at.1) {
            self.open_window_holding(from_win, doc);
        }
        if let Some(win) = self.window_mut(from_win) {
            win.select_clamped(drag.shown);
        }
        self.active_window = Some(from_win);
        self.focus_active_editor(from_win);
        true
    }

    fn on_tab_over(&mut self, win_id: WindowId, before: usize) -> bool {
        let Some(mut drag) = self.tab_drag else {
            return false;
        };
        let to = if win_id == drag.at.0 && before > drag.at.1 {
            before - 1
        } else {
            before
        };
        if (win_id, to) == drag.at || !self.move_tab_to(drag.at, (win_id, to)) {
            return false;
        }
        drag.at = (win_id, to);
        drag.detached = drag.detached.filter(|&id| self.window(id).is_some());
        self.tab_drag = Some(drag);
        self.active_window = Some(win_id);
        true
    }

    fn on_detach_tab(&mut self) -> bool {
        let Some(drag) = self.tab_drag.filter(|drag| drag.detached.is_none()) else {
            return false;
        };
        let (win_id, index) = drag.at;
        let moved = self.window_mut(win_id).and_then(|win| {
            if win.tabs.len() < 2 || index >= win.tabs.len() {
                return None;
            }
            win.remove_tab_at(index)
        });
        let Some(doc) = moved else {
            return false;
        };
        let new_win_id = self.alloc_window_id();
        self.open_window_holding(new_win_id, doc);
        self.tab_drag = Some(TabDrag {
            at: (new_win_id, 0),
            detached: Some(new_win_id),
            ..drag
        });
        self.sender.carry_window(new_win_id);
        true
    }

    fn move_tab_to(&mut self, from: (WindowId, usize), to: (WindowId, usize)) -> bool {
        let (from_win, from_at) = from;
        let (to_win, to_at) = to;
        if self.window(to_win).is_none() {
            return false;
        }
        if from_win == to_win {
            let Some(win) = self.window_mut(from_win).filter(|w| from_at < w.tabs.len()) else {
                return false;
            };
            let dest = to_at.min(win.tabs.len() - 1);
            let doc = win.tabs.remove(from_at);
            win.tabs.insert(dest, doc);
            if win.active_tab == from_at {
                win.active_tab = dest;
            } else if from_at < win.active_tab && win.active_tab <= dest {
                win.active_tab -= 1;
            } else if dest <= win.active_tab && win.active_tab < from_at {
                win.active_tab += 1;
            }
            return true;
        }
        let Some(doc) = self.take_tab_closing_if_empty(from_win, from_at) else {
            return false;
        };
        let Some(target) = self.window_mut(to_win) else {
            return false;
        };
        let dest = to_at.min(target.tabs.len());
        target.tabs.insert(dest, doc);
        target.active_tab = dest;
        true
    }

    fn take_tab_closing_if_empty(&mut self, win_id: WindowId, index: usize) -> Option<Document> {
        let (doc, emptied) = {
            let win = self.window_mut(win_id)?;
            let doc = win.remove_tab_at(index)?;
            (doc, win.tabs.is_empty())
        };
        if emptied {
            self.remove_window_entry(win_id, false);
        }
        Some(doc)
    }

    fn remove_window_entry(&mut self, win_id: WindowId, clear_drag: bool) {
        self.windows.retain(|win| win.id != win_id);
        if self.preferences_window == Some(win_id) {
            self.preferences_window = None;
            self.font_search.clear();
        }
        if clear_drag
            && self.tab_drag.is_some_and(|d| {
                d.from.0 == win_id || d.at.0 == win_id || d.detached == Some(win_id)
            })
        {
            self.tab_drag = None;
        }
        if self.active_window == Some(win_id) {
            self.active_window = self.windows.last().map(|win| win.id);
        }
        if self.windows.is_empty() {
            self.sender.close();
        }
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
            self.windows.clear();
            self.tab_drag = None;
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
                    let _ = win.remove_tab_at(idx);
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
            PendingClose::Window => self.remove_window_entry(win_id, true),
            PendingClose::QuitAll => {
                self.remove_window_entry(win_id, true);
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
        let unsaved_ids = match self.window(win_id) {
            Some(win) => win.unsaved_ids_for(&pending),
            None => return,
        };
        for doc_id in unsaved_ids {
            let needs_path = self
                .window(win_id)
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
            .window(win_id)
            .and_then(EditorWindow::active_document)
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
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        let config = self.config.clone();
        let Some(win) = self.window_mut(owner_win) else {
            return false;
        };
        let Some(doc) = win.document_mut(doc_id) else {
            return false;
        };
        let display_name = target.as_deref().and_then(Path::file_name).map_or_else(
            || doc.title().to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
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
                self.toast_on_window(
                    owner_win,
                    tr!(
                        "error-save-file",
                        name = display_name,
                        reason = error.to_string()
                    ),
                );
                false
            }
        }
    }

    fn show_find(&mut self, win_id: WindowId, replace: bool) -> bool {
        let mut focus_replace = false;
        let mut found_doc = false;
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.active_document_mut()
        {
            found_doc = true;
            doc.search_debounce_timer = None;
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
        if !found_doc {
            return false;
        }
        let target = if focus_replace {
            ("replace-entry", win_id.0)
        } else {
            ("find-entry", win_id.0)
        };
        self.sender.focus(target);
        true
    }

    fn set_search_query(&mut self, win_id: WindowId, text: String) {
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(doc) = win.active_document_mut() else {
            return;
        };
        doc.search_debounce_timer = None;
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
            doc.search_debounce_timer = None;
            apply(doc);
        }
    }

    fn toggle_replace_bar(&mut self, win_id: WindowId) -> bool {
        let mut focus_replace = false;
        let mut had_doc = false;
        self.update_active_search(win_id, |doc| {
            had_doc = true;
            doc.search.replace_open = !doc.search.replace_open;
            focus_replace = doc.search.replace_open && !doc.search.params.query.is_empty();
        });
        if focus_replace {
            self.sender.focus(("replace-entry", win_id.0));
        }
        had_doc
    }

    fn update_search(&mut self, message: Message) -> bool {
        match message {
            Message::ShowFind(win_id, replace) => self.show_find(win_id, replace),
            Message::CloseSearch(win_id) => {
                self.update_active_search(win_id, |doc| {
                    doc.search.open = false;
                    doc.search.replace_open = false;
                    doc.search.highlight_window = 0..0;
                });
                self.focus_active_editor(win_id);
                true
            }
            Message::ToggleReplaceBar(win_id) => self.toggle_replace_bar(win_id),
            Message::SearchQueryChanged(win_id, text) => {
                self.set_search_query(win_id, text);
                true
            }
            Message::ReplaceTextChanged(win_id, text) => {
                self.update_active_search(win_id, |doc| doc.search.replacement = text);
                true
            }
            other => self.update_search_actions(&other),
        }
    }

    fn update_search_actions(&mut self, message: &Message) -> bool {
        match *message {
            Message::ToggleSearchCase(win_id) => self.update_active_search(win_id, |doc| {
                doc.search.params.case_sensitive = !doc.search.params.case_sensitive;
                doc.refresh_search();
            }),
            Message::ToggleSearchWholeWord(win_id) => self.update_active_search(win_id, |doc| {
                doc.search.params.whole_word = !doc.search.params.whole_word;
                doc.refresh_search();
            }),
            Message::ToggleSearchRegex(win_id) => self.update_active_search(win_id, |doc| {
                doc.search.params.regex = !doc.search.params.regex;
                doc.refresh_search();
            }),
            Message::FindNext(win_id) => self.update_active_search(win_id, Document::find_next),
            Message::FindPrevious(win_id) => {
                self.update_active_search(win_id, Document::find_previous);
            }
            Message::ReplaceOne(win_id) => {
                self.update_active_search(win_id, Document::replace_current);
            }
            Message::ReplaceAll(win_id) => self.update_active_search(win_id, |doc| {
                let _ = doc.replace_all();
            }),
            _ => return false,
        }
        true
    }

    fn update_preferences(&mut self, message: Message) {
        match message {
            Message::OpenPreferences(win_id) => {
                if self.preferences_window != Some(win_id) {
                    self.font_search.clear();
                }
                self.preferences_window = Some(win_id);
            }
            Message::ClosePreferences => {
                let target = self.preferences_window.take();
                self.font_search.clear();
                if let Some(win_id) = target {
                    self.focus_active_editor(win_id);
                }
            }
            Message::FontSearchChanged(query) => self.font_search = query,
            Message::SetFontFamily(family) => {
                self.config.font_family = family
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty());
                self.font_search.clear();
                self.invalidate_all_highlight_windows();
                self.persist_if_enabled();
            }
            Message::SetFontSize(points) => {
                self.config.font_size = points;
                self.config.sanitize_in_place();
                self.invalidate_all_highlight_windows();
                self.persist_if_enabled();
            }
            Message::ZoomIn => self.set_zoom(clamp_zoom(self.zoom + ZOOM_STEP)),
            Message::ZoomOut => self.set_zoom(clamp_zoom(self.zoom - ZOOM_STEP)),
            Message::ZoomReset => self.set_zoom(1.0),
            other => self.update_editor_option(&other),
        }
    }

    fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom;
        self.invalidate_all_highlight_windows();
    }

    fn update_editor_option(&mut self, message: &Message) {
        match *message {
            Message::ToggleLineNumbers => {
                self.config.show_line_numbers = !self.config.show_line_numbers;
            }
            Message::ToggleHighlightCurrentLine => {
                self.config.highlight_current_line = !self.config.highlight_current_line;
            }
            Message::ToggleWordWrap => {
                self.config.word_wrap = !self.config.word_wrap;
                self.invalidate_all_highlight_windows();
            }
            Message::ToggleShadeAlternateLines => {
                self.config.shade_alternate_lines = !self.config.shade_alternate_lines;
            }
            Message::SetTabWidth(width) => {
                self.config.tab_width = width;
                self.config.sanitize_in_place();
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
                    && let Some(doc) = win.active_document_mut()
                {
                    doc.go_to_line(line, col.unwrap_or(1));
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

    fn prepare_window(&self, window: &EditorWindow) -> WindowChrome {
        let win_id = window.id;
        let taking_tab = self
            .tab_drag
            .is_some_and(|drag| drag.detached != Some(win_id));
        let dragged_tab = self
            .tab_drag
            .filter(|drag| drag.at.0 == win_id && drag.detached != Some(win_id))
            .map(|drag| drag.at.1);
        let doc_toolbar = window.active_document().map(|doc| {
            let title = if window.tabs.len() == 1 && !taking_tab && doc.is_modified() {
                format!("• {}", doc.title())
            } else {
                doc.title().to_owned()
            };
            let folder = doc.folder();
            DocToolbarSpec {
                title,
                subtitle: (!folder.is_empty()).then(|| folder.to_owned()),
                search_open: doc.search.open,
            }
        });
        WindowChrome {
            win_id,
            window_title: window_title_for(window),
            menu: self.build_window_menu(win_id, doc_toolbar.is_some()),
            overlays: self.build_window_overlays(window),
            drop_hover: window.drop_hover,
            pinned: views::build_pinned_header(window, taking_tab, dragged_tab),
            doc_toolbar,
            editor: views::prepare_editor_area(window, &self.config, self.zoom),
        }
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

    fn update_tab_events(&mut self, message: &Message) -> bool {
        match *message {
            Message::NewTab(win_id) => {
                self.new_tab(win_id);
                true
            }
            Message::NewWindow => {
                self.new_window();
                true
            }
            Message::SelectTab(win_id, idx) => self.select_tab(win_id, idx),
            Message::NextTab(win_id) => self.step_tab(win_id, 1),
            Message::PreviousTab(win_id) => self.step_tab(win_id, -1),
            Message::DragTab(win_id, idx, phase) => self.on_drag_tab(win_id, idx, phase),
            Message::TabOver(win_id, before) => self.on_tab_over(win_id, before),
            Message::DetachTab => self.on_detach_tab(),
            _ => self.update_window_close_events(message),
        }
    }

    fn update_window_close_events(&mut self, message: &Message) -> bool {
        match *message {
            Message::RequestCloseTab(win_id, idx) => self.request_close_tab(win_id, idx),
            Message::RequestCloseActiveTab(win_id) => self.request_close_active_tab(win_id),
            Message::RequestCloseOtherTabs(win_id, idx) => {
                self.request_close_other_tabs(win_id, idx);
            }
            Message::MoveTabToNewWindow(win_id, idx) => self.move_tab_to_new_window(win_id, idx),
            Message::RequestCloseWindow(win_id) => self.request_close_window(win_id),
            Message::RequestQuit => self.request_quit(),
            _ => return false,
        }
        true
    }

    fn select_tab(&mut self, win_id: WindowId, idx: usize) -> bool {
        let changed = if let Some(win) = self.window_mut(win_id) {
            let prev = win.active_tab;
            win.select_clamped(idx);
            win.active_tab != prev
        } else {
            return false;
        };
        if changed {
            self.activate_switched_tab(win_id);
        }
        changed
    }

    fn request_close_active_tab(&mut self, win_id: WindowId) {
        if let Some(active) = self
            .window(win_id)
            .filter(|win| !win.tabs.is_empty())
            .map(|win| win.active_tab)
        {
            self.request_close_tab(win_id, active);
        } else {
            self.request_close_window(win_id);
        }
    }

    fn update_file_events(&mut self, message: Message) -> bool {
        match message {
            Message::OpenTargets(targets) => {
                self.open_targets(targets);
                true
            }
            Message::ChooseFiles(win_id) => {
                self.spawn_file_open_dialog(win_id);
                false
            }
            Message::FilesChosen(win_id, Ok(paths)) => {
                self.open_paths(win_id, paths);
                true
            }
            Message::FilesChosen(win_id, Err(reason))
            | Message::SavePathChosen(win_id, _, _, Err(reason)) => {
                self.toast_on_window(win_id, tr!("error-chooser", reason = reason));
                false
            }
            Message::FileDropHover(win_id, hovering) => self.set_drop_hover(win_id, hovering),
            Message::FilesDropped(win_id, paths) => {
                let _ = self.set_drop_hover(win_id, false);
                self.open_paths(win_id, paths);
                true
            }
            other => self.update_save_and_disk_events(other),
        }
    }

    fn update_save_and_disk_events(&mut self, message: Message) -> bool {
        match message {
            Message::SaveActive(win_id, save_as) => {
                self.save_active(win_id, save_as);
                true
            }
            Message::SavePathChosen(win_id, doc_id, resume_close, Ok(Some(path))) => {
                if self.save_document(win_id, doc_id, Some(path), false, resume_close)
                    && let Some(pending) = resume_close
                {
                    self.continue_saving_pending(win_id, pending);
                }
                true
            }
            Message::SavePathChosen(_, _, _, Ok(None)) => false,
            Message::ReloadActive(win_id) => {
                self.reload_active(win_id);
                true
            }
            Message::DismissNotice(win_id) => self
                .window_mut(win_id)
                .and_then(EditorWindow::active_document_mut)
                .is_some_and(Document::dismiss_notice),
            Message::PollDiskChanges => {
                self.spawn_disk_poll();
                false
            }
            Message::DiskChangesChecked(results) => self.apply_disk_poll_results(results),
            other => self.update_confirmation_events(&other),
        }
    }

    fn set_drop_hover(&mut self, win_id: WindowId, hovering: bool) -> bool {
        let Some(win) = self.window_mut(win_id) else {
            return false;
        };
        if win.drop_hover == hovering {
            return false;
        }
        win.drop_hover = hovering;
        true
    }

    fn update_confirmation_events(&mut self, message: &Message) -> bool {
        match *message {
            Message::CancelPendingClose(win_id) => self.clear_pending_close(win_id),
            Message::DiscardPendingClose(win_id) => self.discard_pending_close(win_id),
            Message::SavePendingClose(win_id) => {
                self.save_pending_close(win_id);
                true
            }
            Message::ConfirmOverwrite(win_id) => self.confirm_overwrite(win_id),
            Message::CancelOverwrite(win_id) => self.cancel_overwrite(win_id),
            _ => false,
        }
    }

    fn clear_pending_close(&mut self, win_id: WindowId) -> bool {
        let changed = self
            .window_mut(win_id)
            .is_some_and(|win| win.pending_close.take().is_some());
        if changed {
            self.focus_active_editor(win_id);
        }
        changed
    }

    fn discard_pending_close(&mut self, win_id: WindowId) -> bool {
        let Some(pending) = self
            .window_mut(win_id)
            .and_then(|win| win.pending_close.take())
        else {
            return false;
        };
        self.finish_close_action(win_id, pending);
        true
    }

    fn confirm_overwrite(&mut self, win_id: WindowId) -> bool {
        let Some(confirm) = self
            .window_mut(win_id)
            .and_then(|win| win.pending_overwrite.take())
        else {
            return false;
        };
        if self.save_document(win_id, confirm.doc_id, None, true, None)
            && let Some(pending) = confirm.resume_close
        {
            self.continue_saving_pending(win_id, pending);
        }
        true
    }

    fn cancel_overwrite(&mut self, win_id: WindowId) -> bool {
        let changed = self
            .window_mut(win_id)
            .is_some_and(|win| win.pending_overwrite.take().is_some());
        if changed {
            self.focus_active_editor(win_id);
        }
        changed
    }

    fn spawn_disk_poll(&mut self) {
        if self.disk_poll_task.is_some() {
            return;
        }
        let targets: Vec<(WindowId, DocumentId, PathBuf)> = self
            .windows
            .iter()
            .filter(|win| !win.window_state.suspended)
            .filter_map(|win| {
                let doc = win.active_document()?;
                doc.disk_stamp?;
                let path = doc.path.clone()?;
                Some((win.id, doc.id, path))
            })
            .collect();
        self.start_disk_poll_task(targets);
    }

    fn spawn_disk_poll_for(&mut self, win_id: WindowId) {
        if self.disk_poll_task.is_some() {
            return;
        }
        let target = self.window(win_id).and_then(|win| {
            let doc = win.active_document()?;
            doc.disk_stamp?;
            Some((win.id, doc.id, doc.path.clone()?))
        });
        if let Some(item) = target {
            self.start_disk_poll_task(vec![item]);
        }
    }

    fn start_disk_poll_task(&mut self, targets: Vec<(WindowId, DocumentId, PathBuf)>) {
        if targets.is_empty() {
            return;
        }
        self.disk_poll_task = Some(self.sender.spawn_blocking(move || {
            let results = targets
                .into_iter()
                .filter_map(|(win_id, doc_id, path)| {
                    let stamp = DiskStamp::read(&path).ok()?;
                    Some(DiskPollResult {
                        win_id,
                        doc_id,
                        path,
                        stamp,
                    })
                })
                .collect();
            Message::DiskChangesChecked(results)
        }));
    }

    fn apply_disk_poll_results(&mut self, results: Vec<DiskPollResult>) -> bool {
        self.disk_poll_task = None;
        let mut changed = false;
        for item in results {
            if let Some(win_id) = self.resolve_doc_window(item.win_id, item.doc_id)
                && let Some(win) = self.window_mut(win_id)
                && let Some(doc) = win.document_mut(item.doc_id)
                && doc.path.as_deref() == Some(item.path.as_path())
            {
                changed |= doc.apply_disk_stamp(item.stamp);
            }
        }
        changed
    }

    fn record_window_geometry(&mut self, win_id: WindowId, geom: &WindowGeometry) -> bool {
        let was_suspended = self
            .window(win_id)
            .is_some_and(|win| win.window_state.suspended);
        let needs_rebuild = self
            .window_mut(win_id)
            .is_some_and(|win| win.apply_geometry(geom));
        if geom.state.active {
            self.active_window = Some(win_id);
        }
        if was_suspended && !geom.state.suspended {
            self.spawn_disk_poll_for(win_id);
        }
        if win_id == self.main_window_id || self.window(self.main_window_id).is_none() {
            self.persist_window_geometry(geom);
        }
        needs_rebuild
    }

    fn persist_window_geometry(&mut self, geom: &WindowGeometry) {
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
                self.config.sanitize_in_place();
            }
            self.persist_if_enabled();
        }
    }

    fn step_tab(&mut self, win_id: WindowId, delta: isize) -> bool {
        let changed = if let Some(win) = self.window_mut(win_id)
            && win.tabs.len() > 1
        {
            let count = win.tabs.len();
            let next = if delta >= 0 {
                (win.active_tab + delta.unsigned_abs()) % count
            } else {
                let back = delta.unsigned_abs() % count;
                (win.active_tab + count - back) % count
            };
            let moved = win.active_tab != next;
            win.active_tab = next;
            moved
        } else {
            false
        };
        if changed {
            self.activate_switched_tab(win_id);
        }
        changed
    }

    fn reload_active(&mut self, win_id: WindowId) {
        let config = self.config.clone();
        let Some(win) = self.window_mut(win_id) else {
            return;
        };
        let Some(doc) = win.active_document_mut() else {
            return;
        };
        let name = doc.title().to_owned();
        if let Err(error) = doc.reload_from_disk(&config) {
            self.toast_on_window(
                win_id,
                tr!("error-reload-file", name = name, reason = error.to_string()),
            );
        }
    }

    fn on_buffer_changed(&mut self, win_id: WindowId, doc_id: DocumentId) -> bool {
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        let Some(win) = self.window_mut(owner_win) else {
            return false;
        };
        let goto_open = win.go_to_line.is_some();
        let Some(doc) = win.document_mut(doc_id) else {
            return false;
        };
        let modified_changed = doc.take_modified_changed();
        let syntax_changed = doc.refresh_highlighter_if_first_line_changed();
        let mut search_changed = false;
        let mut schedule_debounce = None;
        if doc.search.open && !doc.search.params.query.is_empty() {
            if doc.handle.line_count() > SEARCH_DEBOUNCE_LINE_THRESHOLD {
                schedule_debounce = Some(doc.handle.version());
            } else {
                doc.search_debounce_timer = None;
                doc.refresh_search();
                search_changed = true;
            }
        }
        if let Some(version) = schedule_debounce {
            let timer = self.sender.after(
                SEARCH_DEBOUNCE_DELAY,
                Message::SearchDebounceFired(owner_win, doc_id, version),
            );
            if let Some(win) = self.window_mut(owner_win)
                && let Some(doc) = win.document_mut(doc_id)
            {
                doc.search_debounce_timer = Some(timer);
            }
        }
        modified_changed || syntax_changed || search_changed || goto_open
    }

    fn on_cursor_moved(&mut self, win_id: WindowId, doc_id: DocumentId) -> bool {
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        let Some(win) = self.window_mut(owner_win) else {
            return false;
        };
        let goto_open = win.go_to_line.is_some();
        let Some(doc) = win.document_mut(doc_id) else {
            return false;
        };
        let cursor_changed = doc.take_cursor_changed();
        let search_changed = if doc.search_debounce_timer.is_some() {
            false
        } else {
            doc.sync_search_selection()
        };
        cursor_changed || search_changed || goto_open
    }

    fn on_viewport_scrolled(&mut self, win_id: WindowId, doc_id: DocumentId) -> bool {
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        self.window_mut(owner_win)
            .and_then(|win| win.document_mut(doc_id))
            .is_some_and(Document::sync_highlight_window)
    }

    fn update_editor_events(&mut self, message: &Message) -> bool {
        match *message {
            Message::BufferChanged(win_id, doc_id) => self.on_buffer_changed(win_id, doc_id),
            Message::CursorMoved(win_id, doc_id) => self.on_cursor_moved(win_id, doc_id),
            Message::ViewportScrolled(win_id, doc_id) => self.on_viewport_scrolled(win_id, doc_id),
            Message::SearchDebounceFired(win_id, doc_id, ver) => {
                self.on_search_debounce_fired(win_id, doc_id, ver)
            }
            _ => false,
        }
    }

    fn on_search_debounce_fired(
        &mut self,
        win_id: WindowId,
        doc_id: DocumentId,
        version: u64,
    ) -> bool {
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        let Some(doc) = self
            .window_mut(owner_win)
            .and_then(|win| win.document_mut(doc_id))
        else {
            return false;
        };
        doc.search_debounce_timer = None;
        if !doc.search.open || doc.handle.version() != version {
            return false;
        }
        doc.refresh_search();
        true
    }
}

struct DocToolbarSpec {
    title: String,
    subtitle: Option<String>,
    search_open: bool,
}

struct WindowChrome {
    win_id: WindowId,
    window_title: String,
    menu: Vec<Vec<MenuItem<Message>>>,
    overlays: Vec<View<Message>>,
    drop_hover: bool,
    pinned: Option<View<Message>>,
    doc_toolbar: Option<DocToolbarSpec>,
    editor: views::EditorAreaParts,
}

impl WindowChrome {
    fn into_body(mut self, cx: &Context) -> Body<Message> {
        let top_clearance = meridian_toolkit::toolbar_height(cx.style().corner_scale);
        let bottom_clearance = cx.bottom_clearance();
        if self.drop_hover {
            self.overlays.insert(0, views::build_drop_halo(cx));
        }
        let win_id = self.win_id;
        let window_title = self.window_title;
        let menu = self.menu;
        let overlays = self.overlays;
        let page = Self::build_page(
            win_id,
            self.pinned,
            self.doc_toolbar,
            self.editor,
            top_clearance,
            bottom_clearance,
        );
        let body = Body::page(page)
            .window_title(window_title)
            .menu(menu)
            .on_close(Message::RequestCloseWindow(win_id))
            .over(overlays);
        attach_shortcuts(body, win_id)
            .on_window_change(move |geom| Message::WindowGeometryChanged(win_id, geom))
    }

    fn build_page(
        win_id: WindowId,
        pinned: Option<View<Message>>,
        doc_toolbar: Option<DocToolbarSpec>,
        editor: views::EditorAreaParts,
        top_clearance: f32,
        bottom_clearance: f32,
    ) -> Page<Message> {
        let has_pinned = pinned.is_some();
        let editor_top = if has_pinned { 0.0 } else { top_clearance };
        let editor_area = editor.into_view(editor_top, bottom_clearance);
        let pinned_block = pinned.map(|view| {
            view.margin(Insets {
                top: top_clearance,
                ..Insets::default()
            })
        });
        let content: View<Message> = col![..pinned_block, editor_area.expand()].expand().into();
        let mut page = Page::new(content)
            .under_toolbar()
            .key("editor")
            .leading(
                icon_button("document-open-symbolic", tr!("action-open"))
                    .on_press(Message::ChooseFiles(win_id)),
            )
            .leading(
                icon_button("document-new-symbolic", tr!("action-new-document"))
                    .on_press(Message::NewTab(win_id)),
            );
        if has_pinned {
            page = page.scrolled_past_top(false);
        }
        match doc_toolbar {
            Some(spec) => attach_doc_toolbar(page, win_id, spec),
            None => page,
        }
    }
}

fn attach_doc_toolbar(
    mut page: Page<Message>,
    win_id: WindowId,
    spec: DocToolbarSpec,
) -> Page<Message> {
    page = page.title(spec.title);
    if let Some(folder) = spec.subtitle {
        page = page.subtitle(folder);
    }
    page.action(
        icon_button("document-save-symbolic", tr!("action-save"))
            .on_press(Message::SaveActive(win_id, false)),
    )
    .action(
        icon_button("edit-find-symbolic", tr!("action-find"))
            .active(spec.search_open)
            .on_press(if spec.search_open {
                Message::CloseSearch(win_id)
            } else {
                Message::ShowFind(win_id, false)
            })
            .key(("find-toggle", win_id.0)),
    )
}

fn window_title_for(window: &EditorWindow) -> String {
    window.active_document().map_or_else(
        || tr!("window-title"),
        |doc| {
            if doc.is_modified() {
                format!("• {}", doc.title())
            } else {
                doc.title().to_owned()
            }
        },
    )
}

impl Message {
    fn is_editor_event(&self) -> bool {
        matches!(
            self,
            Self::BufferChanged(..)
                | Self::CursorMoved(..)
                | Self::ViewportScrolled(..)
                | Self::SearchDebounceFired(..)
        )
    }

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
                | Self::DragTab(..)
                | Self::TabOver(..)
                | Self::DetachTab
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

    fn shows(&self) -> bool {
        self.window(self.main_window_id).is_some()
    }

    fn update(&mut self, message: Message) {
        let _ = self.update_changed(message);
    }

    fn update_changed(&mut self, message: Message) -> bool {
        match message {
            msg if msg.is_editor_event() => self.update_editor_events(&msg),
            Message::WindowGeometryChanged(win_id, geom) => {
                self.record_window_geometry(win_id, &geom)
            }
            msg if msg.is_search() => self.update_search(msg),
            msg if msg.is_preference() => {
                self.update_preferences(msg);
                true
            }
            msg if msg.is_go_to_line() => {
                self.update_go_to_line(msg);
                true
            }
            msg if msg.is_tab_event() => self.update_tab_events(&msg),
            other => self.update_file_events(other),
        }
    }

    fn body(&self, cx: &Context) -> Body<Message> {
        match self.window(self.main_window_id) {
            Some(win) => self.prepare_window(win).into_body(cx),
            None => Body::page(Page::new(empty())),
        }
    }

    fn windows(&self) -> Vec<ExtraWindow<Message>> {
        self.windows
            .iter()
            .filter(|win| win.id != self.main_window_id)
            .map(|win| {
                let win_id = win.id;
                let title = window_title_for(win);
                let chrome = self.prepare_window(win);
                ExtraWindow::new(win_id, title, move |cx| chrome.into_body(cx))
                    .size(self.config.window_width, self.config.window_height)
                    .min_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
                    .independent()
            })
            .collect()
    }

    fn subscriptions(&self, cx: &Context) -> Vec<Subscription<Message>> {
        let has_backed_file = self.windows.iter().any(|win| {
            let suspended = if win.id == self.main_window_id {
                cx.suspended()
            } else {
                win.window_state.suspended
            };
            !suspended
                && win
                    .active_document()
                    .is_some_and(|doc| doc.path.is_some() && doc.disk_stamp.is_some())
        });
        if has_backed_file {
            vec![subscription::every(self.disk_poll_interval).map(|_| Message::PollDiskChanges)]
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
        if let Some(name) = path.file_name() {
            let parent = path
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            if let Ok(canon_parent) = fs::canonicalize(parent) {
                return canon_parent.join(name);
            }
        }
        path.to_path_buf()
    })
}
