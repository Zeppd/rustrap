mod appearance;
mod behaviour;
pub(crate) mod fastflag_editor;
mod fastflags;
mod integrations;
mod mods;
mod rustrap_tab;
mod shortcuts;

use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, ScrollArea, Stroke};

use crate::config::APP_VERSION;
use crate::i18n::Strings;
use crate::state::{AppPage, PendingConfirm, SettingsTab};
use crate::theme::Palette;
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    // Bottom action bar (Back / dirty status / inline confirmation / Save)
    let avail_w = ui.available_width();
    let bottom_h = if matches!(app.model.pending_confirm, PendingConfirm::None) {
        44.0
    } else {
        84.0
    };
    let body_h = (ui.available_height() - bottom_h - 8.0).max(160.0);

    ui.allocate_ui(egui::vec2(avail_w, body_h), |ui| {
        ui.horizontal_top(|ui| {
            // Left sidebar
            let sidebar_w = 196.0;
            egui::Frame::new()
                .fill(palette.sidebar_bg)
                .stroke(Stroke::new(1.0_f32, palette.card_stroke))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(sidebar_w - 20.0);
                        ui.set_min_height((body_h - 22.0).max(120.0));
                        ui.spacing_mut().item_spacing.y = 4.0;

                        ui.horizontal(|ui| {
                            if let Some(tex) = &app.logo_texture {
                                ui.add(egui::Image::new((tex.id(), egui::Vec2::splat(26.0))));
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Rustrap")
                                        .size(15.0)
                                        .strong()
                                        .color(palette.text),
                                );
                                ui.label(
                                    RichText::new(format!("v{APP_VERSION}"))
                                        .size(10.5)
                                        .color(palette.muted),
                                );
                            });
                        });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);

                        for tab in SettingsTab::PRIMARY {
                            if sidebar_button(
                                ui,
                                tab_label(tab, strings),
                                app.model.active_tab == tab,
                                palette,
                            ) {
                                app.model.active_tab = tab;
                                app.model.fastflag_editor_open = false;
                                app.model.pending_confirm = PendingConfirm::None;
                            }
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        if sidebar_button(
                            ui,
                            strings.tab_rustrap,
                            app.model.active_tab == SettingsTab::Rustrap,
                            palette,
                        ) {
                            app.model.active_tab = SettingsTab::Rustrap;
                            app.model.fastflag_editor_open = false;
                            app.model.refresh_cache_stats();
                            app.model.pending_confirm = PendingConfirm::None;
                        }

                        if sidebar_button(
                            ui,
                            strings.btn_about,
                            app.model.active_tab == SettingsTab::About,
                            palette,
                        ) {
                            app.model.active_tab = SettingsTab::About;
                            app.model.fastflag_editor_open = false;
                            app.model.pending_confirm = PendingConfirm::None;
                        }
                    });
                });

            ui.add_space(10.0);

            // Right scrollable content pane
            let content_w = (ui.available_width() - 4.0).max(200.0);
            ui.vertical(|ui| {
                ui.set_width(content_w);

                let heading = if app.model.active_tab == SettingsTab::FastFlags
                    && app.model.fastflag_editor_open
                {
                    strings.ff_editor_title
                } else {
                    tab_label(app.model.active_tab, strings)
                };

                ui.label(
                    RichText::new(heading)
                        .size(21.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);

                ScrollArea::vertical()
                    .id_salt(("settings_scroll", app.model.active_tab as u8, app.model.fastflag_editor_open))
                    .max_height((body_h - 42.0).max(120.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 10.0).max(180.0));
                        match app.model.active_tab {
                            SettingsTab::Integrations => integrations::render(app, ui, palette),
                            SettingsTab::Behaviour => behaviour::render(app, ui, palette),
                            SettingsTab::Mods => mods::render(app, ui, palette),
                            SettingsTab::FastFlags => {
                                if app.model.fastflag_editor_open {
                                    fastflag_editor::render(app, ctx, ui, palette);
                                } else {
                                    fastflags::render(app, ui, palette);
                                }
                            }
                            SettingsTab::Appearance => appearance::render(app, ui, palette),
                            SettingsTab::Shortcuts => shortcuts::render(app, ui, palette),
                            SettingsTab::Rustrap => rustrap_tab::render(app, ctx, ui, palette),
                            SettingsTab::About => {
                                crate::ui::about::render_content(app, ctx, ui, palette)
                            }
                        }
                        ui.add_space(12.0);
                    });
            });
        });
    });

    ui.add_space(6.0);
    render_confirm_bar(app, ui, palette);
    render_bottom_bar(app, ctx, ui, palette);
}

fn tab_label(tab: SettingsTab, strings: Strings) -> &'static str {
    match tab {
        SettingsTab::Integrations => strings.tab_integrations,
        SettingsTab::Behaviour => strings.tab_behaviour,
        SettingsTab::Mods => strings.tab_mods,
        SettingsTab::FastFlags => strings.tab_fastflags,
        SettingsTab::Appearance => strings.tab_appearance,
        SettingsTab::Shortcuts => strings.tab_shortcuts,
        SettingsTab::Rustrap => strings.tab_rustrap,
        SettingsTab::About => strings.about_title,
    }
}

fn sidebar_button(ui: &mut egui::Ui, label: &str, selected: bool, palette: Palette) -> bool {
    let fill = if selected {
        palette.primary
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        Color32::WHITE
    } else {
        palette.text
    };
    let btn = egui::Button::new(RichText::new(label).size(13.5).color(text_color))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(7))
        .min_size(egui::vec2(ui.available_width(), 32.0));
    ui.add(btn).clicked()
}

fn render_confirm_bar(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();
    let confirm = app.model.pending_confirm.clone();
    if matches!(confirm, PendingConfirm::None) {
        return;
    }

    egui::Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.warn))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let prompt = match &confirm {
                    PendingConfirm::LeaveUnsaved => strings.confirm_leave_unsaved.to_string(),
                    PendingConfirm::DeleteProfile(name) => {
                        format!("{} ({name})", strings.ff_profiles_delete_confirm)
                    }
                    PendingConfirm::CleanCache => {
                        let (count, bytes) = app.model.selected_cache_totals();
                        format!(
                            "{} ({count} files, {})",
                            strings.rt_cache_clean_confirm,
                            crate::state::format_bytes(bytes)
                        )
                    }
                    PendingConfirm::RestoreBackup { file_count, .. } => {
                        format!("{} ({file_count} files)", strings.rt_restore_confirm)
                    }
                    PendingConfirm::None => String::new(),
                };
                ui.colored_label(palette.warn, "!");
                ui.label(RichText::new(prompt).size(12.5).color(palette.text));

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(strings.btn_cancel).clicked() {
                        app.model.pending_confirm = PendingConfirm::None;
                    }
                    match confirm {
                        PendingConfirm::LeaveUnsaved => {
                            if ui.add(danger_button(strings.btn_discard, palette)).clicked() {
                                app.model.discard_unsaved();
                                app.model.fastflag_editor_open = false;
                                app.model.navigate(AppPage::LaunchMenu);
                            }
                        }
                        PendingConfirm::DeleteProfile(id) => {
                            if ui.add(danger_button(strings.btn_delete, palette)).clicked() {
                                match app
                                    .model
                                    .fastflags
                                    .delete_custom_profile(&app.model.paths, &id)
                                {
                                    Ok(()) => {
                                        app.model.status_banner =
                                            Some((false, format!("Deleted profile '{id}'")));
                                    }
                                    Err(err) => {
                                        app.model.status_banner = Some((true, err));
                                    }
                                }
                                app.model.pending_confirm = PendingConfirm::None;
                            }
                        }
                        PendingConfirm::CleanCache => {
                            if ui.add(danger_button(strings.btn_confirm, palette)).clicked() {
                                match app.model.run_clean_cache() {
                                    Ok(res) => {
                                        app.model.status_banner = Some((
                                            false,
                                            format!(
                                                "Deleted {} file(s), freed {} (skipped {})",
                                                res.deleted_count,
                                                crate::state::format_bytes(res.freed_bytes),
                                                res.skipped_count
                                            ),
                                        ));
                                    }
                                    Err(err) => {
                                        app.model.status_banner = Some((true, err));
                                    }
                                }
                                app.model.pending_confirm = PendingConfirm::None;
                            }
                        }
                        PendingConfirm::RestoreBackup { zip_path, .. } => {
                            if ui
                                .add(RustrapGuiApp::primary_button(strings.btn_confirm, palette))
                                .clicked()
                            {
                                match app.model.run_restore_config(&zip_path) {
                                    Ok(count) => {
                                        app.model.status_banner = Some((
                                            false,
                                            format!("Restored {count} file(s) from backup"),
                                        ));
                                    }
                                    Err(err) => {
                                        app.model.status_banner = Some((true, err));
                                    }
                                }
                                app.model.pending_confirm = PendingConfirm::None;
                            }
                        }
                        PendingConfirm::None => {}
                    }
                });
            });
        });
    ui.add_space(4.0);
}

fn render_bottom_bar(
    app: &mut RustrapGuiApp,
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    palette: Palette,
) {
    let strings = app.model.strings();
    let dirty = app.model.is_dirty();

    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, palette.card_stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if dirty {
                    ui.colored_label(palette.warn, format!("• {}", strings.unsaved_changes));
                } else {
                    ui.label(
                        RichText::new(format!("Rustrap v{APP_VERSION} • {}", strings.badge_preview))
                            .size(12.0)
                            .color(palette.muted),
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_sized(
                            [98.0, 30.0],
                            RustrapGuiApp::primary_button(strings.btn_save, palette),
                        )
                        .clicked()
                    {
                        app.save_settings_and_mods(ctx);
                    }
                    if ui
                        .add_sized([92.0, 30.0], egui::Button::new(strings.btn_back))
                        .clicked()
                    {
                        app.model.request_back_to_launch();
                    }
                });
            });
        });
}

// ---- Shared layout helpers used across all 7 tabs ----

pub(super) fn section_heading(ui: &mut egui::Ui, text: &str, palette: Palette) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).size(15.5).strong().color(palette.text));
    ui.add_space(2.0);
}

pub(super) fn option_row(
    ui: &mut egui::Ui,
    palette: Palette,
    title: &str,
    description: &str,
    enabled: bool,
    control: impl FnOnce(&mut egui::Ui),
) {
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal(|ui| {
                let text_w = (ui.available_width() - 250.0).max(160.0);
                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.label(RichText::new(title).size(13.5).strong().color(palette.text));
                    if !description.is_empty() {
                        ui.label(RichText::new(description).size(11.5).color(palette.muted));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    control(ui);
                });
            });
        });
    });
    ui.add_space(4.0);
}

pub(super) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, palette: Palette) -> bool {
    let desired_size = egui::vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let bg = if *on {
            palette.primary
        } else if palette.is_dark {
            Color32::from_rgb(66, 70, 82)
        } else {
            Color32::from_rgb(192, 198, 210)
        };
        let radius = rect.height() * 0.5;
        ui.painter().rect_filled(rect, radius, bg);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = egui::pos2(circle_x, rect.center().y);
        ui.painter().circle_filled(center, radius - 3.0, Color32::WHITE);
    }

    response.changed()
}

pub(crate) fn danger_button(text: &str, palette: Palette) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
        .fill(palette.danger)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(7))
}
