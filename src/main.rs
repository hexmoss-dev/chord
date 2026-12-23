//! Chord: text editor of the Meridian desktop.

mod app;
mod config;
mod document;
mod i18n;
mod preferences;
mod search;
mod syntax;
mod views;

#[cfg(test)]
mod ui_tests;

use std::process::ExitCode;

use meridian_toolkit::prelude::*;

use crate::{
    app::{ChordApp, Message},
    config::{APP_ID, Config, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, VERSION},
};

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|arg| arg == "--version") {
        println!("chord {VERSION}");
        return ExitCode::SUCCESS;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing_subscriber::filter::LevelFilter::WARN.into())
                .from_env_lossy(),
        )
        .with_writer(std::io::stderr)
        .init();

    let translators = tr!("translator-credits");
    let translators = if translators == "translator-credits" {
        String::new()
    } else {
        translators
    };
    let about = About::default()
        .icon(APP_ID)
        .name(tr!("app-name"))
        .version(VERSION)
        .developer("sachesi")
        .website("https://github.com/hexmoss-dev/chord")
        .issues("https://github.com/hexmoss-dev/chord/issues")
        .license("GPL-3.0-or-later")
        .copyright("© sachesi")
        .comments(tr!("about-summary"))
        .translators(translators);

    let config = Config::load();
    let new_window = std::env::args()
        .skip(1)
        .any(|arg| arg == "--new-window" || arg == "-w");

    let mut program = Program::new(APP_ID)
        .name(tr!("window-title"))
        .size(config.window_width, config.window_height)
        .min_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
        .maximized(config.window_maximized)
        .about(about)
        .on_open(|targets| {
            if targets.is_empty() {
                Vec::new()
            } else {
                vec![Message::OpenTargets(targets.to_vec())]
            }
        });
    if new_window {
        program = program.multi_instance();
    }
    program.run(move |sender| ChordApp::new(sender, config, true))
}
