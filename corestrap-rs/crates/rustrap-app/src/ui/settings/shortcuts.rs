use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use crate::theme::Palette;
use crate::ui::settings::{option_row, section_heading, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.sc_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    option_row(
        ui,
        palette,
        strings.sc_extract_icons,
        strings.sc_extract_icons_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.shortcuts.extract_icons, palette);
        },
    );

    section_heading(ui, strings.sc_general_section, palette);

    let win = cfg!(windows);
    option_row(ui, palette, strings.sc_desktop, "", win, |ui| {
        toggle_switch(ui, &mut app.model.shortcuts.desktop_app, palette);
    });
    option_row(ui, palette, strings.sc_start_menu, "", win, |ui| {
        toggle_switch(ui, &mut app.model.shortcuts.start_menu_app, palette);
    });

    section_heading(ui, strings.sc_function_section, palette);

    option_row(ui, palette, strings.sc_player, "", win, |ui| {
        toggle_switch(ui, &mut app.model.shortcuts.desktop_player, palette);
    });
    option_row(ui, palette, strings.sc_studio, "", win, |ui| {
        toggle_switch(ui, &mut app.model.shortcuts.desktop_studio, palette);
    });
    option_row(ui, palette, strings.sc_settings, "", win, |ui| {
        toggle_switch(ui, &mut app.model.shortcuts.desktop_settings, palette);
    });

    if !win {
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(palette.card)
            .stroke(Stroke::new(1.0_f32, palette.card_stroke))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(strings.sc_linux_note)
                        .size(12.0)
                        .color(palette.muted),
                );
            });
    }
}
