use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

use crate::config::{AccentColor, BootstrapperIcon, ThemeMode};
use crate::dialogs;
use crate::i18n::Locale;
use crate::theme::Palette;
use crate::ui::settings::option_row;
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.app_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    // Theme mode
    option_row(
        ui,
        palette,
        strings.theme_label,
        strings.app_theme_desc,
        true,
        |ui| {
            egui::ComboBox::from_id_salt("app_theme_combo")
                .width(170.0)
                .selected_text(RustrapGuiApp::theme_label(
                    app.model.settings.theme,
                    strings,
                ))
                .show_ui(ui, |ui| {
                    for mode in ThemeMode::ALL {
                        ui.selectable_value(
                            &mut app.model.settings.theme,
                            mode,
                            RustrapGuiApp::theme_label(mode, strings),
                        );
                    }
                });
        },
    );

    // Live Rust accent color chips
    option_row(
        ui,
        palette,
        strings.app_accent_label,
        strings.app_accent_desc,
        true,
        |ui| {
            ui.horizontal(|ui| {
                for accent in AccentColor::ALL {
                    let (swatch, _) = Palette::accent_swatch(accent, palette.is_dark);
                    let selected = app.model.settings.rust_accent == accent;
                    let stroke = if selected {
                        Stroke::new(2.0_f32, palette.text)
                    } else {
                        Stroke::new(1.0_f32, palette.card_stroke)
                    };
                    let btn = egui::Button::new(
                        RichText::new(if selected { "•" } else { " " })
                            .size(16.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                        .fill(swatch)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(12))
                        .min_size(egui::vec2(26.0, 26.0));
                    if ui
                        .add(btn)
                        .on_hover_text(accent.display_name())
                        .clicked()
                    {
                        app.model.settings.rust_accent = accent;
                    }
                }
            });
        },
    );

    // Language
    let mut loc = app.model.locale;
    option_row(
        ui,
        palette,
        strings.language_label,
        strings.app_lang_desc,
        true,
        |ui| {
            egui::ComboBox::from_id_salt("app_lang_combo")
                .width(170.0)
                .selected_text(loc.display_name())
                .show_ui(ui, |ui| {
                    for candidate in [Locale::En, Locale::Id] {
                        ui.selectable_value(&mut loc, candidate, candidate.display_name());
                    }
                });
        },
    );
    if loc != app.model.locale {
        app.model.locale = loc;
        app.model.settings.locale = loc.to_setting().to_string();
    }

    // Bootstrapper identity
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(strings.app_bootstrapper_section)
                .size(15.5)
                .strong()
                .color(palette.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(RustrapGuiApp::primary_button(strings.bs_preview_btn, palette))
                .clicked()
            {
                app.start_bootstrapper_preview(crate::state::AppPage::Settings);
            }
        });
    });
    ui.label(
        RichText::new(strings.app_bootstrapper_desc)
            .size(12.0)
            .color(palette.muted),
    );
    ui.add_space(4.0);

    option_row(
        ui,
        palette,
        strings.app_title_label,
        strings.app_title_desc,
        true,
        |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.model.settings.bootstrapper_title)
                    .desired_width(190.0),
            );
        },
    );

    option_row(
        ui,
        palette,
        strings.app_icon_label,
        strings.app_icon_desc,
        true,
        |ui| {
            egui::ComboBox::from_id_salt("app_icon_combo")
                .width(170.0)
                .selected_text(app.model.settings.bootstrapper_icon.label())
                .show_ui(ui, |ui| {
                    for icon in BootstrapperIcon::ALL_DISPLAY_ORDER {
                        ui.selectable_value(
                            &mut app.model.settings.bootstrapper_icon,
                            icon,
                            icon.label(),
                        );
                    }
                });
        },
    );

    if app.model.settings.bootstrapper_icon == BootstrapperIcon::IconCustom {
        option_row(ui, palette, strings.app_custom_icon_label, "", true, |ui| {
            if ui.button(strings.btn_browse).clicked() {
                if let Some(path) =
                    dialogs::pick_open_file("Select Icon", "Icon Files", &["ico"])
                {
                    app.model.settings.bootstrapper_icon_custom_location =
                        path.to_string_lossy().into_owned();
                } else if !dialogs::native_dialogs_available() {
                    app.model.status_banner =
                        Some((false, strings.native_dialog_unavailable.to_string()));
                }
            }
            ui.add(
                egui::TextEdit::singleline(
                    &mut app.model.settings.bootstrapper_icon_custom_location,
                )
                .hint_text(r"C:\path\to\icon.ico")
                .desired_width(180.0),
            );
        });
    }
}
