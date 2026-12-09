//! trek — a behavioural port of PCManFM to Rust and GTK 4.
//!
//! This crate only wires widgets to `trek-core` (decisions) and
//! `trek-fs` (GIO); it holds no file-operation logic of its own.

mod actions;
mod app;
mod bookmarks;
mod cli;
mod clipboard;
mod debug;
mod dialogs;
mod filemanager1;
mod listeners;
mod logging;
mod menubar;
mod open;
mod ops;
mod settings;
mod sidepane;
mod tab;
mod theme;
mod view;
mod volumes;
mod window;

use std::ffi::OsString;

fn main() -> gtk::glib::ExitCode {
    debug::mark_start();
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // Keep-open terminal supervisor: must run before GApplication sees argv.
    if let Some(result) = trek_fs::terminal::supervise_if_requested(&args) {
        match result {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    prefer_gl_renderer();
    logging::init();
    app::run(&args)
}

/// Draws with GTK's GL renderer unless `GSK_RENDERER` says otherwise.
///
/// GTK 4 picks Vulkan by default, and setting up a Vulkan device costs about
/// 55 ms before the first frame (NVIDIA, measured with
/// scripts/agent/latency.sh); GL draws the same frames. GTK still falls back
/// on its own list when GL cannot be used. The empty `TREK_HOST_GSK_RENDERER`
/// tells `trek_fs::terminal::host_environment` that the variable was unset,
/// so programs trek starts keep their own default renderer.
fn prefer_gl_renderer() {
    const NAME: &str = "GSK_RENDERER";
    if std::env::var_os(NAME).is_some() {
        return;
    }
    let host = format!("{}{NAME}", trek_fs::terminal::HOST_PREFIX);
    // SAFETY: called first thing in main, before GTK, GLib or anything else
    // has started a thread that could read the environment.
    unsafe {
        std::env::set_var(NAME, "gl");
        std::env::set_var(host, "");
    }
}
