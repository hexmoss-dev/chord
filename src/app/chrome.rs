use meridian_toolkit::prelude::*;

use super::{
    ChordApp,
    message::Message,
    window::{EditorWindow, WindowId},
};
use crate::{preferences::preferences_dialog, tr, views};

impl ChordApp {
    pub(super) fn prepare_window(&self, window: &EditorWindow) -> WindowChrome {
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
}

struct DocToolbarSpec {
    title: String,
    subtitle: Option<String>,
    search_open: bool,
}

pub(super) struct WindowChrome {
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
    pub(super) fn into_body(mut self, cx: &Context) -> Body<Message> {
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

pub(super) fn window_title_for(window: &EditorWindow) -> String {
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
