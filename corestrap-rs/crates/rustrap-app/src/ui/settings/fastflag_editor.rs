use corestrap_fastflags::PRESET_FLAGS;
use eframe::egui::{self, RichText};

use crate::theme::Palette;
use crate::ui::settings::danger_button;
use crate::ui::RustrapGuiApp;

#[derive(Default)]
pub struct FastFlagEditorUiState {
    pub search: String,
    pub show_presets: bool,
    pub add_name: String,
    pub add_value: String,
    pub import_json: String,
    pub overwrite_existing: bool,
    pub selected_key: Option<String>,
    pub edit_value: String,
    pub add_panel_open: bool,
    pub import_panel_open: bool,
}

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.horizontal_wrapped(|ui| {
        if ui.button(strings.btn_back).clicked() {
            app.model.fastflag_editor_open = false;
        }
        if ui.button(strings.ff_editor_add_flag).clicked() {
            app.ff_editor.add_panel_open = !app.ff_editor.add_panel_open;
            if app.ff_editor.add_panel_open {
                app.ff_editor.import_panel_open = false;
            }
        }
        if ui.button(strings.ff_editor_import_json).clicked() {
            app.ff_editor.import_panel_open = !app.ff_editor.import_panel_open;
            if app.ff_editor.import_panel_open {
                app.ff_editor.add_panel_open = false;
            }
        }
        let has_sel = app.ff_editor.selected_key.is_some();
        if ui
            .add_enabled(has_sel, danger_button(strings.btn_delete, palette))
            .clicked()
        {
            if let Some(key) = app.ff_editor.selected_key.take() {
                app.model.fastflags.delete_flag(&key);
                app.ff_editor.edit_value.clear();
            }
        }
        ui.checkbox(&mut app.ff_editor.show_presets, strings.ff_editor_show_presets);
        if ui.button(strings.ff_editor_copy_json).clicked() {
            let json = app.model.fastflags.export_json();
            ctx.copy_text(json);
            app.model.status_banner = Some((false, strings.ff_editor_copied.to_string()));
        }
    });

    if app.ff_editor.add_panel_open {
        ui.add_space(4.0);
        RustrapGuiApp::card_frame(palette).show(ui, |ui| {
            ui.label(
                RichText::new(strings.ff_editor_add_flag)
                    .strong()
                    .color(palette.text),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.ff_editor.add_name)
                        .hint_text(strings.ff_editor_flag_name)
                        .desired_width(260.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.ff_editor.add_value)
                        .hint_text(strings.ff_editor_flag_value)
                        .desired_width(140.0),
                );
                if ui
                    .add(RustrapGuiApp::primary_button(strings.btn_add, palette))
                    .clicked()
                {
                    let name = app.ff_editor.add_name.clone();
                    let val = app.ff_editor.add_value.clone();
                    match app.model.fastflags.add_single_flag(&name, &val) {
                        Ok(()) => {
                            app.ff_editor.add_name.clear();
                            app.ff_editor.add_value.clear();
                            app.ff_editor.add_panel_open = false;
                            app.model.status_banner =
                                Some((false, format!("Added flag '{}'", name.trim())));
                        }
                        Err(err) => {
                            app.model.status_banner = Some((true, err));
                        }
                    }
                }
            });
        });
    }

    if app.ff_editor.import_panel_open {
        ui.add_space(4.0);
        RustrapGuiApp::card_frame(palette).show(ui, |ui| {
            ui.label(
                RichText::new(strings.ff_editor_import_json)
                    .strong()
                    .color(palette.text),
            );
            ui.add(
                egui::TextEdit::multiline(&mut app.ff_editor.import_json)
                    .hint_text("{\n  \"FFlagDebugSkyGray\": true\n}")
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut app.ff_editor.overwrite_existing,
                    strings.ff_editor_overwrite,
                );
                if ui
                    .add(RustrapGuiApp::primary_button(
                        strings.ff_editor_import_json,
                        palette,
                    ))
                    .clicked()
                {
                    let raw = app.ff_editor.import_json.clone();
                    let overwrite = app.ff_editor.overwrite_existing;
                    match app.model.fastflags.import_json(&raw, overwrite) {
                        Ok((applied, skipped, invalid)) => {
                            let msg = if invalid.is_empty() {
                                format!("Imported {applied} flag(s), skipped {skipped}")
                            } else {
                                format!(
                                    "Imported {applied}, skipped {skipped}, invalid {} ({})",
                                    invalid.len(),
                                    invalid[0]
                                )
                            };
                            app.model.status_banner = Some((!invalid.is_empty(), msg));
                            app.ff_editor.import_json.clear();
                            app.ff_editor.import_panel_open = false;
                        }
                        Err(err) => {
                            app.model.status_banner = Some((true, err));
                        }
                    }
                }
            });
        });
    }

    ui.add_space(6.0);
    ui.add(
        egui::TextEdit::singleline(&mut app.ff_editor.search)
            .hint_text(strings.ff_editor_search)
            .desired_width(f32::INFINITY),
    );

    if let Some(ref sel_key) = app.ff_editor.selected_key.clone() {
        ui.add_space(4.0);
        RustrapGuiApp::card_frame(palette).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(sel_key)
                        .monospace()
                        .size(12.5)
                        .color(palette.accent),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut app.ff_editor.edit_value).desired_width(160.0),
                );
                if ui
                    .add(RustrapGuiApp::primary_button(strings.btn_save, palette))
                    .clicked()
                {
                    let new_val = app.ff_editor.edit_value.clone();
                    match app.model.fastflags.update_flag_value(sel_key, &new_val) {
                        Ok(()) => {
                            app.model.status_banner =
                                Some((false, format!("Updated '{sel_key}'")));
                        }
                        Err(err) => {
                            app.model.status_banner = Some((true, err));
                        }
                    }
                }
            });
        });
    }

    ui.add_space(6.0);

    let filter = app.ff_editor.search.to_ascii_lowercase();
    let show_presets = app.ff_editor.show_presets;
    let rows: Vec<(String, String)> = app
        .model
        .fastflags
        .store
        .get_all()
        .iter()
        .filter(|(k, _)| {
            if !show_presets && PRESET_FLAGS.iter().any(|(_, flag)| *flag == k.as_str()) {
                return false;
            }
            if !filter.is_empty() && !k.to_ascii_lowercase().contains(&filter) {
                return false;
            }
            true
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        if rows.is_empty() {
            ui.label(
                RichText::new(strings.ff_editor_empty)
                    .size(12.5)
                    .color(palette.muted),
            );
            return;
        }

        egui::Grid::new("ff_editor_grid")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(strings.ff_editor_flag_name)
                        .strong()
                        .color(palette.muted),
                );
                ui.label(
                    RichText::new(strings.ff_editor_flag_value)
                        .strong()
                        .color(palette.muted),
                );
                ui.end_row();

                for (name, value) in rows {
                    let selected = app.ff_editor.selected_key.as_deref() == Some(name.as_str());
                    if ui
                        .selectable_label(selected, RichText::new(&name).monospace().size(12.0))
                        .clicked()
                    {
                        app.ff_editor.selected_key = Some(name.clone());
                        app.ff_editor.edit_value = value.clone();
                    }
                    ui.label(RichText::new(&value).monospace().size(12.0));
                    ui.end_row();
                }
            });
    });
}
