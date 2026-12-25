//! Preferences dialog built with `settings_dialog`, `font_picker_row`,
//! `spin_row`, and `switch_row`.

use meridian_toolkit::prelude::*;

use crate::{
    app::message::Message,
    config::{Config, MAX_FONT_SIZE, MAX_TAB_WIDTH, MIN_FONT_SIZE, MIN_TAB_WIDTH},
    tr,
};

pub fn preferences_dialog(
    config: &Config,
    font_search: &str,
    families: Option<&[FontFamilyInfo]>,
) -> View<Message> {
    let font_section = build_font_section(config, font_search, families);
    let display_section = build_display_section(config);
    let indent_section = build_indentation_section(config);

    settings_dialog(tr!("prefs-title"), Message::ClosePreferences)
        .page(
            tr!("prefs-page-editor"),
            [font_section, display_section, indent_section],
        )
        .key("preferences-dialog")
        .into()
}

fn build_font_section(
    config: &Config,
    font_search: &str,
    families: Option<&[FontFamilyInfo]>,
) -> Section<Message> {
    let mut font_row = font_picker_row(
        tr!("prefs-font-family"),
        config.font_family.as_deref(),
        font_search,
        Message::FontSearchChanged,
        Message::SetFontFamily,
    )
    .subtitle(tr!("prefs-font-family-subtitle"))
    .monospace_only(true)
    .preview_size(config.font_size)
    .on_close(Message::FontSearchChanged(String::new()));
    if let Some(catalog) = families {
        font_row = font_row.families(catalog.iter().cloned());
    }

    let size_row = spin_row(
        tr!("prefs-font-size"),
        f64::from(config.font_size),
        Steps::new(f64::from(MIN_FONT_SIZE), f64::from(MAX_FONT_SIZE), 1.0),
        |points| Message::SetFontSize(points as f32),
    )
    .subtitle(tr!("prefs-font-size-subtitle"));

    section(tr!("prefs-section-font")).rows([View::from(font_row), View::from(size_row)])
}

fn build_display_section(config: &Config) -> Section<Message> {
    section(tr!("prefs-section-display")).rows([
        View::from(switch_row(
            tr!("prefs-show-line-numbers"),
            config.show_line_numbers,
            Message::ToggleLineNumbers,
        )),
        View::from(switch_row(
            tr!("prefs-highlight-current-line"),
            config.highlight_current_line,
            Message::ToggleHighlightCurrentLine,
        )),
        View::from(switch_row(
            tr!("prefs-wrap-text"),
            config.word_wrap,
            Message::ToggleWordWrap,
        )),
        View::from(switch_row(
            tr!("prefs-shade-alternate-lines"),
            config.shade_alternate_lines,
            Message::ToggleShadeAlternateLines,
        )),
    ])
}

fn build_indentation_section(config: &Config) -> Section<Message> {
    let tab_row = spin_row(
        tr!("prefs-tab-width"),
        config.tab_width as f64,
        Steps::new(MIN_TAB_WIDTH as f64, MAX_TAB_WIDTH as f64, 1.0),
        |width| Message::SetTabWidth(width.round() as usize),
    );
    let spaces_row = switch_row(
        tr!("prefs-insert-spaces"),
        config.insert_spaces,
        Message::ToggleInsertSpaces,
    )
    .subtitle(tr!("prefs-insert-spaces-subtitle"));
    let auto_indent_row = switch_row(
        tr!("prefs-auto-indent"),
        config.auto_indent,
        Message::ToggleAutoIndent,
    )
    .subtitle(tr!("prefs-auto-indent-subtitle"));

    section(tr!("prefs-section-indentation")).rows([
        View::from(tab_row),
        View::from(spaces_row),
        View::from(auto_indent_row),
    ])
}
