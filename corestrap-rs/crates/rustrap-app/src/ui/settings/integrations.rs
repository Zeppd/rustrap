use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};

use crate::config::CustomIntegration;
use crate::dialogs;
use crate::theme::Palette;
use crate::ui::settings::{danger_button, option_row, section_heading, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.int_desc).size(12.5).color(palette.muted));

    section_heading(ui, strings.int_activity_section, palette);

    let mut activity = app.model.settings.enable_activity_tracking;
    option_row(
        ui,
        palette,
        strings.int_enable_activity,
        strings.int_enable_activity_desc,
        true,
        |ui| {
            if toggle_switch(ui, &mut activity, palette) {
                app.model.set_activity_tracking(activity);
            }
        },
    );

    let activity_on = app.model.settings.enable_activity_tracking;
    option_row(
        ui,
        palette,
        strings.int_server_details,
        strings.int_server_details_desc,
        activity_on,
        |ui| {
            toggle_switch(ui, &mut app.model.settings.show_server_details, palette);
        },
    );

    option_row(
        ui,
        palette,
        strings.int_disable_app_patch,
        strings.int_disable_app_patch_desc,
        activity_on,
        |ui| {
            toggle_switch(ui, &mut app.model.settings.use_disable_app_patch, palette);
        },
    );

    section_heading(ui, strings.int_rpc_section, palette);

    let mut rpc = app.model.settings.use_discord_rich_presence;
    option_row(
        ui,
        palette,
        strings.int_enable_rpc,
        strings.int_enable_rpc_desc,
        activity_on,
        |ui| {
            if toggle_switch(ui, &mut rpc, palette) {
                app.model.set_discord_rpc(rpc);
            }
        },
    );

    let rpc_on = activity_on && app.model.settings.use_discord_rich_presence;
    let mut allow_joining = !app.model.settings.hide_rpc_buttons;
    option_row(
        ui,
        palette,
        strings.int_allow_joining,
        strings.int_allow_joining_desc,
        rpc_on,
        |ui| {
            if toggle_switch(ui, &mut allow_joining, palette) {
                app.model.settings.hide_rpc_buttons = !allow_joining;
            }
        },
    );

    option_row(
        ui,
        palette,
        strings.int_show_account,
        strings.int_show_account_desc,
        rpc_on,
        |ui| {
            toggle_switch(
                ui,
                &mut app.model.settings.show_account_on_rich_presence,
                palette,
            );
        },
    );

    section_heading(ui, strings.int_custom_section, palette);
    ui.label(
        RichText::new(strings.int_custom_desc)
            .size(12.0)
            .color(palette.muted),
    );
    ui.add_space(4.0);

    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            // Left list
            let list_w = 210.0;
            ui.vertical(|ui| {
                ui.set_width(list_w);
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, palette.card_stroke))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_height(150.0);
                        for (idx, item) in app.model.settings.custom_integrations.iter().enumerate()
                        {
                            let selected = app.model.selected_integration_idx == Some(idx);
                            let label = if item.name.trim().is_empty() {
                                "(unnamed)"
                            } else {
                                item.name.as_str()
                            };
                            if ui.selectable_label(selected, label).clicked() {
                                app.model.selected_integration_idx = Some(idx);
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(strings.btn_add).clicked() {
                        app.model.settings.custom_integrations.push(CustomIntegration {
                            name: strings.int_custom_new_name.to_string(),
                            location: String::new(),
                            launch_args: String::new(),
                            auto_close: true,
                        });
                        app.model.selected_integration_idx =
                            Some(app.model.settings.custom_integrations.len() - 1);
                    }
                    let has_sel = app.model.selected_integration_idx.is_some();
                    if ui
                        .add_enabled(has_sel, danger_button(strings.btn_delete, palette))
                        .clicked()
                    {
                        if let Some(idx) = app.model.selected_integration_idx {
                            if idx < app.model.settings.custom_integrations.len() {
                                app.model.settings.custom_integrations.remove(idx);
                            }
                            app.model.selected_integration_idx =
                                if app.model.settings.custom_integrations.is_empty() {
                                    None
                                } else {
                                    Some(idx.min(app.model.settings.custom_integrations.len() - 1))
                                };
                        }
                    }
                });
            });

            ui.add_space(12.0);

            // Right detail editor
            ui.vertical(|ui| {
                if let Some(idx) = app.model.selected_integration_idx {
                    if let Some(entry) = app.model.settings.custom_integrations.get_mut(idx) {
                        ui.label(
                            RichText::new(strings.int_custom_name)
                                .size(12.0)
                                .color(palette.muted),
                        );
                        ui.add(egui::TextEdit::singleline(&mut entry.name).desired_width(f32::INFINITY));

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(strings.int_custom_location)
                                .size(12.0)
                                .color(palette.muted),
                        );
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut entry.location)
                                    .hint_text(r"C:\Windows\System32\cmd.exe")
                                    .desired_width((ui.available_width() - 88.0).max(120.0)),
                            );
                            if ui.button(strings.btn_browse).clicked() {
                                if let Some(path) =
                                    dialogs::pick_open_file("Select Application", "All Files", &["*"])
                                {
                                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                                        entry.name = name.to_string();
                                    }
                                    entry.location = path.to_string_lossy().into_owned();
                                } else if !dialogs::native_dialogs_available() {
                                    app.model.status_banner = Some((
                                        false,
                                        strings.native_dialog_unavailable.to_string(),
                                    ));
                                }
                            }
                        });

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(strings.int_custom_args)
                                .size(12.0)
                                .color(palette.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut entry.launch_args)
                                .desired_width(f32::INFINITY),
                        );

                        ui.add_space(6.0);
                        ui.checkbox(&mut entry.auto_close, strings.int_custom_autoclose);
                    }
                } else {
                    ui.add_space(48.0);
                    ui.label(
                        RichText::new(strings.int_custom_none)
                            .color(if palette.is_dark {
                                Color32::from_rgb(156, 163, 175)
                            } else {
                                palette.muted
                            }),
                    );
                }
            });
        });
    });
}
