use meridian_toolkit::prelude::*;

use super::{
    ChordApp, SEARCH_DEBOUNCE_DELAY, SEARCH_DEBOUNCE_LINE_THRESHOLD,
    message::Message,
    window::{EditorWindow, GoToLineState, PendingClose, TabDrag, WindowId},
};
use crate::{
    config::{ZOOM_STEP, clamp_zoom},
    document::{Document, DocumentId, parse_line_col},
};

impl ChordApp {
    pub(super) fn open_empty_window(&mut self) -> WindowId {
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

    pub(super) fn finish_close_action(&mut self, win_id: WindowId, action: PendingClose) {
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
        if !doc.search.params.query.is_empty()
            && doc.handle.line_count() > SEARCH_DEBOUNCE_LINE_THRESHOLD
        {
            let doc_id = doc.id;
            let version = doc.handle.version();
            let timer = self.sender.after(
                SEARCH_DEBOUNCE_DELAY,
                Message::SearchDebounceFired(win_id, doc_id, version, true),
            );
            if let Some(win) = self.window_mut(win_id)
                && let Some(doc) = win.document_mut(doc_id)
            {
                doc.search_debounce_timer = Some(timer);
            }
            return;
        }
        doc.refresh_search();
        jump_to_next_search_match(doc);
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

    pub(super) fn update_search(&mut self, message: Message) -> bool {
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

    fn update_active_search_flushed(
        &mut self,
        win_id: WindowId,
        apply: impl FnOnce(&mut Document),
    ) {
        if let Some(win) = self.window_mut(win_id)
            && let Some(doc) = win.active_document_mut()
        {
            if doc.search_debounce_timer.take().is_some() {
                doc.refresh_search();
            }
            apply(doc);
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
            Message::FindNext(win_id) => {
                self.update_active_search_flushed(win_id, Document::find_next);
            }
            Message::FindPrevious(win_id) => {
                self.update_active_search_flushed(win_id, Document::find_previous);
            }
            Message::ReplaceOne(win_id) => {
                self.update_active_search_flushed(win_id, Document::replace_current);
            }
            Message::ReplaceAll(win_id) => self.update_active_search_flushed(win_id, |doc| {
                let _ = doc.replace_all();
            }),
            _ => return false,
        }
        true
    }

    pub(super) fn update_preferences(&mut self, message: Message) {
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
                std::rc::Rc::make_mut(&mut self.config).font_family = family
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty());
                self.font_search.clear();
                self.invalidate_all_highlight_windows();
                self.persist_if_enabled();
            }
            Message::SetFontSize(points) => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.font_size = points;
                config.sanitize_in_place();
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
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.show_line_numbers = !config.show_line_numbers;
            }
            Message::ToggleHighlightCurrentLine => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.highlight_current_line = !config.highlight_current_line;
            }
            Message::ToggleWordWrap => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.word_wrap = !config.word_wrap;
                self.invalidate_all_highlight_windows();
            }
            Message::ToggleShadeAlternateLines => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.shade_alternate_lines = !config.shade_alternate_lines;
            }
            Message::SetTabWidth(width) => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.tab_width = width;
                config.sanitize_in_place();
                self.sync_all_documents_to_config();
            }
            Message::ToggleInsertSpaces => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.insert_spaces = !config.insert_spaces;
                self.sync_all_documents_to_config();
            }
            Message::ToggleAutoIndent => {
                let config = std::rc::Rc::make_mut(&mut self.config);
                config.auto_indent = !config.auto_indent;
                self.sync_all_documents_to_config();
            }
            _ => return,
        }
        self.persist_if_enabled();
    }

    pub(super) fn update_go_to_line(&mut self, message: Message) {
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

    pub(super) fn update_tab_events(&mut self, message: &Message) -> bool {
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
        let edit_state_changed = doc.take_edit_state_changed();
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
                Message::SearchDebounceFired(owner_win, doc_id, version, false),
            );
            if let Some(win) = self.window_mut(owner_win)
                && let Some(doc) = win.document_mut(doc_id)
            {
                doc.search_debounce_timer = Some(timer);
            }
        }
        modified_changed || edit_state_changed || syntax_changed || search_changed || goto_open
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
        let selection_changed = doc.take_selection_changed();
        let search_changed = if doc.search_debounce_timer.is_some() {
            false
        } else {
            doc.sync_search_selection()
        };
        cursor_changed || selection_changed || search_changed || goto_open
    }

    pub(super) fn update_edit_actions(&mut self, message: Message) -> bool {
        match message {
            Message::Undo(win_id) => self.run_history_edit(win_id, false),
            Message::Redo(win_id) => self.run_history_edit(win_id, true),
            Message::Cut(win_id) => self.cut_active_selection(win_id),
            Message::Copy(win_id) => self.copy_active_selection(win_id),
            Message::Paste(win_id) => self.request_paste_into_active(win_id),
            Message::PasteText(win_id, doc_id, text) => {
                self.apply_pasted_text(win_id, doc_id, text)
            }
            Message::SelectAll(win_id) => self.select_all_active(win_id),
            _ => false,
        }
    }

    fn run_history_edit(&mut self, win_id: WindowId, redo: bool) -> bool {
        let changed = self
            .window_mut(win_id)
            .and_then(EditorWindow::active_document_mut)
            .is_some_and(|doc| {
                let applied = if redo {
                    doc.handle.redo()
                } else {
                    doc.handle.undo()
                };
                if applied {
                    doc.finish_programmatic_edit();
                }
                applied
            });
        if changed {
            self.focus_active_editor(win_id);
        }
        changed
    }

    fn cut_active_selection(&mut self, win_id: WindowId) -> bool {
        let copied = self
            .window_mut(win_id)
            .and_then(EditorWindow::active_document_mut)
            .and_then(|doc| {
                let (start, end) = doc.handle.selection()?;
                let text = doc.handle.selected_text()?;
                doc.handle.replace_range(start, end, "");
                doc.finish_programmatic_edit();
                Some(text)
            });
        let Some(text) = copied else {
            return false;
        };
        self.sender.copy_text(text);
        self.focus_active_editor(win_id);
        true
    }

    fn copy_active_selection(&self, win_id: WindowId) -> bool {
        if let Some(text) = self
            .window(win_id)
            .and_then(EditorWindow::active_document)
            .and_then(|doc| doc.handle.selected_text())
        {
            self.sender.copy_text(text);
            self.focus_active_editor(win_id);
        }
        false
    }

    fn request_paste_into_active(&self, win_id: WindowId) -> bool {
        if let Some(doc_id) = self
            .window(win_id)
            .and_then(EditorWindow::active_document)
            .map(|doc| doc.id)
        {
            self.sender
                .read_clipboard_text(move |text| Message::PasteText(win_id, doc_id, text));
        }
        false
    }

    fn apply_pasted_text(
        &mut self,
        win_id: WindowId,
        doc_id: DocumentId,
        text: Option<String>,
    ) -> bool {
        let Some(raw) = text else {
            return false;
        };
        let clean: String = raw
            .chars()
            .filter(|&ch| ch == '\n' || ch == '\r' || ch == '\t' || !ch.is_control())
            .collect();
        let applied = self
            .window_mut(win_id)
            .and_then(EditorWindow::active_document_mut)
            .filter(|doc| doc.id == doc_id)
            .is_some_and(|doc| {
                if clean.is_empty() && doc.handle.selection().is_none() {
                    return false;
                }
                doc.handle.insert(&clean);
                doc.finish_programmatic_edit();
                true
            });
        if applied {
            self.focus_active_editor(win_id);
        }
        applied
    }

    fn select_all_active(&mut self, win_id: WindowId) -> bool {
        let selected = self
            .window_mut(win_id)
            .and_then(EditorWindow::active_document_mut)
            .is_some_and(|doc| {
                if doc.handle.is_empty() {
                    return false;
                }
                doc.handle.select_all();
                let _ = doc.take_cursor_changed();
                let _ = doc.take_selection_changed();
                let _ = doc.sync_search_selection();
                true
            });
        if selected {
            self.focus_active_editor(win_id);
        }
        selected
    }

    fn on_viewport_scrolled(&mut self, win_id: WindowId, doc_id: DocumentId) -> bool {
        let Some(owner_win) = self.resolve_doc_window(win_id, doc_id) else {
            return false;
        };
        self.window_mut(owner_win)
            .and_then(|win| win.document_mut(doc_id))
            .is_some_and(Document::sync_highlight_window)
    }

    pub(super) fn update_editor_events(&mut self, message: &Message) -> bool {
        match *message {
            Message::BufferChanged(win_id, doc_id) => self.on_buffer_changed(win_id, doc_id),
            Message::CursorMoved(win_id, doc_id) => self.on_cursor_moved(win_id, doc_id),
            Message::ViewportScrolled(win_id, doc_id) => self.on_viewport_scrolled(win_id, doc_id),
            Message::SearchDebounceFired(win_id, doc_id, ver, jump) => {
                self.on_search_debounce_fired(win_id, doc_id, ver, jump)
            }
            _ => false,
        }
    }

    fn on_search_debounce_fired(
        &mut self,
        win_id: WindowId,
        doc_id: DocumentId,
        version: u64,
        jump_to_match: bool,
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
        if jump_to_match {
            jump_to_next_search_match(doc);
        }
        true
    }
}

fn jump_to_next_search_match(doc: &mut Document) {
    if !doc.search.matches.is_empty() {
        let cursor = doc.handle.cursor();
        let selection = doc.handle.selection().map(|(start, _)| (start, start));
        if let Some(idx) = crate::search::next_match_index(&doc.search.matches, cursor, selection) {
            doc.select_match_at(idx);
        }
    }
}
