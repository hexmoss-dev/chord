use std::path::PathBuf;

use meridian_toolkit::prelude::*;

use crate::{
    document::{DiskStamp, Document, DocumentId},
    views,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TabDrag {
    pub(super) from: (WindowId, usize),
    pub(super) shown: usize,
    pub(super) at: (WindowId, usize),
    pub(super) detached: Option<WindowId>,
}

#[derive(Debug, Clone)]
pub struct DiskPollResult {
    pub win_id: WindowId,
    pub doc_id: DocumentId,
    pub path: PathBuf,
    pub expected: DiskStamp,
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
    pub(super) fn new(id: WindowId, initial_doc: Document, width: f32) -> Self {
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

    pub(super) fn doc_index(&self, doc_id: DocumentId) -> Option<usize> {
        self.tabs.iter().position(|doc| doc.id == doc_id)
    }

    pub(super) fn document_mut(&mut self, doc_id: DocumentId) -> Option<&mut Document> {
        self.tabs.iter_mut().find(|doc| doc.id == doc_id)
    }

    pub(super) fn select_clamped(&mut self, index: usize) {
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else {
            self.active_tab = index.min(self.tabs.len() - 1);
        }
    }

    pub(super) fn remove_tab_at(&mut self, index: usize) -> Option<Document> {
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

    pub(super) fn unsaved_ids_for(&self, pending: &PendingClose) -> Vec<DocumentId> {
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

    pub(super) fn apply_geometry(&mut self, geom: &WindowGeometry) -> bool {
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

    pub(super) fn unsaved_names(&self, pending: &PendingClose) -> Vec<String> {
        let ids = self.unsaved_ids_for(pending);
        self.tabs
            .iter()
            .filter(|doc| ids.contains(&doc.id))
            .map(|doc| doc.title().to_owned())
            .collect()
    }
}
