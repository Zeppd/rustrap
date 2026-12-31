use eframe::egui::{self, RichText, ScrollArea, Vec2};

use crate::config::{APP_VERSION, CORESTRAP_URL, DISCORD_URL, GITHUB_URL, HELP_URL, ISSUES_URL};
use crate::state::{AppPage, UpdateStatus};
use crate::theme::Palette;
use crate::ui::RustrapGuiApp;

const WORKSPACE_CRATES: &[(&str, &str)] = &[
    ("corestrap-downloader", "Streaming downloads, MD5 & ZIP"),
    ("corestrap-fastflags", "Atomic FastFlags & 18 allowlisted presets"),
    ("corestrap-activity", "Roblox log tailer & activity parser"),
    ("corestrap-rpc", "Native Discord IPC client"),
    ("corestrap-updater", "GitHub Releases updater & SHA-256"),
    ("corestrap-deployment", "Mirror racing, versions & manifests"),
    ("corestrap-files", "Cache cleaner, backup ZIP & mods sync"),
    ("corestrap-roblox-api", "Thumbnails, Universe/User & ipinfo API"),
    ("rustrap-app", "Pure Rust egui / eframe GUI, Bootstrapper & Session Engine"),
];

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.horizontal(|ui| {
        if ui.button(strings.btn_back).clicked() {
            app.model.navigate(AppPage::LaunchMenu);
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(strings.about_title)
                .size(18.0)
                .strong()
                .color(palette.text),
        );
    });

    ui.add_space(10.0);

    ScrollArea::vertical().show(ui, |ui| {
        render_content(app, ctx, ui, palette);
    });
}

pub fn render_content(
    app: &mut RustrapGuiApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    palette: Palette,
) {
    let strings = app.model.strings();

    // Identity card
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            if let Some(tex) = &app.logo_texture {
                ui.add(egui::Image::new((tex.id(), Vec2::splat(56.0))));
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Rustrap")
                            .size(22.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.label(
                        RichText::new(format!("v{APP_VERSION}"))
                            .size(14.0)
                            .color(palette.accent)
                            .strong(),
                    );
                });
                ui.label(
                    RichText::new(strings.about_subtitle)
                        .size(12.5)
                        .color(palette.muted),
                );
                ui.label(
                    RichText::new(strings.about_attribution)
                        .size(12.0)
                        .color(palette.muted),
                );
            });
        });
    });

    ui.add_space(10.0);

    // Link & Update actions
    let is_checking = matches!(app.model.update_status, UpdateStatus::Checking);
    ui.horizontal_wrapped(|ui| {
        if ui.button(strings.about_link_github).clicked() {
            RustrapGuiApp::open_url(GITHUB_URL);
        }
        if ui.button(strings.about_link_help).clicked() {
            RustrapGuiApp::open_url(HELP_URL);
        }
        if ui.button(strings.about_link_issues).clicked() {
            RustrapGuiApp::open_url(ISSUES_URL);
        }
        if ui.button(strings.about_link_discord).clicked() {
            RustrapGuiApp::open_url(DISCORD_URL);
        }
        if ui.button("Corestrap").clicked() {
            RustrapGuiApp::open_url(CORESTRAP_URL);
        }
        let upd_label = if is_checking {
            strings.btn_checking_updates
        } else {
            strings.btn_check_updates
        };
        if ui
            .add_enabled(!is_checking, RustrapGuiApp::primary_button(upd_label, palette))
            .clicked()
        {
            app.trigger_update_check(ctx);
        }
    });

    ui.add_space(12.0);

    // Rust crates summary
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(strings.about_arch_header)
                .size(14.5)
                .strong()
                .color(palette.text),
        );
        ui.add_space(6.0);
        for (name, desc) in WORKSPACE_CRATES {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(*name)
                        .monospace()
                        .size(12.0)
                        .color(palette.accent),
                );
                ui.label(RichText::new(format!("- {desc}")).size(12.0).color(palette.muted));
            });
        }
    });

    ui.add_space(10.0);

    // Credits card
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(
            RichText::new(strings.about_credits_header)
                .size(14.5)
                .strong()
                .color(palette.text),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(strings.about_credits_body)
                .size(12.0)
                .color(palette.muted),
        );
    });
}
