//! Declarative view builders for the tab bar, search bar, editor surface,
//! status bar, and modal confirmation dialogs.

use std::{path::PathBuf, rc::Rc};

use meridian_toolkit::{
    paint,
    prelude::*,
    style::{self, DIM},
};

use crate::{
    app::{
        message::Message,
        window::{EditorWindow, GoToLineState, OverwriteConfirm, WindowId},
    },
    config::{Config, effective_font_size},
    document::{DiskNotice, Document, DocumentId, parse_line_col, path_from_uri},
    tr,
};

const SEARCH_FIELD_HEIGHT: f32 = 34.0;
const SEARCH_FIELD_RADIUS: f32 = 10.0;
const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const NARROW_SEARCH_WIDTH: f32 = 600.0;
pub const NARROW_STATUS_WIDTH: f32 = 520.0;
const TOGGLE_PILL_MIN_WIDTH: f32 = 38.0;
const DROP_HALO_INSET: f32 = 8.0;
const DROP_HALO_EDGE_RADIUS: f32 = 10.0;

pub fn build_drop_halo(cx: &Context) -> View<Message> {
    let state = cx.window_state();
    let halo = empty()
        .expand()
        .background(paint::ACCENT_SOFT)
        .border(2.0, paint::ACCENT)
        .margin(Insets::all(DROP_HALO_INSET))
        .fade_transition(Spring::QUICK)
        .hidden_from_access()
        .key("drop-halo");
    if state.fullscreen || state.maximized {
        halo.radius(DROP_HALO_EDGE_RADIUS)
    } else {
        halo.radius_within(style::WINDOW_RADIUS, DROP_HALO_INSET)
    }
}

pub fn build_pinned_header(
    window: &EditorWindow,
    taking_tab: bool,
    dragged_tab: Option<usize>,
) -> Option<View<Message>> {
    let mut rows: Vec<View<Message>> = Vec::new();
    if window.tabs.len() > 1 || taking_tab {
        rows.push(build_tab_bar(window, dragged_tab));
    }
    if let Some(doc) = window.active_document() {
        if let Some(notice) = doc.notice {
            rows.push(build_notice_banner(window.id, notice));
        }
        if doc.search.open {
            rows.push(build_search_panel(window.id, doc, window.width));
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(column(rows).spacing(4.0).into())
}

fn build_tab_bar(window: &EditorWindow, dragged_tab: Option<usize>) -> View<Message> {
    let win_id = window.id;
    let tab_count = window.tabs.len();
    let active = window.active_tab;
    let mut bar = tab_bar_items(
        build_tab_items(window),
        active,
        move |idx| Message::SelectTab(win_id, idx),
        move |idx| Message::RequestCloseTab(win_id, idx),
    )
    .on_new_tab(Message::NewTab(win_id))
    .on_move(
        move |idx, phase| Message::DragTab(win_id, idx, phase),
        move |idx| Message::TabOver(win_id, idx),
    )
    .dragged(dragged_tab)
    .on_detach(|_| Message::DetachTab)
    .tab_menu(move |idx| tab_context_menu(win_id, tab_count, idx));
    if tab_count > 1 {
        bar = bar.on_wheel(move |dx, dy| {
            let step = if dy == 0.0 { dx } else { dy };
            let next = if step > 0.0 {
                (active + 1) % tab_count
            } else if step < 0.0 {
                (active + tab_count - 1) % tab_count
            } else {
                active
            };
            Message::SelectTab(win_id, next)
        });
    }
    // TabBar already reserves 8 px on the left for tab shadow room.
    bar.margin(Insets {
        top: 0.0,
        right: 8.0,
        bottom: 4.0,
        left: 0.0,
    })
    .key(("tab-bar", win_id.0))
    .into()
}

fn build_tab_items(window: &EditorWindow) -> Vec<TabItem<Message>> {
    window
        .tabs
        .iter()
        .map(|doc| {
            let mut tab = TabItem::new(doc.title())
                .modified(doc.is_modified())
                .key(doc.id);
            let folder = doc.folder();
            if !folder.is_empty() {
                tab = tab.subtitle(folder);
            }
            let tip = doc.tooltip();
            if !tip.is_empty() {
                tab = tab.tooltip(tip);
            }
            tab
        })
        .collect()
}

fn tab_context_menu(win_id: WindowId, tab_count: usize, idx: usize) -> Vec<Vec<MenuItem<Message>>> {
    let mut actions = vec![MenuItem::new(
        tr!("action-close-tab"),
        Message::RequestCloseTab(win_id, idx),
    )];
    if tab_count > 1 {
        actions.push(MenuItem::new(
            tr!("action-close-others"),
            Message::RequestCloseOtherTabs(win_id, idx),
        ));
        actions.push(MenuItem::new(
            tr!("action-move-to-new-window"),
            Message::MoveTabToNewWindow(win_id, idx),
        ));
    }
    vec![actions]
}

fn build_notice_banner(win_id: WindowId, notice: DiskNotice) -> View<Message> {
    let text = match notice {
        DiskNotice::ExternallyModified => tr!("notice-file-changed"),
        DiskNotice::ExternallyModifiedUnsaved => tr!("notice-file-changed-unsaved"),
        DiskNotice::DeletedOnDisk => tr!("notice-file-deleted"),
        DiskNotice::LossyUtf8 => tr!("notice-lossy-utf8"),
    };
    let mut bar = banner(text)
        .warning()
        .on_dismiss(Message::DismissNotice(win_id));
    if notice.offers_reload() {
        bar = bar.action(tr!("action-reload"), Message::ReloadActive(win_id));
    }
    bar.key(("disk-notice", win_id.0)).into()
}

fn build_search_panel(win_id: WindowId, doc: &Document, window_width: f32) -> View<Message> {
    let narrow = window_width < NARROW_SEARCH_WIDTH;
    let mut rows = build_find_rows(win_id, doc, narrow);
    if doc.search.replace_open {
        rows.extend(build_replace_rows(win_id, doc, narrow));
    }
    let panel: View<Message> = column(rows)
        .spacing(6.0)
        .margin(Insets::xy(10.0, 8.0))
        .into();
    overlay![panel]
        .background(Paint::Foreground(0.04))
        .shortcut("Escape", Message::CloseSearch(win_id))
        .key(("search-panel", win_id.0))
        .into()
}

fn build_find_entry_pill(win_id: WindowId, doc: &Document, narrow: bool) -> View<Message> {
    let min_width = if narrow { 100.0 } else { 180.0 };
    let query_field = entry(&doc.search.params.query)
        .placeholder(tr!("search-find-placeholder"))
        .accessible_name(tr!("search-find-placeholder"))
        .on_input(move |text| Message::SearchQueryChanged(win_id, text))
        .align(Align::Fill, Align::Center)
        .margin(Insets::x(10.0))
        .key(("find-entry", win_id.0));
    let mut field_pill: View<Message> = overlay![query_field]
        .min_size(min_width, SEARCH_FIELD_HEIGHT)
        .radius(SEARCH_FIELD_RADIUS)
        .clip()
        .background(Paint::Foreground(0.1))
        .focus_within()
        .on_key(move |key| {
            if !key.pressed
                || !matches!(
                    key.keysym,
                    Keysym::Return | Keysym::KP_Enter | Keysym::ISO_Enter
                )
                || key.modifiers.control
                || key.modifiers.alt
                || key.modifiers.logo
            {
                return None;
            }
            Some(if key.modifiers.shift {
                Message::FindPrevious(win_id)
            } else {
                Message::FindNext(win_id)
            })
        })
        .expand_width()
        .into();
    if let Some(error) = &doc.search.regex_error {
        field_pill = field_pill.border(1.0, paint::ERROR).tooltip(error.clone());
    }
    field_pill
}

fn build_match_count(win_id: WindowId, doc: &Document) -> Option<View<Message>> {
    let count_text = match_count_label(doc);
    if count_text.is_empty() {
        return None;
    }
    let mut lbl = label(count_text)
        .font(Font::SMALL)
        .align(Align::Center, Align::Center)
        .key(("match-count", win_id.0));
    if let Some(error) = &doc.search.regex_error {
        lbl = lbl.color(paint::ERROR).tooltip(error.clone());
    } else {
        lbl = lbl.opacity(DIM);
    }
    Some(lbl.into())
}

fn build_find_rows(win_id: WindowId, doc: &Document, narrow: bool) -> Vec<View<Message>> {
    let search = &doc.search;
    let has_matches = !search.matches.is_empty();
    let field_pill = build_find_entry_pill(win_id, doc, narrow);
    let count_view = build_match_count(win_id, doc);
    let prev_btn = icon_button("go-up-symbolic", tr!("action-previous-match"))
        .flat()
        .small()
        .enabled(has_matches)
        .on_press(Message::FindPrevious(win_id));
    let next_btn = icon_button("go-down-symbolic", tr!("action-next-match"))
        .flat()
        .small()
        .enabled(has_matches)
        .on_press(Message::FindNext(win_id));
    let case_btn = toggle_pill(
        "Aa",
        tr!("action-match-case"),
        search.params.case_sensitive,
        Message::ToggleSearchCase(win_id),
    );
    let word_btn = toggle_pill(
        "W",
        tr!("action-whole-words"),
        search.params.whole_word,
        Message::ToggleSearchWholeWord(win_id),
    );
    let regex_btn = toggle_pill(
        ".*",
        tr!("action-regex"),
        search.params.regex,
        Message::ToggleSearchRegex(win_id),
    );
    let replace_toggle = icon_button("edit-find-replace-symbolic", tr!("action-toggle-replace"))
        .flat()
        .small()
        .active(search.replace_open)
        .on_press(Message::ToggleReplaceBar(win_id));
    let close_btn = icon_button("window-close-symbolic", tr!("action-close-search"))
        .flat()
        .small()
        .on_press(Message::CloseSearch(win_id));

    if narrow {
        let primary = row![field_pill, prev_btn, next_btn, close_btn]
            .spacing(6.0)
            .align(Align::Fill, Align::Center)
            .into();
        let options = row![
            ..count_view,
            empty().expand_width(),
            case_btn,
            word_btn,
            regex_btn,
            replace_toggle,
        ]
        .spacing(6.0)
        .align(Align::Fill, Align::Center)
        .into();
        vec![primary, options]
    } else {
        vec![
            row![
                field_pill,
                ..count_view,
                prev_btn,
                next_btn,
                case_btn,
                word_btn,
                regex_btn,
                replace_toggle,
                close_btn,
            ]
            .spacing(6.0)
            .align(Align::Fill, Align::Center)
            .into(),
        ]
    }
}

fn build_replace_rows(win_id: WindowId, doc: &Document, narrow: bool) -> Vec<View<Message>> {
    let min_width = if narrow { 100.0 } else { 180.0 };
    let has_matches = !doc.search.matches.is_empty();
    let replace_field = entry(&doc.search.replacement)
        .placeholder(tr!("search-replace-placeholder"))
        .accessible_name(tr!("search-replace-placeholder"))
        .on_input(move |text| Message::ReplaceTextChanged(win_id, text))
        .on_submit(Message::ReplaceOne(win_id))
        .align(Align::Fill, Align::Center)
        .margin(Insets::x(10.0))
        .key(("replace-entry", win_id.0));
    let field_pill = overlay![replace_field]
        .min_size(min_width, SEARCH_FIELD_HEIGHT)
        .radius(SEARCH_FIELD_RADIUS)
        .clip()
        .background(Paint::Foreground(0.1))
        .focus_within()
        .expand_width();
    let replace_btn = button(tr!("action-replace"))
        .flat()
        .small()
        .enabled(has_matches)
        .on_press(Message::ReplaceOne(win_id));
    let replace_all_btn = button(tr!("action-replace-all"))
        .flat()
        .small()
        .enabled(has_matches)
        .on_press(Message::ReplaceAll(win_id));

    if narrow {
        vec![
            row![field_pill].align(Align::Fill, Align::Center).into(),
            row![empty().expand_width(), replace_btn, replace_all_btn]
                .spacing(6.0)
                .align(Align::Fill, Align::Center)
                .into(),
        ]
    } else {
        vec![
            row![field_pill, replace_btn, replace_all_btn]
                .spacing(6.0)
                .align(Align::Fill, Align::Center)
                .into(),
        ]
    }
}

fn toggle_pill(
    caption: &str,
    accessible: String,
    active: bool,
    on_press: Message,
) -> Button<Message> {
    button(caption)
        .flat()
        .small()
        .min_size(TOGGLE_PILL_MIN_WIDTH, 28.0)
        .tooltip(accessible.clone())
        .accessible_name(accessible)
        .active(active)
        .on_press(on_press)
}

fn match_count_label(doc: &Document) -> String {
    if doc.search.params.query.is_empty() {
        return String::new();
    }
    if doc.search.regex_error.is_some() {
        return tr!("search-invalid-regex");
    }
    let total = doc.search.matches.len();
    if total == 0 {
        return tr!("search-no-results");
    }
    match doc.search.active_match {
        Some(idx) => tr!("search-match-of", current = idx + 1, total = total),
        None => tr!("search-results-count", count = total),
    }
}

struct ActiveEditorParts {
    doc_id: DocumentId,
    handle: CodeEditorHandle,
    highlighter: Rc<dyn SyntaxHighlighter>,
    highlights: Vec<CodeMatch>,
    active_match: Option<usize>,
    indent_with_spaces: bool,
    uses_windowed_highlights: bool,
    config: Rc<Config>,
    zoom: f32,
    status: View<Message>,
}

pub struct EditorAreaParts {
    win_id: WindowId,
    active: Option<ActiveEditorParts>,
}

pub fn prepare_editor_area(
    window: &EditorWindow,
    config: &Rc<Config>,
    zoom: f32,
) -> EditorAreaParts {
    let active = window.active_document().map(|doc| {
        let (highlights, active_match) = doc.visible_search_highlights();
        ActiveEditorParts {
            doc_id: doc.id,
            handle: doc.handle.clone(),
            highlighter: Rc::clone(&doc.highlighter) as Rc<dyn SyntaxHighlighter>,
            highlights,
            active_match,
            indent_with_spaces: doc.effective_indent_with_spaces(config.insert_spaces),
            uses_windowed_highlights: doc.uses_windowed_highlights(),
            config: Rc::clone(config),
            zoom,
            status: build_status_bar(window.id, doc, config, zoom, window.width),
        }
    });
    EditorAreaParts {
        win_id: window.id,
        active,
    }
}

impl EditorAreaParts {
    pub fn into_view(self, top_inset: f32, bottom_inset: f32) -> View<Message> {
        let win_id = self.win_id;
        let Some(parts) = self.active else {
            return build_empty_view(win_id, top_inset, bottom_inset);
        };
        let doc_id = parts.doc_id;
        let mut editor = code_editor(&parts.handle)
            .highlighter_rc(parts.highlighter)
            .show_line_numbers(parts.config.show_line_numbers)
            .shade_alternate_lines(parts.config.shade_alternate_lines)
            .highlight_current_line(parts.config.highlight_current_line)
            .word_wrap(parts.config.word_wrap)
            .font_family(parts.config.font_family.clone())
            .font_size(effective_font_size(parts.config.font_size, parts.zoom))
            .indent_with_spaces(parts.indent_with_spaces)
            .tab_width(parts.config.tab_width)
            .auto_indent(parts.config.auto_indent)
            .scroll_insets(top_inset, 0.0)
            .highlights(parts.highlights, parts.active_match)
            .on_change(move |_| Message::BufferChanged(win_id, doc_id))
            .on_cursor(move |_| Message::CursorMoved(win_id, doc_id));
        if parts.uses_windowed_highlights {
            editor = editor.on_scroll(move |_, _| Message::ViewportScrolled(win_id, doc_id));
        }
        let editor = editor
            .accessible_name(tr!("editor-accessible-name"))
            .on_drop(move |event| handle_file_drop(win_id, event))
            .key(("editor", doc_id.0))
            .expand();

        let mut status = parts.status;
        if bottom_inset > 0.0 {
            status = status.margin(Insets {
                bottom: bottom_inset,
                ..Insets::default()
            });
        }
        col![editor, status]
            .expand()
            .on_drop(move |event| handle_file_drop(win_id, event))
            .into()
    }
}

fn handle_file_drop(win_id: WindowId, event: DropEvent) -> Option<Message> {
    match event.phase {
        DropPhase::Over => {
            (event.carried == DragData::Files).then_some(Message::FileDropHover(win_id, true))
        }
        DropPhase::Dropped(DropData::Files(uris)) => {
            let paths: Vec<PathBuf> = uris.iter().filter_map(|uri| path_from_uri(uri)).collect();
            if paths.is_empty() {
                Some(Message::FileDropHover(win_id, false))
            } else {
                Some(Message::FilesDropped(win_id, paths))
            }
        }
        DropPhase::Left | DropPhase::Dropped(_) => Some(Message::FileDropHover(win_id, false)),
    }
}

fn build_empty_view(win_id: WindowId, top_inset: f32, bottom_inset: f32) -> View<Message> {
    empty_state("text-x-generic-symbolic", tr!("empty-title"))
        .description(tr!("empty-description"))
        .action(tr!("action-new-document"), Message::NewTab(win_id))
        .margin(Insets {
            top: top_inset,
            bottom: bottom_inset,
            ..Insets::default()
        })
        .on_drop(move |event| handle_file_drop(win_id, event))
        .into()
}

fn build_status_bar(
    win_id: WindowId,
    doc: &Document,
    config: &Config,
    zoom: f32,
    window_width: f32,
) -> View<Message> {
    let narrow = window_width < NARROW_STATUS_WIDTH;
    let (line, col) = doc.handle.cursor_line_col();
    let position_btn = button(tr!("status-line-col", line = line, col = col))
        .flat()
        .small()
        .on_press(Message::ShowGoToLine(win_id));

    let indent_label = if doc.effective_indent_with_spaces(config.insert_spaces) {
        tr!("status-spaces", width = config.tab_width)
    } else {
        tr!("status-tabs", width = config.tab_width)
    };
    let zoom_percent = (zoom * 100.0).round() as u32;
    let zoom_btn = (zoom_percent != 100).then(|| {
        button(tr!("status-zoom", percent = zoom_percent))
            .flat()
            .small()
            .on_press(Message::ZoomReset)
    });
    let encoding_view = (!narrow).then(|| {
        label(doc.encoding.label())
            .font(Font::SMALL)
            .opacity(DIM)
            .align(Align::Center, Align::Center)
    });
    let line_ending_view = (!narrow).then(|| {
        label(doc.line_ending_label())
            .font(Font::SMALL)
            .opacity(DIM)
            .align(Align::Center, Align::Center)
    });

    let separator = empty()
        .min_size(0.0, 1.0)
        .background(Paint::Foreground(style::LINE))
        .hidden_from_access();
    let bar = row![
        position_btn,
        empty().expand_width(),
        ..zoom_btn,
        label(doc.highlighter.syntax_name().to_owned())
            .font(Font::SMALL)
            .ellipsize()
            .opacity(DIM)
            .align(Align::Center, Align::Center),
        label(indent_label)
            .font(Font::SMALL)
            .opacity(DIM)
            .align(Align::Center, Align::Center),
        ..encoding_view,
        ..line_ending_view,
    ]
    .spacing(if narrow { 8.0 } else { 12.0 })
    .align(Align::Fill, Align::Center)
    .margin(Insets::x(10.0));

    col![separator, overlay![bar].min_size(0.0, STATUS_BAR_HEIGHT)].into()
}

pub fn build_go_to_line_dialog(
    win_id: WindowId,
    state: &GoToLineState,
    current_line: usize,
    total_lines: usize,
) -> View<Message> {
    let valid = parse_line_col(&state.input).is_some();
    let invalid = !state.input.trim().is_empty() && !valid;
    let mut input_field = entry(&state.input)
        .placeholder(tr!("goto-placeholder"))
        .accessible_name(tr!("goto-placeholder"))
        .autofocus()
        .on_input(move |text| Message::GoToLineInput(win_id, text))
        .align(Align::Fill, Align::Center)
        .margin(Insets::x(10.0))
        .key(("goto-entry", win_id.0));
    if valid {
        input_field = input_field.on_submit(Message::GoToLineConfirm(win_id));
    }
    let mut field_pill: View<Message> = overlay![input_field]
        .min_size(0.0, SEARCH_FIELD_HEIGHT)
        .radius(SEARCH_FIELD_RADIUS)
        .clip()
        .background(Paint::Foreground(0.1))
        .focus_within()
        .expand_width()
        .into();
    if invalid {
        field_pill = field_pill.border(1.0, paint::ERROR);
    }

    let error_label = invalid.then(|| {
        label(tr!("goto-invalid"))
            .font(Font::SMALL)
            .color(paint::ERROR)
            .wrap()
    });
    let content = col![
        label(tr!("goto-hint", line = current_line, total = total_lines))
            .wrap()
            .opacity(DIM),
        field_pill,
        ..error_label,
    ]
    .spacing(12.0)
    .margin(Insets::xy(24.0, 12.0));

    form_dialog(tr!("goto-title"), content)
        .cancel(tr!("action-cancel"), Message::GoToLineDismiss(win_id))
        .confirm(
            tr!("action-go"),
            valid.then_some(Message::GoToLineConfirm(win_id)),
        )
        .key(("goto-dialog", win_id.0))
        .into()
}

pub fn build_unsaved_close_alert(win_id: WindowId, unsaved_names: &[String]) -> View<Message> {
    let single = unsaved_names.len() == 1;
    let body = if single {
        tr!("alert-save-changes-single", name = &unsaved_names[0])
    } else {
        tr!("alert-save-changes-many", count = unsaved_names.len())
    };
    let discard_label = if single {
        tr!("action-discard")
    } else {
        tr!("action-discard-all")
    };
    let save_label = if single {
        tr!("action-save")
    } else {
        tr!("action-save-all")
    };
    alert(tr!("alert-save-changes-title"))
        .body(body)
        .answer(
            tr!("action-cancel"),
            Answer::Plain,
            Message::CancelPendingClose(win_id),
        )
        .answer(
            discard_label,
            Answer::Destructive,
            Message::DiscardPendingClose(win_id),
        )
        .answer(
            save_label,
            Answer::Suggested,
            Message::SavePendingClose(win_id),
        )
        .key(("unsaved-alert", win_id.0))
        .into()
}

pub fn build_overwrite_alert(win_id: WindowId, confirm: &OverwriteConfirm) -> View<Message> {
    alert(tr!("alert-overwrite-title"))
        .body(tr!("alert-overwrite-body", name = &confirm.file_name))
        .answer(
            tr!("action-cancel"),
            Answer::Plain,
            Message::CancelOverwrite(win_id),
        )
        .answer(
            tr!("action-replace"),
            Answer::Destructive,
            Message::ConfirmOverwrite(win_id),
        )
        .key(("overwrite-alert", win_id.0))
        .into()
}
