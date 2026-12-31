use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Stroke, Vec2, ViewportCommand};

use crate::config::APP_VERSION;
use crate::dialogs;
use crate::installer::{
    launch_installed_exe, perform_install, perform_uninstall, InstallContext, UninstallOptions,
};
use crate::state::AppPage;
use crate::theme::Palette;
use crate::ui::RustrapGuiApp;

pub fn render_installer(
    app: &mut RustrapGuiApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    palette: Palette,
) {
    let strings = app.model.strings();

    // Top bar: Setup badge + quick Theme & Language toggles
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("v{APP_VERSION} • {}", strings.inst_badge))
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

    ui.add_space(18.0);

    let max_w = 580.0_f32.min(ui.available_width());
    let side_pad = ((ui.available_width() - max_w) / 2.0).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(side_pad);
        ui.vertical(|ui| {
            ui.set_width(max_w);

            // Header with logo
            ui.horizontal(|ui| {
                if let Some(tex) = &app.logo_texture {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(48.0))));
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    let is_upgrade = matches!(
                        app.model.installer.context,
                        InstallContext::Upgrade { .. }
                    );
                    let title = if is_upgrade {
                        strings.inst_title_upgrade
                    } else {
                        strings.inst_title
                    };
                    ui.label(RichText::new(title).size(22.0).strong().color(palette.text));
                    let subtitle = if is_upgrade {
                        strings.inst_subtitle_upgrade
                    } else {
                        strings.inst_subtitle
                    };
                    ui.label(RichText::new(subtitle).size(12.5).color(palette.muted));
                });
            });

            ui.add_space(16.0);

            if let Some(installed_exe) = app.model.installer.installed_exe.clone() {
                // Completed card
                RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        RichText::new(strings.inst_done_title)
                            .size(16.0)
                            .strong()
                            .color(palette.ok),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            strings.inst_location_label,
                            installed_exe.display()
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [160.0, 36.0],
                                RustrapGuiApp::primary_button(strings.inst_btn_launch, palette),
                            )
                            .clicked()
                        {
                            match launch_installed_exe(&installed_exe) {
                                Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                                Err(err) => app.model.installer.error = Some(err),
                            }
                        }
                        if ui.button(strings.inst_btn_close).clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    });
                });
                return;
            }

            // Install location card
            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(strings.inst_location_label)
                        .size(13.5)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut app.model.installer.install_dir_text)
                            .desired_width(ui.available_width() - 96.0),
                    );
                    if ui.button(strings.btn_browse).clicked() {
                        if let Some(folder) = dialogs::pick_folder(strings.inst_location_label) {
                            app.model.installer.install_dir_text =
                                folder.to_string_lossy().into_owned();
                        } else if !dialogs::native_dialogs_available() {
                            app.model.status_banner =
                                Some((false, strings.native_dialog_unavailable.to_string()));
                        }
                    }
                });
            });

            ui.add_space(10.0);

            // Install options card
            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(strings.inst_options_header)
                        .size(13.5)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);
                ui.checkbox(
                    &mut app.model.installer.create_desktop_shortcut,
                    strings.inst_opt_desktop,
                );
                ui.checkbox(
                    &mut app.model.installer.create_start_menu_shortcut,
                    strings.inst_opt_start_menu,
                );
                ui.checkbox(
                    &mut app.model.installer.register_roblox_protocol,
                    strings.inst_opt_protocol,
                );
                ui.checkbox(
                    &mut app.model.installer.register_windows_uninstall,
                    strings.inst_opt_uninstall,
                );
            });

            if let Some(ref err) = app.model.installer.error {
                ui.add_space(10.0);
                ui.colored_label(palette.err, err);
            }

            ui.add_space(16.0);

            // Action buttons
            let is_upgrade = matches!(app.model.installer.context, InstallContext::Upgrade { .. });
            let install_label = if is_upgrade {
                strings.inst_btn_upgrade
            } else {
                strings.inst_btn_install
            };

            ui.horizontal(|ui| {
                if ui
                    .add_sized(
                        [180.0, 38.0],
                        RustrapGuiApp::primary_button(install_label, palette),
                    )
                    .clicked()
                {
                    app.model.installer.error = None;
                    match std::env::current_exe() {
                        Ok(src) => {
                            let opts = app.model.installer.to_install_options();
                            match perform_install(&src, &opts) {
                                Ok(res) => {
                                    app.model.installer.installed_exe = Some(res.installed_exe);
                                }
                                Err(err) => {
                                    app.model.installer.error = Some(err);
                                }
                            }
                        }
                        Err(e) => {
                            app.model.installer.error =
                                Some(format!("Failed to resolve installer path: {e}"));
                        }
                    }
                }

                ui.add_space(8.0);
                if ui.button(strings.inst_btn_portable).clicked() {
                    app.model.navigate(AppPage::LaunchMenu);
                }
            });
        });
    });
}

pub fn render_uninstaller(
    app: &mut RustrapGuiApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    palette: Palette,
) {
    let strings = app.model.strings();

    ui.add_space(30.0);

    let max_w = 540.0_f32.min(ui.available_width());
    let side_pad = ((ui.available_width() - max_w) / 2.0).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(side_pad);
        ui.vertical(|ui| {
            ui.set_width(max_w);

            ui.horizontal(|ui| {
                if let Some(tex) = &app.logo_texture {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(48.0))));
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(strings.uninst_title)
                            .size(22.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.label(
                        RichText::new(strings.uninst_subtitle)
                            .size(12.5)
                            .color(palette.muted),
                    );
                });
            });

            ui.add_space(16.0);

            if app.model.installer.uninstall_completed {
                RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        RichText::new(strings.uninst_done_title)
                            .size(15.0)
                            .strong()
                            .color(palette.ok),
                    );
                    ui.add_space(12.0);
                    if ui
                        .add_sized(
                            [130.0, 34.0],
                            RustrapGuiApp::primary_button(strings.inst_btn_close, palette),
                        )
                        .clicked()
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
                return;
            }

            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        strings.inst_location_label,
                        app.model.paths.base.display()
                    ))
                    .size(12.0)
                    .color(palette.muted),
                );
                ui.add_space(10.0);
                ui.checkbox(
                    &mut app.model.installer.keep_config_on_uninstall,
                    strings.uninst_keep_config,
                );
            });

            if let Some(ref err) = app.model.installer.error {
                ui.add_space(10.0);
                ui.colored_label(palette.err, err);
            }

            ui.add_space(16.0);

            ui.horizontal(|ui| {
                let danger_btn = egui::Button::new(
                    RichText::new(strings.uninst_btn_confirm)
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(palette.err)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(7));

                if ui.add_sized([170.0, 38.0], danger_btn).clicked() {
                    app.model.installer.error = None;
                    let install_dir = PathBuf::from(app.model.installer.install_dir_text.trim());
                    let opts = UninstallOptions {
                        install_dir: if install_dir.as_os_str().is_empty() {
                            app.model.paths.base.clone()
                        } else {
                            install_dir
                        },
                        keep_config: app.model.installer.keep_config_on_uninstall,
                    };
                    match perform_uninstall(&opts, &app.model.paths) {
                        Ok(()) => {
                            app.model.installer.uninstall_completed = true;
                        }
                        Err(err) => {
                            app.model.installer.error = Some(err);
                        }
                    }
                }

                ui.add_space(8.0);
                if ui.button(strings.btn_cancel).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
    });
}
