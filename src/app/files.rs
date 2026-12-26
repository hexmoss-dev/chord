use std::{
    fs,
    path::{Path, PathBuf},
};

use meridian_toolkit::{files, prelude::*};

use super::{
    ChordApp,
    message::Message,
    window::{DiskPollResult, EditorWindow, OverwriteConfirm, PendingClose, WindowId},
};
use crate::{
    document::{DiskStamp, Document, DocumentId, SaveOutcome, path_from_uri},
    tr,
};

impl ChordApp {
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
            let outcome = files::open(asked).await;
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
            let outcome = files::save(saving).await;
            sender.send(Message::SavePathChosen(
                win_id,
                doc_id,
                resume_close,
                outcome,
            ));
        })
        .detach();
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
            Ok(SaveOutcome::Saved) => {
                self.disk_poll_task = None;
                true
            }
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

    pub(super) fn update_file_events(&mut self, message: Message) -> bool {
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
            Message::FilesChosen(win_id, Err(error))
            | Message::SavePathChosen(win_id, _, _, Err(error)) => {
                self.toast_on_window(win_id, tr!("error-chooser", reason = error.to_string()));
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
        let targets: Vec<(WindowId, DocumentId, PathBuf, DiskStamp)> = self
            .windows
            .iter()
            .filter(|win| !win.window_state.suspended)
            .filter_map(|win| {
                let doc = win.active_document()?;
                let expected = doc.disk_stamp?;
                let path = doc.path.clone()?;
                Some((win.id, doc.id, path, expected))
            })
            .collect();
        self.start_disk_poll_task(targets);
    }

    pub(super) fn spawn_disk_poll_for(&mut self, win_id: WindowId) {
        if self.disk_poll_task.is_some() {
            return;
        }
        let target = self.window(win_id).and_then(|win| {
            let doc = win.active_document()?;
            let expected = doc.disk_stamp?;
            Some((win.id, doc.id, doc.path.clone()?, expected))
        });
        if let Some(item) = target {
            self.start_disk_poll_task(vec![item]);
        }
    }

    fn start_disk_poll_task(&mut self, targets: Vec<(WindowId, DocumentId, PathBuf, DiskStamp)>) {
        if targets.is_empty() {
            return;
        }
        self.disk_poll_task = Some(self.sender.spawn_blocking(move || {
            let results = targets
                .into_iter()
                .filter_map(|(win_id, doc_id, path, expected)| {
                    let stamp = DiskStamp::read(&path).ok()?;
                    Some(DiskPollResult {
                        win_id,
                        doc_id,
                        path,
                        expected,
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
                && doc.disk_stamp == Some(item.expected)
            {
                changed |= doc.apply_disk_stamp(item.stamp);
            }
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
        } else {
            self.disk_poll_task = None;
        }
    }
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
