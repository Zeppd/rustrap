use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

use crate::config::ALLOWLIST_URL;
use crate::fastflags_ui::{MsaaMode, RenderingMode, TextureQuality};
use crate::state::PendingConfirm;
use crate::theme::Palette;
use crate::ui::settings::{danger_button, option_row, section_heading, toggle_switch};
use crate::ui::RustrapGuiApp;

pub fn render(app: &mut RustrapGuiApp, ui: &mut egui::Ui, palette: Palette) {
    let strings = app.model.strings();

    ui.label(RichText::new(strings.ff_desc).size(12.5).color(palette.muted));
    ui.add_space(6.0);

    // Allowlist warning banner
    egui::Frame::new()
        .fill(palette.card)
        .stroke(Stroke::new(1.0_f32, palette.warn))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(palette.warn, "!");
                ui.label(RichText::new(strings.ff_notice).size(12.0).color(palette.text));
                if ui.link("Allowlist").clicked() {
                    RustrapGuiApp::open_url(ALLOWLIST_URL);
                }
            });
        });

    ui.add_space(6.0);

    option_row(
        ui,
        palette,
        strings.ff_manager_enabled,
        strings.ff_manager_enabled_desc,
        true,
        |ui| {
            toggle_switch(ui, &mut app.model.settings.use_fast_flag_manager, palette);
        },
    );

    // Profiles card
    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        ui.label(
            RichText::new(strings.ff_profiles_title)
                .size(14.0)
                .strong()
                .color(palette.text),
        );
        ui.label(
            RichText::new(strings.ff_profiles_desc)
                .size(11.5)
                .color(palette.muted),
        );
        ui.add_space(6.0);

        let selected_label = app
            .model
            .fastflags
            .profiles
            .iter()
            .find(|p| p.id == app.model.fastflags.selected_profile_id)
            .map(|p| p.display_name.clone())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("ff_profiles_combo")
                .width((ui.available_width() - 190.0).max(160.0))
                .selected_text(selected_label)
                .show_ui(ui, |ui| {
                    for profile in &app.model.fastflags.profiles {
                        ui.selectable_value(
                            &mut app.model.fastflags.selected_profile_id,
                            profile.id.clone(),
                            &profile.display_name,
                        );
                    }
                });

            if ui
                .add(RustrapGuiApp::primary_button(
                    strings.ff_profiles_apply,
                    palette,
                ))
                .clicked()
            {
                let id = app.model.fastflags.selected_profile_id.clone();
                match app.model.fastflags.apply_profile(&app.model.paths, &id) {
                    Ok(name) => {
                        app.model.status_banner =
                            Some((false, format!("Applied FastFlag profile '{name}'")));
                    }
                    Err(err) => {
                        app.model.status_banner = Some((true, err));
                    }
                }
            }

            let can_del = app.model.fastflags.can_delete_selected_profile();
            if ui
                .add_enabled(can_del, danger_button(strings.btn_delete, palette))
                .clicked()
            {
                let id = app.model.fastflags.selected_profile_id.clone();
                app.model.pending_confirm = PendingConfirm::DeleteProfile(id);
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.model.fastflags.new_profile_name)
                    .hint_text(strings.ff_profiles_placeholder)
                    .desired_width((ui.available_width() - 125.0).max(140.0)),
            );
            if ui.button(strings.ff_profiles_save_current).clicked() {
                let raw_name = app.model.fastflags.new_profile_name.clone();
                match app
                    .model
                    .fastflags
                    .save_custom_profile(&app.model.paths, &raw_name)
                {
                    Ok(count) => {
                        app.model.status_banner = Some((
                            false,
                            format!(
                                "Saved custom profile '{}' ({count} flags)",
                                raw_name.trim()
                            ),
                        ));
                    }
                    Err(err) => {
                        app.model.status_banner = Some((true, err));
                    }
                }
            }
        });
    });

    // ---- Rendering ----
    section_heading(ui, strings.ff_cat_rendering, palette);

    let current_rm = app.model.fastflags.rendering_mode();
    let mut selected_rm = current_rm;
    option_row(
        ui,
        palette,
        strings.ff_rendering_mode,
        strings.ff_rendering_mode_desc,
        true,
        |ui| {
            egui::ComboBox::from_id_salt("ff_rendering_mode")
                .width(170.0)
                .selected_text(selected_rm.label())
                .show_ui(ui, |ui| {
                    for mode in RenderingMode::ALL {
                        ui.selectable_value(&mut selected_rm, mode, mode.label());
                    }
                });
        },
    );
    if selected_rm != current_rm {
        app.model.fastflags.set_rendering_mode(selected_rm);
    }

    let current_msaa = app.model.fastflags.msaa_mode();
    let mut selected_msaa = current_msaa;
    option_row(ui, palette, strings.ff_msaa, "", true, |ui| {
        egui::ComboBox::from_id_salt("ff_msaa")
            .width(170.0)
            .selected_text(selected_msaa.label())
            .show_ui(ui, |ui| {
                for mode in MsaaMode::ALL {
                    ui.selectable_value(&mut selected_msaa, mode, mode.label());
                }
            });
    });
    if selected_msaa != current_msaa {
        app.model.fastflags.set_msaa_mode(selected_msaa);
    }

    let current_tex = app.model.fastflags.texture_quality();
    let mut selected_tex = current_tex;
    option_row(ui, palette, strings.ff_texture_quality, "", true, |ui| {
        egui::ComboBox::from_id_salt("ff_texture_quality")
            .width(170.0)
            .selected_text(selected_tex.label())
            .show_ui(ui, |ui| {
                for q in TextureQuality::ALL {
                    ui.selectable_value(&mut selected_tex, q, q.label());
                }
            });
    });
    if selected_tex != current_tex {
        app.model.fastflags.set_texture_quality(selected_tex);
    }

    let mut fix_scaling = app.model.fastflags.fix_display_scaling();
    option_row(ui, palette, strings.ff_fix_scaling, "", true, |ui| {
        if toggle_switch(ui, &mut fix_scaling, palette) {
            app.model.fastflags.set_fix_display_scaling(fix_scaling);
        }
    });

    let mut excl_fs = app.model.fastflags.exclusive_fullscreen();
    option_row(
        ui,
        palette,
        strings.ff_exclusive_fullscreen,
        strings.ff_exclusive_fullscreen_desc,
        true,
        |ui| {
            if toggle_switch(ui, &mut excl_fs, palette) {
                app.model.fastflags.set_exclusive_fullscreen(excl_fs);
            }
        },
    );

    match slider_preset_row(
        ui,
        palette,
        strings.ff_frm_quality,
        strings.ff_frm_quality_desc,
        strings.btn_reset,
        strings.label_automatic,
        app.model.fastflags.frm_quality(),
        app.model.fastflags.is_preset_set("Rendering.FRMQualityOverride"),
        0..=21,
        "",
    ) {
        Some(Some(val)) => app.model.fastflags.set_frm_quality(val),
        Some(None) => app.model.fastflags.reset_preset("Rendering.FRMQualityOverride"),
        None => {}
    }

    // ---- Environment & Grass ----
    section_heading(ui, strings.ff_cat_environment, palette);

    match slider_preset_row(
        ui,
        palette,
        strings.ff_grass_max,
        strings.ff_grass_max_desc,
        strings.btn_reset,
        strings.label_automatic,
        app.model.fastflags.max_grass_distance(),
        app.model.fastflags.is_preset_set("Rendering.Grass.MaxDistance"),
        0..=1000,
        "",
    ) {
        Some(Some(val)) => app.model.fastflags.set_max_grass_distance(val),
        Some(None) => app.model.fastflags.reset_preset("Rendering.Grass.MaxDistance"),
        None => {}
    }

    match slider_preset_row(
        ui,
        palette,
        strings.ff_grass_min,
        strings.ff_grass_min_desc,
        strings.btn_reset,
        strings.label_automatic,
        app.model.fastflags.min_grass_distance(),
        app.model.fastflags.is_preset_set("Rendering.Grass.MinDistance"),
        0..=1000,
        "",
    ) {
        Some(Some(val)) => app.model.fastflags.set_min_grass_distance(val),
        Some(None) => app.model.fastflags.reset_preset("Rendering.Grass.MinDistance"),
        None => {}
    }

    match slider_preset_row(
        ui,
        palette,
        strings.ff_grass_motion,
        strings.ff_grass_motion_desc,
        strings.btn_reset,
        strings.label_automatic,
        app.model.fastflags.grass_motion_factor(),
        app.model.fastflags.is_preset_set("Rendering.Grass.MotionFactor"),
        0..=100,
        "%",
    ) {
        Some(Some(val)) => app.model.fastflags.set_grass_motion_factor(val),
        Some(None) => app.model.fastflags.reset_preset("Rendering.Grass.MotionFactor"),
        None => {}
    }

    let mut pause_vox = app.model.fastflags.pause_voxelizer();
    option_row(
        ui,
        palette,
        strings.ff_pause_voxelizer,
        strings.ff_pause_voxelizer_desc,
        true,
        |ui| {
            if toggle_switch(ui, &mut pause_vox, palette) {
                app.model.fastflags.set_pause_voxelizer(pause_vox);
            }
        },
    );

    let mut gray_sky = app.model.fastflags.gray_sky();
    option_row(
        ui,
        palette,
        strings.ff_gray_sky,
        strings.ff_gray_sky_desc,
        true,
        |ui| {
            if toggle_switch(ui, &mut gray_sky, palette) {
                app.model.fastflags.set_gray_sky(gray_sky);
            }
        },
    );

    // ---- Geometry (CSG LOD) ----
    section_heading(ui, strings.ff_cat_geometry, palette);

    match slider_preset_row(
        ui,
        palette,
        strings.ff_csg_master,
        strings.ff_csg_master_desc,
        strings.btn_reset,
        strings.label_automatic,
        app.model.fastflags.csg_distance("Rendering.CSG.Master"),
        app.model.fastflags.is_preset_set("Rendering.CSG.Master"),
        0..=10000,
        "",
    ) {
        Some(Some(val)) => app.model.fastflags.set_csg_distance("Rendering.CSG.Master", val),
        Some(None) => app.model.fastflags.reset_preset("Rendering.CSG.Master"),
        None => {}
    }

    RustrapGuiApp::card_frame(palette).show(ui, |ui| {
        egui::CollapsingHeader::new(
            RichText::new(strings.ff_csg_advanced)
                .size(13.0)
                .strong()
                .color(palette.text),
        )
        .default_open(false)
        .show(ui, |ui| {
            for (preset_key, label) in [
                ("Rendering.CSG.L12", strings.ff_csg_l12),
                ("Rendering.CSG.L23", strings.ff_csg_l23),
                ("Rendering.CSG.L34", strings.ff_csg_l34),
            ] {
                match slider_preset_row(
                    ui,
                    palette,
                    label,
                    "",
                    strings.btn_reset,
                    strings.label_automatic,
                    app.model.fastflags.csg_distance(preset_key),
                    app.model.fastflags.is_preset_set(preset_key),
                    0..=10000,
                    "",
                ) {
                    Some(Some(val)) => app.model.fastflags.set_csg_distance(preset_key, val),
                    Some(None) => app.model.fastflags.reset_preset(preset_key),
                    None => {}
                }
            }
        });
    });

    ui.add_space(10.0);

    let mut reset_active = app.model.fastflags.is_reset_active();
    option_row(
        ui,
        palette,
        strings.ff_reset_config,
        strings.ff_reset_config_desc,
        true,
        |ui| {
            if toggle_switch(ui, &mut reset_active, palette) {
                app.model.fastflags.set_reset_configuration(reset_active);
            }
        },
    );

    option_row(
        ui,
        palette,
        strings.ff_editor_open,
        strings.ff_editor_open_desc,
        true,
        |ui| {
            if ui
                .add(RustrapGuiApp::primary_button(strings.ff_editor_open, palette))
                .clicked()
            {
                app.model.fastflag_editor_open = true;
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn slider_preset_row(
    ui: &mut egui::Ui,
    palette: Palette,
    title: &str,
    description: &str,
    reset_label: &str,
    auto_label: &str,
    current_value: i32,
    is_set: bool,
    range: std::ops::RangeInclusive<i32>,
    suffix: &str,
) -> Option<Option<i32>> {
    let mut val = current_value;
    let mut action = None;
    let display = if is_set {
        format!("{val}{suffix}")
    } else {
        auto_label.to_string()
    };

    option_row(ui, palette, title, description, true, |ui| {
        if ui.add_enabled(is_set, egui::Button::new(reset_label)).clicked() {
            action = Some(None);
        }
        let changed = ui
            .add(egui::Slider::new(&mut val, range).show_value(false))
            .changed();
        ui.label(
            RichText::new(display)
                .size(12.0)
                .color(if is_set { palette.text } else { palette.muted }),
        );
        if changed {
            action = Some(Some(val));
        }
    });

    action
}
