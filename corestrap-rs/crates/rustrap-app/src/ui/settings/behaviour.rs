use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use crate::theme::Palette;
use crate::ui::settings::{option_row, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.beh_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    option_row(
        ui,
        palette,
        strings.beh_confirm_launches,
        strings.beh_confirm_launches_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.settings.confirm_launches, palette);
        },
    );

    option_row(
        ui,
        palette,
        strings.beh_bg_updates,
        strings.beh_bg_updates_desc,
        true,
        |ui| {
            toggle_switch(
                ui,
                &mut app.model.settings.background_updates_enabled,
                palette,
            );
        },
    );

    option_row(
        ui,
        palette,
        strings.beh_force_reinstall,
        strings.beh_force_reinstall_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.app_state.force_reinstall, palette);
        },
    );

    ui.add_space(8.0);
    egui::Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.card_stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.label(
                RichText::new(strings.beh_stage3_note)
                    .size(12.0)
                    .color(palette.muted),
            );
        });
}
