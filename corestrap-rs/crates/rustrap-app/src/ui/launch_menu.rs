use eframe::egui::{self, Align, Layout, RichText, Vec2};

use crate::bootstrapper::LaunchTarget;
use crate::config::{APP_VERSION, GITHUB_URL, HELP_URL, ROBLOX_COMMUNITY_URL};
use crate::state::{AppPage, UpdateStatus};
use crate::theme::Palette;
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    // Top bar: badge + quick Theme & Language toggles
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("v{APP_VERSION} • {}", strings.badge_preview))
                .size(11.5)
                .color(palette.accent)
                .strong(),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let lang_btn = app.model.locale.short_label();
            if ui.small_button(lang_btn).clicked() {
                let next = app.model.locale.toggle();
                app.model.set_locale(next);
            }

            let theme_text = format!(
                "{}: {}",
                strings.theme_label,
                RustrapGuiApp::theme_label(app.model.settings.theme, strings)
            );
            if ui.small_button(theme_text).clicked() {
                let next = app.model.settings.theme.cycle();
                app.model.set_theme(next);
            }
        });
    });

    ui.add_space(40.0);

    let max_w = 580.0_f32.min(ui.available_width());
    let side_pad = ((ui.available_width() - max_w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(side_pad);
        ui.vertical(|ui| {
            ui.set_width(max_w);

            // Centered logo + wordmark
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let total_w = 190.0;
                    let pad = ((ui.available_width() - total_w) / 2.0).max(0.0);
                    ui.add_space(pad);

                    if let Some(tex) = &app.logo_texture {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(56.0))));
                    }
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Rustrap")
                            .size(36.0)
                            .strong()
                            .color(palette.text),
                    );
                });
            });

            ui.add_space(28.0);

            // Player launch card
            let player_sub = match (&app.model.player_exe, &app.model.player_version_guid) {
                (Some(_), Some(guid)) => format!("{} ({guid})", strings.player_installed),
                (Some(_), None) => strings.player_installed.to_string(),
                (None, _) => strings.player_not_found.to_string(),
            };
            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(strings.player_title)
                                .size(16.0)
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(RichText::new(player_sub).size(12.0).color(palette.muted));
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_sized(
                                [124.0, 36.0],
                                RustrapGuiApp::primary_button(strings.btn_launch, palette),
                            )
                            .clicked()
                        {
                            app.start_bootstrapper(ctx, LaunchTarget::Player, false, Vec::new());
                        }
                    });
                });
            });

            ui.add_space(10.0);

            // Studio launch card
            let studio_sub = match (&app.model.studio_exe, &app.model.studio_version_guid) {
                (Some(_), Some(guid)) => format!("{} ({guid})", strings.studio_installed),
                (Some(_), None) => strings.studio_installed.to_string(),
                (None, _) => strings.studio_not_found.to_string(),
            };
            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(strings.studio_title)
                                .size(16.0)
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(RichText::new(studio_sub).size(12.0).color(palette.muted));
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_sized(
                                [124.0, 36.0],
                                RustrapGuiApp::primary_button(strings.btn_launch, palette),
                            )
                            .clicked()
                        {
                            app.start_bootstrapper(ctx, LaunchTarget::Studio, false, Vec::new());
                        }
                    });
                });
            });

            if app.model.session.running {
                ui.add_space(10.0);
                RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(strings.session_active_title)
                                        .size(13.5)
                                        .strong()
                                        .color(palette.ok),
                                );
                                if app.model.session.rpc_connected {
                                    ui.label(
                                        RichText::new(format!(
                                            "• {}",
                                            strings.session_rpc_connected
                                        ))
                                        .size(11.5)
                                        .color(palette.accent),
                                    );
                                }
                            });
                            let detail = if app.model.session.in_game
                                && !app.model.session.game_name.is_empty()
                            {
                                match &app.model.session.server_location {
                                    Some(loc) => format!(
                                        "{} • {}: {}",
                                        app.model.session.game_name,
                                        strings.session_server_location,
                                        loc
                                    ),
                                    None => app.model.session.game_name.clone(),
                                }
                            } else {
                                strings.session_waiting_game.to_string()
                            };
                            ui.label(RichText::new(detail).size(12.0).color(palette.muted));
                        });
                    });
                });
            }

            ui.add_space(22.0);

            // Secondary action row
            let is_checking = matches!(app.model.update_status, UpdateStatus::Checking);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let group_w = 340.0;
                    let pad = ((ui.available_width() - group_w) / 2.0).max(0.0);
                    ui.add_space(pad);

                    if ui.button(strings.btn_settings).clicked() {
                        app.model.navigate(AppPage::Settings);
                    }
                    if ui.button(strings.btn_about).clicked() {
                        app.model.navigate(AppPage::About);
                    }
                    let upd_label = if is_checking {
                        strings.btn_checking_updates
                    } else {
                        strings.btn_check_updates
                    };
                    if ui
                        .add_enabled(!is_checking, egui::Button::new(upd_label))
                        .clicked()
                    {
                        app.trigger_update_check(ctx);
                    }
                });
            });

            ui.add_space(32.0);

            // Footer links
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} {APP_VERSION}", strings.footer_version_prefix))
                        .size(12.0)
                        .color(palette.muted),
                );
                if ui.link(strings.btn_about).clicked() {
                    app.model.navigate(AppPage::About);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link(strings.footer_help).clicked() {
                        RustrapGuiApp::open_url(HELP_URL);
                    }
                    if ui.link(strings.footer_community).clicked() {
                        RustrapGuiApp::open_url(ROBLOX_COMMUNITY_URL);
                    }
                    if ui.link(strings.footer_github).clicked() {
                        RustrapGuiApp::open_url(GITHUB_URL);
                    }
                });
            });
        });
    });
}
