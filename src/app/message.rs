use std::path::PathBuf;

use meridian_toolkit::{PortalError, prelude::*};

use super::window::{DiskPollResult, PendingClose, WindowId};
use crate::document::DocumentId;

#[derive(Clone, Debug)]
pub enum Message {
    OpenTargets(Vec<OpenTarget>),
    ChooseFiles(WindowId),
    FilesChosen(WindowId, Result<Vec<PathBuf>, PortalError>),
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
        Result<Option<PathBuf>, PortalError>,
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
    SearchDebounceFired(WindowId, DocumentId, u64, bool),
    Undo(WindowId),
    Redo(WindowId),
    Cut(WindowId),
    Copy(WindowId),
    Paste(WindowId),
    PasteText(WindowId, DocumentId, Option<String>),
    SelectAll(WindowId),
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

impl Message {
    pub(super) fn is_editor_event(&self) -> bool {
        matches!(
            self,
            Self::BufferChanged(..)
                | Self::CursorMoved(..)
                | Self::ViewportScrolled(..)
                | Self::SearchDebounceFired(..)
        )
    }

    pub(super) fn is_edit_action(&self) -> bool {
        matches!(
            self,
            Self::Undo(_)
                | Self::Redo(_)
                | Self::Cut(_)
                | Self::Copy(_)
                | Self::Paste(_)
                | Self::PasteText(..)
                | Self::SelectAll(_)
        )
    }

    pub(super) fn is_search(&self) -> bool {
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

    pub(super) fn is_preference(&self) -> bool {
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

    pub(super) fn is_go_to_line(&self) -> bool {
        matches!(
            self,
            Self::ShowGoToLine(_)
                | Self::GoToLineInput(..)
                | Self::GoToLineConfirm(_)
                | Self::GoToLineDismiss(_)
        )
    }

    pub(super) fn is_tab_event(&self) -> bool {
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
