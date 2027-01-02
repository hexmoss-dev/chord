//! Chord application state, multi-window and multi-tab lifecycle, file I/O
//! workflows, shortcuts, and `meridian_toolkit::App` implementation.

mod actions;
mod chrome;
mod files;
mod menu_bar;
pub mod message;
pub mod window;

use std::{rc::Rc, time::Duration};

use meridian_toolkit::{prelude::*, subscription};

use self::{
    chrome::window_title_for,
    message::Message,
    window::{EditorWindow, TabDrag, WindowId},
};
use crate::{
    config::{Config, ConfigSaver, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH},
    document::{Document, DocumentId},
    preferences::preferences_dialog,
};

const DISK_POLL_INTERVAL: Duration = Duration::from_secs(3);
const SEARCH_DEBOUNCE_LINE_THRESHOLD: usize = 2_000;
const SEARCH_DEBOUNCE_DELAY: Duration = Duration::from_millis(120);

pub struct ChordApp {
    sender: Sender<Message>,
    config: Rc<Config>,
    config_saver: Option<ConfigSaver>,
    zoom: f32,
    main_window_id: WindowId,
    active_window: Option<WindowId>,
    windows: Vec<EditorWindow>,
    next_window_id: u64,
    next_doc_id: u64,
    tab_drag: Option<TabDrag>,
    disk_poll_task: Option<Task>,
    disk_poll_interval: Duration,
    preferences_open: bool,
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
            config: Rc::new(config),
            config_saver: persist_config.then(|| ConfigSaver::background(Config::path())),
            zoom: 1.0,
            main_window_id: main_id,
            active_window: Some(main_id),
            windows: vec![main_window],
            next_window_id: 2,
            next_doc_id: 2,
            tab_drag: None,
            disk_poll_task: None,
            disk_poll_interval: DISK_POLL_INTERVAL,
            preferences_open: false,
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
    pub fn with_config_saver(mut self, saver: ConfigSaver) -> Self {
        self.config_saver = Some(saver);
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
        if let Some(saver) = &self.config_saver {
            saver.save((*self.config).clone());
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
            let config = Rc::make_mut(&mut self.config);
            config.window_maximized = maximized;
            if !maximized {
                config.window_width = width;
                config.window_height = height;
                config.sanitize_in_place();
            }
            self.persist_if_enabled();
        }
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
            msg if msg.is_edit_action() => self.update_edit_actions(msg),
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
        let mut extra: Vec<ExtraWindow<Message>> = self
            .windows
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
            .collect();
        if self.preferences_open {
            extra.push(
                preferences_dialog(
                    &self.config,
                    &self.font_search,
                    self.font_catalog_override.as_deref(),
                )
                .into_extra_window("preferences"),
            );
        }
        extra
    }

    fn subscriptions(&self, cx: &Context) -> Vec<Subscription<Message>> {
        let main_has_backed = self
            .window(self.main_window_id)
            .and_then(EditorWindow::active_document)
            .is_some_and(|doc| doc.path.is_some() && doc.disk_stamp.is_some());
        let extra_has_visible_backed = self.windows.iter().any(|win| {
            win.id != self.main_window_id
                && !win.window_state.suspended
                && win
                    .active_document()
                    .is_some_and(|doc| doc.path.is_some() && doc.disk_stamp.is_some())
        });
        if extra_has_visible_backed {
            vec![subscription::every(self.disk_poll_interval).map(|_| Message::PollDiskChanges)]
        } else if main_has_backed {
            vec![
                Subscription::every_while_visible_with_catch_up(cx, self.disk_poll_interval)
                    .map(|_| Message::PollDiskChanges),
            ]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;
