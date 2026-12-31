use eframe::egui::{self, RichText};

use crate::config::{utc_timestamp_compact, APP_VERSION};
use crate::dialogs;
use crate::state::{format_bytes, AppModel, PendingConfirm, UpdateStatus};
use crate::theme::Palette;
use crate::ui::settings::{danger_button, option_row, section_heading, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.rt_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    // Updates
    option_row(
        ui,
        palette,
        strings.rt_auto_update,
        strings.rt_auto_update_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.settings.check_for_updates, palette);
        },
    );

    let is_checking = matches!(app.model.update_status, UpdateStatus::Checking);
    let is_downloading = matches!(app.model.update_status, UpdateStatus::Downloading { .. });
    let update_subtitle = match &app.model.update_status {
        UpdateStatus::Downloading {
            latest,
            progress_pct,
        } => format!(
            "{} {latest} ({progress_pct}%)...",
            strings.update_downloading
        ),
        UpdateStatus::Downloaded { latest, .. } => {
            format!("{} ({latest})", strings.update_downloaded_launching)
        }
        UpdateStatus::UpdateAvailable { latest, .. } => {
            format!(
                "{}: v{APP_VERSION} -> {latest}",
                strings.rt_current_version
            )
        }
        _ => format!("{}: v{APP_VERSION}", strings.rt_current_version),
    };
    let can_download_update = matches!(
        &app.model.update_status,
        UpdateStatus::UpdateAvailable {
            download_url: Some(_),
            ..
        }
    );
    option_row(
        ui,
        palette,
        strings.btn_check_updates,
        &update_subtitle,
        !is_checking && !is_downloading,
        |ui| {
            if can_download_update
                && ui
                    .add(RustrapGuiApp::primary_button(
                        strings.btn_download_update,
                        palette,
                    ))
                    .clicked()
            {
                app.trigger_update_download(ctx);
            }
            let label = if is_checking {
                strings.btn_checking_updates
            } else {
                strings.btn_check_updates
            };
            if ui
                .add_enabled(
                    !is_checking && !is_downloading,
                    RustrapGuiApp::primary_button(label, palette),
                )
                .clicked()
            {
                app.trigger_update_check(ctx);
            }
        },
    );

    // Backup & Restore
    option_row(
        ui,
        palette,
        strings.rt_backup_title,
        strings.rt_backup_desc,
        true,
        |ui| {
            if ui.button(strings.rt_btn_restore).clicked() {
                if let Some(zip_path) =
                    dialogs::pick_open_file("Select Backup ZIP", "ZIP Archive", &["zip"])
                {
                    match AppModel::inspect_backup_file(&zip_path) {
                        Ok(inspected) if !inspected.files.is_empty() => {
                            app.model.pending_confirm = PendingConfirm::RestoreBackup {
                                zip_path,
                                file_count: inspected.files.len(),
                            };
                        }
                        Ok(_) => {
                            app.model.status_banner = Some((
                                true,
                                "Selected archive contains no valid Rustrap backup files.".into(),
                            ));
                        }
                        Err(err) => {
                            app.model.status_banner = Some((true, err));
                        }
                    }
                } else if !dialogs::native_dialogs_available() {
                    app.model.status_banner =
                        Some((false, strings.native_dialog_unavailable.to_string()));
                }
            }
            if ui.button(strings.rt_btn_backup).clicked() {
                let default_name = format!("rustrap-backup-{}.zip", utc_timestamp_compact());
                let target = if dialogs::native_dialogs_available() {
                    dialogs::pick_save_file(
                        "Save Backup ZIP",
                        &default_name,
                        "ZIP Archive",
                        &["zip"],
                    )
                } else {
                    Some(app.model.paths.backups_dir().join(&default_name))
                };
                if let Some(path) = target {
                    match app.model.run_backup_config(&path) {
                        Ok(count) => {
                            app.model.status_banner = Some((
                                false,
                                format!("Backed up {count} file(s) to {}", path.display()),
                            ));
                        }
                        Err(err) => {
                            app.model.status_banner = Some((true, err));
                        }
                    }
                }
            }
        },
    );

    // Export diagnostic data
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(strings.rt_export_title)
                        .size(13.5)
                        .strong()
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(strings.rt_export_desc)
                        .size(11.5)
                        .color(palette.muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = app.model.export_config || app.model.export_logs;
                if ui
                    .add_enabled(enabled, egui::Button::new(strings.rt_btn_export))
                    .clicked()
                {
                    let default_name = format!("rustrap-export-{}.zip", utc_timestamp_compact());
                    let target = if dialogs::native_dialogs_available() {
                        dialogs::pick_save_file(
                            "Export Diagnostic ZIP",
                            &default_name,
                            "ZIP Archive",
                            &["zip"],
                        )
                    } else {
                        Some(app.model.paths.backups_dir().join(&default_name))
                    };
                    if let Some(path) = target {
                        match app.model.run_export_data(&path) {
                            Ok(res) => {
                                app.model.status_banner = Some((
                                    false,
                                    format!(
                                        "Exported {} file(s) to {}",
                                        res.files_written,
                                        path.display()
                                    ),
                                ));
                            }
                            Err(err) => {
                                app.model.status_banner = Some((true, err));
                            }
                        }
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut app.model.export_config, strings.rt_export_config);
            ui.checkbox(&mut app.model.export_logs, strings.rt_export_logs);
        });
    });
    ui.add_space(4.0);

    // Cache cleaner
    let (sel_count, sel_bytes) = app.model.selected_cache_totals();
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(strings.rt_cache_title)
                        .size(13.5)
                        .strong()
                        .color(palette.text),
                );
                ui.label(
                    RichText::new(format!("{sel_count} files • {}", format_bytes(sel_bytes)))
                        .size(11.5)
                        .color(palette.muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        sel_count > 0,
                        danger_button(strings.rt_cache_clean_btn, palette),
                    )
                    .clicked()
                {
                    app.model.pending_confirm = PendingConfirm::CleanCache;
                }
                if ui.button(strings.btn_rescan).clicked() {
                    app.model.refresh_cache_stats();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut app.model.clean_logs,
                format!(
                    "{} ({})",
                    strings.rt_cache_logs,
                    format_bytes(app.model.cache_stats.logs_and_temp_bytes)
                ),
            );
            ui.checkbox(
                &mut app.model.clean_downloads,
                format!(
                    "{} ({})",
                    strings.rt_cache_downloads,
                    format_bytes(app.model.cache_stats.downloads_bytes)
                ),
            );
        });
    });

    // Diagnostics
    section_heading(ui, strings.rt_diagnostics_header, palette);
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let diag_row = |ui: &mut egui::Ui, label: &str, value: String, color: egui::Color32| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{label}:")).size(12.0).color(palette.muted));
                ui.label(RichText::new(value).monospace().size(12.0).color(color));
            });
        };

        diag_row(
            ui,
            strings.rt_path_label,
            app.model.paths.settings_file.to_string_lossy().into_owned(),
            palette.text,
        );
        diag_row(
            ui,
            strings.rt_fastflags_label,
            app.model.fastflag_count().to_string(),
            palette.accent,
        );
        let player_ok = app.model.player_exe.is_some();
        diag_row(
            ui,
            strings.rt_player_label,
            if player_ok {
                strings.status_detected.to_string()
            } else {
                strings.status_missing.to_string()
            },
            if player_ok { palette.ok } else { palette.warn },
        );
        let studio_ok = app.model.studio_exe.is_some();
        diag_row(
            ui,
            strings.rt_studio_label,
            if studio_ok {
                strings.status_detected.to_string()
            } else {
                strings.status_missing.to_string()
            },
            if studio_ok { palette.ok } else { palette.warn },
        );
        ui.add_space(4.0);
        if ui.button(strings.btn_open_folder).clicked() {
            let _ = std::fs::create_dir_all(&app.model.paths.base);
            let _ = open::that_detached(&app.model.paths.base);
        }
    });
}
