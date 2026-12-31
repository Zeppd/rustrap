use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, ScrollArea, Stroke, Vec2};

use crate::bootstrapper::BootstrapPhase;
use crate::config::APP_VERSION;
use crate::state::{format_bytes, AppPage};
use crate::theme::Palette;
use crate::ui::settings::danger_button;
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    // Advance simulated preview progress smoothly
    if app.model.bootstrap.preview_mode && app.model.bootstrap.is_running() {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        app.model.bootstrap.preview_progress =
            (app.model.bootstrap.preview_progress + dt * 0.22) % 1.0;
        app.model.bootstrap.indeterminate = false;
        app.model.bootstrap.total_bytes = 128 * 1024 * 1024;
        app.model.bootstrap.downloaded_bytes =
            (app.model.bootstrap.preview_progress * app.model.bootstrap.total_bytes as f32) as u64;
        ctx.request_repaint();
    } else if app.model.bootstrap.is_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
    }

    let title = if app.model.settings.bootstrapper_title.trim().is_empty() {
        "Rustrap".to_string()
    } else {
        app.model.settings.bootstrapper_title.trim().to_string()
    };

    let card_w = 540.0_f32.min(ui.available_width() - 16.0).max(320.0);
    let side_pad = ((ui.available_width() - card_w) / 2.0).max(0.0);
    let top_pad = if app.model.bootstrap.show_logs {
        28.0
    } else {
        92.0
    };

    ui.add_space(top_pad);

    ui.horizontal(|ui| {
        ui.add_space(side_pad);
        ui.vertical(|ui| {
            ui.set_width(card_w);

            RustrapGuiApp::card_frame(palette).show(ui, |ui| {
                ui.set_min_width(ui.available_width());

                // Header: Logo + Custom Bootstrapper Title + Target Badge
                ui.horizontal(|ui| {
                    if let Some(tex) = &app.logo_texture {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(48.0))));
                    }
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(title)
                                    .size(22.0)
                                    .strong()
                                    .color(palette.text),
                            );
                            if app.model.bootstrap.preview_mode {
                                ui.label(
                                    RichText::new(strings.bs_preview_badge)
                                        .size(11.5)
                                        .strong()
                                        .color(palette.accent),
                                );
                            }
                        });
                        ui.label(
                            RichText::new(format!(
                                "{} • v{APP_VERSION}",
                                app.model.bootstrap.target.product_name()
                            ))
                            .size(12.0)
                            .color(palette.muted),
                        );
                    });
                });

                ui.add_space(18.0);

                // Phase status message
                let status_color = match app.model.bootstrap.phase {
                    BootstrapPhase::Completed => palette.ok,
                    BootstrapPhase::Cancelled => palette.warn,
                    BootstrapPhase::Failed => palette.err,
                    _ => palette.text,
                };
                ui.label(
                    RichText::new(&app.model.bootstrap.message)
                        .size(14.0)
                        .strong()
                        .color(status_color),
                );

                ui.add_space(10.0);

                // Smooth progress bar (indeterminate pulse or determinate %)
                let bar_h = 10.0;
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), bar_h),
                    egui::Sense::hover(),
                );
                let track_bg = if palette.is_dark {
                    Color32::from_rgb(48, 52, 62)
                } else {
                    Color32::from_rgb(220, 225, 234)
                };
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(5), track_bg);

                if app.model.bootstrap.phase == BootstrapPhase::Completed {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(5), palette.ok);
                } else if app.model.bootstrap.phase == BootstrapPhase::Failed {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(5), palette.err);
                } else if app.model.bootstrap.phase == BootstrapPhase::Cancelled {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(5), palette.warn);
                } else if app.model.bootstrap.indeterminate || app.model.bootstrap.total_bytes == 0
                {
                    let t = ctx.input(|i| i.time) as f32;
                    let seg_w = rect.width() * 0.28;
                    let travel = rect.width() + seg_w;
                    let start = (t * 0.65).fract() * travel - seg_w;
                    let left = (rect.left() + start).clamp(rect.left(), rect.right());
                    let right = (rect.left() + start + seg_w).clamp(rect.left(), rect.right());
                    if right > left {
                        let seg_rect = egui::Rect::from_min_max(
                            egui::pos2(left, rect.top()),
                            egui::pos2(right, rect.bottom()),
                        );
                        ui.painter()
                            .rect_filled(seg_rect, CornerRadius::same(5), palette.primary);
                    }
                } else {
                    let frac = (app.model.bootstrap.downloaded_bytes as f32
                        / app.model.bootstrap.total_bytes as f32)
                        .clamp(0.0, 1.0);
                    let fill_rect = egui::Rect::from_min_size(
                        rect.min,
                        egui::vec2(rect.width() * frac, rect.height()),
                    );
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(5), palette.primary);
                }

                ui.add_space(6.0);

                // Byte progress & percentage line
                ui.horizontal(|ui| {
                    if !app.model.bootstrap.indeterminate && app.model.bootstrap.total_bytes > 0 {
                        let pct = ((app.model.bootstrap.downloaded_bytes as f64
                            / app.model.bootstrap.total_bytes as f64)
                            * 100.0)
                            .clamp(0.0, 100.0);
                        ui.label(
                            RichText::new(format!(
                                "{} / {} ({pct:.0}%)",
                                format_bytes(app.model.bootstrap.downloaded_bytes),
                                format_bytes(app.model.bootstrap.total_bytes)
                            ))
                            .size(12.0)
                            .color(palette.muted),
                        );
                    } else if app.model.bootstrap.preview_mode {
                        ui.label(
                            RichText::new(strings.bs_preview_hint)
                                .size(12.0)
                                .color(palette.muted),
                        );
                    } else {
                        ui.label(
                            RichText::new(format!("{} log(s)", app.model.bootstrap.logs.len()))
                                .size(12.0)
                                .color(palette.muted),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle_label = if app.model.bootstrap.show_logs {
                            strings.bs_details_hide
                        } else {
                            strings.bs_details_show
                        };
                        if ui.small_button(toggle_label).clicked() {
                            app.model.bootstrap.show_logs = !app.model.bootstrap.show_logs;
                        }
                    });
                });

                // Optional collapsible log output
                if app.model.bootstrap.show_logs {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, palette.card_stroke))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("bootstrapper_logs")
                                .max_height(170.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &app.model.bootstrap.logs {
                                        ui.label(
                                            RichText::new(line)
                                                .monospace()
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                    }
                                });
                        });
                }

                // Action buttons (Cancel while running; Back/Retry only on failure or cancel)
                let running = app.model.bootstrap.is_running();
                let show_error_actions = matches!(
                    app.model.bootstrap.phase,
                    BootstrapPhase::Failed | BootstrapPhase::Cancelled
                );
                if running || show_error_actions {
                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if running {
                                if ui
                                    .add_sized(
                                        [104.0, 32.0],
                                        danger_button(strings.btn_cancel, palette),
                                    )
                                    .clicked()
                                {
                                    app.cancel_bootstrapper();
                                }
                            } else {
                                let return_page = app.model.bootstrap.return_page;
                                if ui
                                    .add_sized(
                                        [112.0, 32.0],
                                        RustrapGuiApp::primary_button(strings.btn_back, palette),
                                    )
                                    .clicked()
                                {
                                    app.model.navigate(return_page);
                                }

                                if !app.model.bootstrap.preview_mode {
                                    let target = app.model.bootstrap.target;
                                    if ui
                                        .add_sized(
                                            [92.0, 32.0],
                                            egui::Button::new(strings.bs_retry),
                                        )
                                        .clicked()
                                    {
                                        app.start_bootstrapper(ctx, target, false, Vec::new());
                                    }
                                }
                            }
                        });
                    });
                }
            });

            if !app.model.bootstrap.is_running()
                && app.model.bootstrap.return_page == AppPage::Settings
            {
                ui.add_space(6.0);
            }
        });
    });
}
