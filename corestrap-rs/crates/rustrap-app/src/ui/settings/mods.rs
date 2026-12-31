use eframe::egui::{self, RichText};

use crate::config::MODDING_HELP_URL;
use crate::dialogs;
use crate::mods::{validate_font_file, CursorPreset, EmojiPreset};
use crate::theme::Palette;
use crate::ui::settings::{danger_button, option_row, section_heading, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.mods_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    // Quick action cards
    ui.horizontal(|ui| {
        if ui.button(strings.mods_open_folder).clicked() {
            let _ = std::fs::create_dir_all(&app.model.paths.modifications);
            let _ = open::that_detached(&app.model.paths.modifications);
        }
        if ui.button(strings.mods_help).clicked() {
            RustrapGuiApp::open_url(MODDING_HELP_URL);
        }
    });
    ui.label(
        RichText::new(format!(
            "{} • {}",
            strings.mods_open_folder_desc, strings.mods_help_desc
        ))
        .size(11.5)
        .color(palette.muted),
    );

    section_heading(ui, strings.mods_presets_section, palette);

    option_row(
        ui,
        palette,
        strings.mods_cursor,
        strings.mods_cursor_desc,
        true,
        |ui| {
            egui::ComboBox::from_id_salt("mods_cursor_combo")
                .width(160.0)
                .selected_text(app.model.mods.cursor.label())
                .show_ui(ui, |ui| {
                    for preset in CursorPreset::ALL {
                        ui.selectable_value(&mut app.model.mods.cursor, preset, preset.label());
                    }
                });
        },
    );

    option_row(
        ui,
        palette,
        strings.mods_old_avatar,
        strings.mods_old_avatar_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.mods.old_avatar_bg, palette);
        },
    );

    option_row(
        ui,
        palette,
        strings.mods_old_sounds,
        strings.mods_old_sounds_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.mods.old_character_sounds, palette);
        },
    );

    option_row(
        ui,
        palette,
        strings.mods_emoji,
        strings.mods_emoji_desc,
        !app.model.emoji_downloading,
        |ui| {
            egui::ComboBox::from_id_salt("mods_emoji_combo")
                .width(160.0)
                .selected_text(app.model.mods.emoji.label())
                .show_ui(ui, |ui| {
                    for preset in EmojiPreset::ALL {
                        ui.selectable_value(&mut app.model.mods.emoji, preset, preset.label());
                    }
                });
        },
    );

    if app.model.emoji_downloading {
        ui.colored_label(palette.accent, strings.mods_emoji_downloading);
    }

    let font_desc = if let Some(ref p) = app.model.mods.custom_font_source {
        format!("{} ({p})", strings.mods_custom_font_desc)
    } else {
        strings.mods_custom_font_desc.to_string()
    };
    let has_font = app.model.mods.custom_font_source.is_some();

    option_row(ui, palette, strings.mods_custom_font, &font_desc, true, |ui| {
        if has_font {
            if ui
                .add(danger_button(strings.mods_custom_font_remove, palette))
                .clicked()
            {
                app.model.mods.custom_font_source = None;
            }
        } else if ui.button(strings.mods_custom_font_choose).clicked() {
            if let Some(path) =
                dialogs::pick_open_file("Select Font", "Font Files", &["ttf", "otf", "ttc"])
            {
                match validate_font_file(&path) {
                    Ok(()) => {
                        app.model.mods.custom_font_source =
                            Some(path.to_string_lossy().into_owned());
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
    });
}
