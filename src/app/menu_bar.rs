//! Global menu bar definition for Chord windows, published over
//! `meridian-app-menu-v1` and folded into the in-window menu when no panel
//! host is active.

use meridian_toolkit::{MenuItem, TopMenu};

use super::{
    message::Message,
    window::{EditorWindow, WindowId},
};
use crate::{
    config::{Config, MAX_ZOOM, MIN_ZOOM},
    document::Document,
    tr,
};

struct MenuContext<'a> {
    win_id: WindowId,
    window: &'a EditorWindow,
    doc: Option<&'a Document>,
    config: &'a Config,
    zoom: f32,
}

impl<'a> MenuContext<'a> {
    fn new(window: &'a EditorWindow, config: &'a Config, zoom: f32) -> Self {
        Self {
            win_id: window.id,
            window,
            doc: window.active_document(),
            config,
            zoom,
        }
    }

    fn has_doc(&self) -> bool {
        self.doc.is_some()
    }

    fn has_path(&self) -> bool {
        self.doc.is_some_and(|d| d.path.is_some())
    }

    fn can_undo(&self) -> bool {
        self.doc.is_some_and(|d| d.handle.can_undo())
    }

    fn can_redo(&self) -> bool {
        self.doc.is_some_and(|d| d.handle.can_redo())
    }

    fn has_selection(&self) -> bool {
        self.doc.is_some_and(|d| d.handle.selection().is_some())
    }

    fn can_select_all(&self) -> bool {
        self.doc.is_some_and(|d| !d.handle.is_empty())
    }

    fn has_query(&self) -> bool {
        self.doc.is_some_and(|d| !d.search.params.query.is_empty())
    }
}

pub(super) fn app_menu_preferences(win_id: WindowId) -> MenuItem<Message> {
    MenuItem::new(tr!("action-preferences"), Message::OpenPreferences(win_id))
        .shortcut("<Control>comma")
}

pub(super) fn build(window: &EditorWindow, config: &Config, zoom: f32) -> Vec<TopMenu<Message>> {
    let ctx = MenuContext::new(window, config, zoom);
    vec![
        file_menu(&ctx),
        edit_menu(&ctx),
        view_menu(&ctx),
        window_menu(&ctx),
    ]
}

fn file_menu(ctx: &MenuContext<'_>) -> TopMenu<Message> {
    let wid = ctx.win_id;
    let has_doc = ctx.has_doc();
    TopMenu::new(
        tr!("menu-file"),
        [
            vec![
                MenuItem::new(tr!("action-new-document"), Message::NewTab(wid))
                    .shortcut("<Control>t"),
                MenuItem::new(tr!("action-new-window"), Message::NewWindow)
                    .shortcut("<Control><Shift>n"),
                MenuItem::new(tr!("action-open-ellipsis"), Message::ChooseFiles(wid))
                    .shortcut("<Control>o"),
            ],
            vec![
                MenuItem::new(tr!("action-save"), Message::SaveActive(wid, false))
                    .shortcut("<Control>s")
                    .enabled(has_doc),
                MenuItem::new(tr!("action-save-as"), Message::SaveActive(wid, true))
                    .shortcut("<Control><Shift>s")
                    .enabled(has_doc),
                MenuItem::new(tr!("action-reload"), Message::ReloadActive(wid))
                    .enabled(ctx.has_path()),
            ],
            vec![
                MenuItem::new(tr!("action-close-tab"), Message::RequestCloseActiveTab(wid))
                    .shortcut("<Control>w")
                    .enabled(has_doc),
                MenuItem::new(
                    tr!("shortcut-close-window"),
                    Message::RequestCloseWindow(wid),
                )
                .shortcut("<Control><Shift>w"),
            ],
        ],
    )
    .mnemonic('f')
}

fn edit_menu(ctx: &MenuContext<'_>) -> TopMenu<Message> {
    let wid = ctx.win_id;
    let has_doc = ctx.has_doc();
    let has_selection = ctx.has_selection();
    TopMenu::new(
        tr!("menu-edit"),
        [
            vec![
                MenuItem::new(tr!("action-undo"), Message::Undo(wid))
                    .shortcut("<Control>z")
                    .enabled(ctx.can_undo()),
                MenuItem::new(tr!("action-redo"), Message::Redo(wid))
                    .shortcut("<Control><Shift>z")
                    .enabled(ctx.can_redo()),
            ],
            vec![
                MenuItem::new(tr!("action-cut"), Message::Cut(wid))
                    .shortcut("<Control>x")
                    .enabled(has_selection),
                MenuItem::new(tr!("action-copy"), Message::Copy(wid))
                    .shortcut("<Control>c")
                    .enabled(has_selection),
                MenuItem::new(tr!("action-paste"), Message::Paste(wid))
                    .shortcut("<Control>v")
                    .enabled(has_doc),
                MenuItem::new(tr!("action-select-all"), Message::SelectAll(wid))
                    .shortcut("<Control>a")
                    .enabled(ctx.can_select_all()),
            ],
            edit_search_section(ctx),
            vec![
                MenuItem::new(tr!("action-go-to-line"), Message::ShowGoToLine(wid))
                    .shortcut("<Control>l")
                    .enabled(has_doc),
            ],
        ],
    )
    .mnemonic('e')
}

fn edit_search_section(ctx: &MenuContext<'_>) -> Vec<MenuItem<Message>> {
    let wid = ctx.win_id;
    let has_doc = ctx.has_doc();
    let has_query = ctx.has_query();
    vec![
        MenuItem::new(tr!("action-find"), Message::ShowFind(wid, false))
            .shortcut("<Control>f")
            .enabled(has_doc),
        MenuItem::new(tr!("action-find-replace"), Message::ShowFind(wid, true))
            .shortcut("<Control>h")
            .enabled(has_doc),
        MenuItem::new(tr!("shortcut-find-next"), Message::FindNext(wid))
            .shortcut("<Control>g")
            .enabled(has_query),
        MenuItem::new(tr!("shortcut-find-previous"), Message::FindPrevious(wid))
            .shortcut("<Control><Shift>g")
            .enabled(has_query),
    ]
}

fn indentation_submenu(config: &Config) -> MenuItem<Message> {
    let mut tab_widths = vec![MenuItem::heading(tr!("prefs-tab-width"))];
    for width in [2_usize, 4, 8] {
        tab_widths.push(
            MenuItem::new(width.to_string(), Message::SetTabWidth(width))
                .radio(config.tab_width == width),
        );
    }
    MenuItem::submenu(
        tr!("prefs-section-indentation"),
        [
            vec![
                MenuItem::new(tr!("prefs-insert-spaces"), Message::ToggleInsertSpaces)
                    .checked(config.insert_spaces),
                MenuItem::new(tr!("prefs-auto-indent"), Message::ToggleAutoIndent)
                    .checked(config.auto_indent),
            ],
            tab_widths,
        ],
    )
}

fn view_menu(ctx: &MenuContext<'_>) -> TopMenu<Message> {
    let config = ctx.config;
    TopMenu::new(
        tr!("menu-view"),
        [
            vec![
                MenuItem::new(tr!("action-wrap-text"), Message::ToggleWordWrap)
                    .checked(config.word_wrap),
                MenuItem::new(tr!("action-show-line-numbers"), Message::ToggleLineNumbers)
                    .checked(config.show_line_numbers),
                MenuItem::new(
                    tr!("prefs-highlight-current-line"),
                    Message::ToggleHighlightCurrentLine,
                )
                .checked(config.highlight_current_line),
                MenuItem::new(
                    tr!("prefs-shade-alternate-lines"),
                    Message::ToggleShadeAlternateLines,
                )
                .checked(config.shade_alternate_lines),
            ],
            vec![indentation_submenu(config)],
            vec![
                MenuItem::new(tr!("shortcut-zoom-in"), Message::ZoomIn)
                    .shortcut("<Control>plus")
                    .enabled(ctx.zoom < MAX_ZOOM - 0.001),
                MenuItem::new(tr!("shortcut-zoom-out"), Message::ZoomOut)
                    .shortcut("<Control>minus")
                    .enabled(ctx.zoom > MIN_ZOOM + 0.001),
                MenuItem::new(tr!("shortcut-zoom-reset"), Message::ZoomReset)
                    .shortcut("<Control>0")
                    .enabled((ctx.zoom - 1.0).abs() > 0.001),
            ],
        ],
    )
    .mnemonic('v')
}

fn window_menu(ctx: &MenuContext<'_>) -> TopMenu<Message> {
    let wid = ctx.win_id;
    let multi_tab = ctx.window.tabs.len() > 1;
    let active = ctx.window.active_tab;
    TopMenu::new(
        tr!("menu-window"),
        [
            vec![
                MenuItem::new(tr!("shortcut-next-tab"), Message::NextTab(wid))
                    .shortcut("<Control>Tab")
                    .enabled(multi_tab),
                MenuItem::new(tr!("shortcut-previous-tab"), Message::PreviousTab(wid))
                    .shortcut("<Control><Shift>Tab")
                    .enabled(multi_tab),
            ],
            vec![
                MenuItem::new(
                    tr!("action-move-to-new-window"),
                    Message::MoveTabToNewWindow(wid, active),
                )
                .enabled(multi_tab),
                MenuItem::new(
                    tr!("action-close-others"),
                    Message::RequestCloseOtherTabs(wid, active),
                )
                .enabled(multi_tab),
            ],
        ],
    )
    .mnemonic('w')
}

#[cfg(test)]
mod tests;
