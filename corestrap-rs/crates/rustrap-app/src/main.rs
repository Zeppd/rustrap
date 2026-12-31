#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;

use eframe::egui;
use rustrap_app::assets::decode_embedded_logo;
use rustrap_app::paths::AppPaths;
use rustrap_app::ui::{RustrapGuiApp, StartupOptions};
use rustrap_app::watcher::{is_watcher_mode, run_headless_watcher};

fn main() -> eframe::Result<()> {
    let paths = AppPaths::discover();
    let args: Vec<String> = std::env::args().collect();

    if is_watcher_mode(&args) {
        run_headless_watcher(paths);
        return Ok(());
    }

    let startup = StartupOptions::from_args(args);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rustrap")
        .with_inner_size([960.0, 620.0])
        .with_min_inner_size([760.0, 500.0]);

    if let Ok(logo) = decode_embedded_logo() {
        viewport = viewport.with_icon(Arc::new(egui::IconData {
            rgba: logo.rgba,
            width: logo.width,
            height: logo.height,
        }));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Rustrap",
        options,
        Box::new(move |cc| {
            #[cfg(windows)]
            let native_hwnd = {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                cc.window_handle().ok().and_then(|h| match h.as_raw() {
                    RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
                    _ => None,
                })
            };
            #[cfg(not(windows))]
            let native_hwnd: Option<isize> = {
                let _ = cc;
                None
            };

            Ok(Box::new(RustrapGuiApp::new_with_options_and_hwnd(
                paths,
                startup,
                native_hwnd,
            )))
        }),
    )
}
