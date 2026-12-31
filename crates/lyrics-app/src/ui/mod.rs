mod arrangement;
mod backstage;
mod chords;
mod icons;
mod language;
mod modes;
mod modules;
mod properties;
mod ribbon;
mod settings;
pub(crate) mod sidebar;
mod song;
mod song_view;

use std::sync::{Arc, Mutex};

use eframe::egui;
use lyrics_core::categories::affected_song_paths;
use lyrics_core::import_reconcile::song_display_title;
use lyrics_core::live::StageOverlay;
use lyrics_core::pptx::PptxFirstSlideMode;

use crate::app::{
    AudioTagImportAction, BeamerViewportState, ImportConflictResolution, PendingCategoryAction,
    ProjectorCraftApp, beamer_viewport_id,
};
use crate::beamer_process::BeamerSyncResult;
use crate::i18n::I18n;
use crate::settings::PresentationStyle;
use crate::theme::RibbonMode;
use crate::time_format::{local_clock_wall_time, remaining_seconds_until_iso};

use icons::icon_image;

pub(crate) fn draw(app: &mut ProjectorCraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    draw_audience_beamer_viewport(app, &ctx);
    if app.backstage_open {
        app.draw_backstage(&ctx, ui);
        draw_pptx_first_slide_modal(app, &ctx);
        draw_audio_tag_import_modal(app, &ctx);
        draw_import_conflict_modal(app, &ctx);
        draw_native_dialog_modal_guard(app, &ctx);
        return;
    }
    if !app.is_native_dialog_open()
        && ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::S))
    {
        app.save_song(false);
    }
    egui::Panel::top("ribbon").exact_size(170.0).show(ui, |ui| {
        app.draw_ribbon(&ctx, ui);
    });
    egui::Panel::bottom("status_bar")
        .exact_size(30.0)
        .show(ui, |ui| {
            app.draw_status_bar(ui);
        });
    if app.active_mode != RibbonMode::Modules {
        egui::Panel::left("song_sidebar")
            .resizable(true)
            .default_size(245.0)
            .min_size(180.0)
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(app.theme.sidebar_fill)
                    .stroke(egui::Stroke::new(1.0, app.theme.border))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        app.draw_sidebar(ui);
                    });
            });
    }
    if app.properties_visible && app.active_mode == RibbonMode::Songs {
        egui::Panel::right("song_properties")
            .resizable(true)
            .default_size(360.0)
            .min_size(300.0)
            .max_size(520.0)
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(app.theme.sidebar_fill)
                    .stroke(egui::Stroke::new(1.0, app.theme.border))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        app.draw_properties(ui);
                    });
            });
    } else if app.active_mode == RibbonMode::Live {
        if app.overlay_panel_collapsed {
            egui::Panel::right("live_overlay_panel_collapsed")
                .exact_size(46.0)
                .resizable(false)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .fill(app.theme.sidebar_fill)
                        .stroke(egui::Stroke::new(1.0, app.theme.border))
                        .inner_margin(6.0)
                        .show(ui, |ui| {
                            app.draw_overlay_channel_panel(ui);
                        });
                });
        } else {
            egui::Panel::right("live_overlay_panel")
                .resizable(true)
                .default_size(290.0)
                .min_size(230.0)
                .max_size(520.0)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .fill(app.theme.sidebar_fill)
                        .stroke(egui::Stroke::new(1.0, app.theme.border))
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            app.draw_overlay_channel_panel(ui);
                        });
                });
        }
    }
    egui::CentralPanel::default().show(ui, |ui| {
        egui::Frame::new()
            .fill(app.theme.window_fill)
            .inner_margin(20.0)
            .show(ui, |ui| {
                app.draw_work_area(ui);
            });
    });
    draw_song_delete_confirmation(app, ui.ctx());
    draw_session_delete_confirmation(app, ui.ctx());
    draw_ai_format_confirmation(app, ui.ctx());
    draw_pptx_first_slide_modal(app, ui.ctx());
    draw_audio_tag_import_modal(app, ui.ctx());
    draw_category_manager_modal(app, ui.ctx());
    draw_import_conflict_modal(app, ui.ctx());
    draw_native_dialog_modal_guard(app, ui.ctx());
}

/// Keeps the parent window strictly modal while an OS-native async file dialog is open,
/// absorbing clicks/drags on desktop environments that do not enforce a compositor grab
/// while allowing the `winit`/`eframe` event loop to stay responsive.
fn draw_native_dialog_modal_guard(app: &ProjectorCraftApp, ctx: &egui::Context) {
    if !app.is_native_dialog_open() {
        return;
    }
    let rect = ctx.content_rect();
    let scrim_alpha = if app.settings.dark_mode { 80 } else { 42 };
    egui::Area::new(egui::Id::unique("native_dialog_modal_guard"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (guard_rect, _) =
                ui.allocate_exact_size(rect.size(), egui::Sense::click_and_drag());
            ui.painter().rect_filled(
                guard_rect,
                0.0,
                egui::Color32::from_black_alpha(scrim_alpha),
            );
        });
}

fn draw_audience_beamer_viewport(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let viewport_id = beamer_viewport_id();
    let library_root = app.settings.last_library_path.clone();
    let live_for_projector = app.live_state_for_server();

    if !app.beamer_window_open {
        let _ = app.beamer_process.sync(
            false,
            &live_for_projector,
            &live_for_projector.to_beamer_payload(),
            &app.audience_presentation_style(),
            "",
            library_root.as_deref(),
        );
        if let Ok(mut state) = app.beamer_state.lock() {
            if state.open {
                state.open = false;
                state.closed_by_user = false;
                state.fullscreen = false;
                ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
            }
        }
        return;
    }

    let payload = live_for_projector.to_beamer_payload();
    let style = app.audience_presentation_style();
    let hint_text = app.i18n.t("live-beamer-window-hint");

    match app.beamer_process.sync(
        true,
        &live_for_projector,
        &payload,
        &style,
        &hint_text,
        library_root.as_deref(),
    ) {
        BeamerSyncResult::RunningDetached => return,
        BeamerSyncResult::ClosedByUser | BeamerSyncResult::Closed => {
            app.beamer_window_open = false;
            return;
        }
        BeamerSyncResult::FallbackViewport => {}
    }

    let mut needs_repaint = false;
    let mut closed_externally = false;

    if let Ok(mut state) = app.beamer_state.lock() {
        if state.closed_by_user {
            closed_externally = true;
            state.open = false;
            state.closed_by_user = false;
            state.fullscreen = false;
        } else {
            if !state.open
                || state.payload != payload
                || state.style != style
                || state.library_root != library_root
            {
                needs_repaint = true;
            }
            state.open = true;
            state.payload = payload;
            state.style = style;
            state.hint_text = hint_text;
            state.library_root = library_root;
        }
    }

    if closed_externally {
        app.beamer_window_open = false;
        return;
    }

    if needs_repaint {
        ctx.request_repaint_of(viewport_id);
    }

    let shared = Arc::clone(&app.beamer_state);
    let builder = egui::ViewportBuilder::default()
        .with_title("ProjectorCraft — Beamer")
        .with_decorations(true)
        .with_resizable(true)
        .with_inner_size([800.0, 450.0]);

    ctx.show_viewport_deferred(viewport_id, builder, move |ui, _class| {
        render_beamer_viewport_contents(ui, &shared);
    });
}

/// Paints a background image using CSS `background-size: cover; background-position: center;`
/// cropping plus an optional dark scrim overlay for text legibility.
pub(crate) fn paint_cover_background_image(
    ui: &egui::Ui,
    rect: egui::Rect,
    image_path: &std::path::Path,
    scrim_opacity: f32,
    rounding: f32,
) {
    if !image_path.is_file() || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let uri = format!("file://{}", image_path.to_string_lossy());
    if let Ok(egui::load::TexturePoll::Ready { texture }) = ui.ctx().try_load_texture(
        &uri,
        egui::TextureOptions::LINEAR,
        egui::load::SizeHint::Size {
            width: rect.width().ceil().max(1.0) as u32,
            height: rect.height().ceil().max(1.0) as u32,
            maintain_aspect_ratio: true,
        },
    ) {
        let tex_size = texture.size;
        let uv = if tex_size.x > 0.0 && tex_size.y > 0.0 {
            let rect_aspect = rect.width() / rect.height();
            let tex_aspect = tex_size.x / tex_size.y;
            if tex_aspect > rect_aspect {
                let visible_u = (rect_aspect / tex_aspect).clamp(0.0, 1.0);
                let margin = (1.0 - visible_u) * 0.5;
                egui::Rect::from_min_max(egui::pos2(margin, 0.0), egui::pos2(1.0 - margin, 1.0))
            } else {
                let visible_v = (tex_aspect / rect_aspect).clamp(0.0, 1.0);
                let margin = (1.0 - visible_v) * 0.5;
                egui::Rect::from_min_max(egui::pos2(0.0, margin), egui::pos2(1.0, 1.0 - margin))
            }
        } else {
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
        };
        let painter = ui.painter_at(rect);
        painter.add(
            egui::epaint::RectShape::filled(rect, rounding, egui::Color32::WHITE)
                .with_texture(texture.id, uv),
        );
        let alpha = (scrim_opacity.clamp(0.0, 0.85) * 255.0).round() as u8;
        if alpha > 0 {
            painter.rect_filled(rect, rounding, egui::Color32::from_black_alpha(alpha));
        }
    } else {
        ui.ctx().request_repaint();
    }
}

/// Paints an image centered inside `rect` preserving aspect ratio (`object-fit: contain`).
pub(crate) fn paint_contained_image(
    ui: &egui::Ui,
    rect: egui::Rect,
    image_path: &std::path::Path,
    rounding: f32,
) {
    if !image_path.is_file() || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return;
    }
    let uri = format!("file://{}", image_path.to_string_lossy());
    if let Ok(egui::load::TexturePoll::Ready { texture }) = ui.ctx().try_load_texture(
        &uri,
        egui::TextureOptions::LINEAR,
        egui::load::SizeHint::Size {
            width: rect.width().ceil().max(1.0) as u32,
            height: rect.height().ceil().max(1.0) as u32,
            maintain_aspect_ratio: true,
        },
    ) {
        let tex_size = texture.size;
        let dest = if tex_size.x > 0.0 && tex_size.y > 0.0 {
            let scale = (rect.width() / tex_size.x).min(rect.height() / tex_size.y);
            let target_size = egui::vec2(tex_size.x * scale, tex_size.y * scale);
            egui::Rect::from_center_size(rect.center(), target_size)
        } else {
            rect
        };
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter_at(rect);
        painter.add(
            egui::epaint::RectShape::filled(dest, rounding, egui::Color32::WHITE)
                .with_texture(texture.id, uv),
        );
    } else {
        ui.ctx().request_repaint();
    }
}

/// Paints a single centered text string with an optional multi-pass outline stroke.
pub(crate) fn paint_outlined_text_centered(
    ui: &egui::Ui,
    center: egui::Pos2,
    text: &str,
    font_id: egui::FontId,
    fg: egui::Color32,
    outline: Option<(egui::Color32, f32)>,
) {
    let painter = ui.painter();
    let main_galley = painter.layout_no_wrap(text.to_owned(), font_id.clone(), fg);
    let top_left = center - main_galley.size() * 0.5;
    if let Some((outline_color, width)) = outline {
        if width > 0.0 {
            let stroke_galley = painter.layout_no_wrap(text.to_owned(), font_id, outline_color);
            let steps: usize = if width >= 3.0 { 12 } else { 8 };
            for step in 0..steps {
                let angle = (step as f32) * std::f32::consts::TAU / (steps as f32);
                let offset = egui::vec2(angle.cos() * width, angle.sin() * width);
                painter.galley(top_left + offset, stroke_galley.clone(), outline_color);
            }
        }
    }
    painter.galley(top_left, main_galley, fg);
}

fn draw_outlined_beamer_label(
    ui: &mut egui::Ui,
    text: &str,
    font_size: f32,
    fg: egui::Color32,
    outline: Option<(egui::Color32, f32)>,
    align: egui::Align,
) {
    let wrap_width = ui.available_width().max(60.0);
    let font_id = egui::FontId::proportional(font_size);

    let build_job = |color: egui::Color32| {
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font_id.clone(), color, wrap_width);
        job.halign = align;
        job
    };

    let main_galley = ui.painter().layout_job(build_job(fg));
    let galley_size = main_galley.size();
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(galley_size.x.min(wrap_width), galley_size.y),
        egui::Sense::hover(),
    );
    let origin = match align {
        egui::Align::Center => egui::pos2(rect.center().x, rect.top()),
        egui::Align::RIGHT => egui::pos2(rect.right(), rect.top()),
        egui::Align::LEFT => rect.left_top(),
    };

    if let Some((outline_color, width)) = outline {
        if width > 0.0 {
            let stroke_galley = ui.painter().layout_job(build_job(outline_color));
            let steps: usize = if width >= 3.0 { 12 } else { 8 };
            for step in 0..steps {
                let angle = (step as f32) * std::f32::consts::TAU / (steps as f32);
                let offset = egui::vec2(angle.cos() * width, angle.sin() * width);
                ui.painter()
                    .galley(origin + offset, stroke_galley.clone(), outline_color);
            }
        }
    }
    ui.painter().galley(origin, main_galley, fg);
}

pub(crate) fn render_beamer_viewport_contents(
    ui: &mut egui::Ui,
    shared: &Arc<Mutex<BeamerViewportState>>,
) {
    let ctx = ui.ctx().clone();
    let (payload, style, mut is_fullscreen, hint_text, library_root) = match shared.lock() {
        Ok(state) => (
            state.payload.clone(),
            state.style.clone(),
            state.fullscreen,
            state.hint_text.clone(),
            state.library_root.clone(),
        ),
        Err(_) => return,
    };

    let (close_requested, escape_pressed, f11_pressed) = ctx.input(|input| {
        (
            input.viewport().close_requested(),
            input.key_pressed(egui::Key::Escape),
            input.key_pressed(egui::Key::F11),
        )
    });

    if close_requested || (escape_pressed && !is_fullscreen) {
        if let Ok(mut state) = shared.lock() {
            state.closed_by_user = true;
            state.fullscreen = false;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }

    let mut toggle_fullscreen = f11_pressed;
    if escape_pressed && is_fullscreen {
        toggle_fullscreen = true;
    }

    let group_bg = (!payload.blackout)
        .then_some(payload.background.as_ref())
        .flatten();
    let bg = if payload.blackout {
        egui::Color32::BLACK
    } else if let Some(rgb) = group_bg.and_then(|b| b.background_color) {
        PresentationStyle::color32(rgb)
    } else {
        PresentationStyle::color32(style.background)
    };
    let fg = group_bg
        .and_then(|b| b.text_color)
        .map(PresentationStyle::color32)
        .unwrap_or_else(|| PresentationStyle::color32(style.lyrics_color));
    let highlight = group_bg
        .and_then(|b| b.highlight_color)
        .map(PresentationStyle::color32)
        .unwrap_or_else(|| PresentationStyle::color32(style.highlight_color));

    let resolved_bg_image = group_bg
        .and_then(|b| b.image_path.as_deref())
        .and_then(|rel| {
            library_root
                .as_deref()
                .and_then(|root| lyrics_core::media::resolve_library_media_path(root, rel))
        });
    let scrim_opacity = group_bg.map(|b| b.scrim_opacity).unwrap_or(0.0);
    let text_outline = style.text_outline_enabled.then(|| {
        (
            PresentationStyle::color32(style.text_outline_color),
            style.text_outline_width.clamp(0.5, 6.0),
        )
    });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(bg).inner_margin(36.0))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();
            let panel_rect = ctx.content_rect();
            let active_image_content = (!payload.blackout && !payload.clear_text)
                .then_some(payload.active_content.as_ref())
                .flatten()
                .filter(|content| content.content_type == "image");

            if let Some(img_content) = active_image_content {
                let cfg = img_content
                    .metadata
                    .get("config")
                    .unwrap_or(&img_content.metadata);
                let fit = cfg
                    .get("fit")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("cover");
                let uri = img_content
                    .uri
                    .as_deref()
                    .or_else(|| cfg.get("uri").and_then(serde_json::Value::as_str));
                if let (Some(root), Some(rel)) = (library_root.as_deref(), uri) {
                    if let Some(full) = lyrics_core::media::resolve_library_media_path(root, rel) {
                        if fit.eq_ignore_ascii_case("contain") {
                            paint_contained_image(ui, panel_rect, &full, 0.0);
                        } else {
                            paint_cover_background_image(ui, panel_rect, &full, 0.0, 0.0);
                        }
                    }
                }
            } else if let Some(img_path) = resolved_bg_image.as_deref() {
                paint_cover_background_image(ui, panel_rect, img_path, scrim_opacity, 0.0);
            }
            let canvas_response = ui.interact(
                full_rect,
                egui::Id::unique("beamer_canvas_interact"),
                egui::Sense::click_and_drag(),
            );

            if canvas_response.double_clicked() {
                toggle_fullscreen = true;
            } else if !is_fullscreen
                && canvas_response.drag_started_by(egui::PointerButton::Primary)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            if !payload.blackout {
                // Render Beamer-routed module overlays cleanly using their preset style colors
                for addon in &payload.active_addons {
                    let style_val = addon.payload.data.get("style");
                    let fg_hex = style_val
                        .and_then(|s| s.get("text_color"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("#FFFFFF");
                    let bg_hex = style_val
                        .and_then(|s| s.get("background_color"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("#1E293B");
                    let fg_rgb = lyrics_core::module::parse_hex_rgb(fg_hex, [255, 255, 255]);
                    let bg_rgb = lyrics_core::module::parse_hex_rgb(bg_hex, [30, 41, 59]);
                    let display_text = if addon.payload.addon_type == "clock" {
                        ctx.request_repaint_after(std::time::Duration::from_millis(500));
                        let template = addon.payload.text.as_deref().unwrap_or("");
                        lyrics_core::module::format_clock_template(
                            template,
                            local_clock_wall_time(),
                        )
                    } else if addon.payload.addon_type == "countdown" {
                        ctx.request_repaint_after(std::time::Duration::from_millis(500));
                        let remaining_secs = addon
                            .payload
                            .data
                            .get("target_iso")
                            .and_then(serde_json::Value::as_str)
                            .map(|iso| remaining_seconds_until_iso(iso, chrono::Utc::now()))
                            .unwrap_or(0);
                        let template = addon
                            .payload
                            .text
                            .as_deref()
                            .or(addon.payload.title.as_deref())
                            .unwrap_or("");
                        lyrics_core::module::format_countdown_template(template, remaining_secs)
                    } else {
                        addon
                            .payload
                            .text
                            .clone()
                            .or_else(|| addon.payload.title.clone())
                            .unwrap_or_default()
                    };
                    if !display_text.trim().is_empty() {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(bg_rgb[0], bg_rgb[1], bg_rgb[2]))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(18, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new(display_text)
                                            .size((style.lyrics_font_size * 0.95).max(24.0))
                                            .strong()
                                            .color(egui::Color32::from_rgb(
                                                fg_rgb[0], fg_rgb[1], fg_rgb[2],
                                            )),
                                    );
                                });
                            });
                        ui.add_space(12.0);
                    }
                }

                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.14);
                    if payload.active_addons.is_empty() {
                        if let Some(overlay) = &payload.stage_overlay {
                            let text = match overlay {
                                StageOverlay::Clock => {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                                    chrono::Local::now().format("%H:%M:%S").to_string()
                                }
                                StageOverlay::Countdown { label, target_iso } => {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(
                                        500,
                                    ));
                                    let remaining_secs =
                                        remaining_seconds_until_iso(target_iso, chrono::Utc::now());
                                    lyrics_core::module::format_countdown_template(
                                        label,
                                        remaining_secs,
                                    )
                                }
                                StageOverlay::InfoText { text } => text.clone(),
                                StageOverlay::BibleVerse { reference, text } => {
                                    format!("{reference}\n{text}")
                                }
                            };
                            ui.label(
                                egui::RichText::new(text)
                                    .size((style.lyrics_font_size * 1.1).max(28.0))
                                    .strong()
                                    .color(highlight),
                            );
                            ui.add_space(24.0);
                        }
                    }

                    if let Some(content) = &payload.active_content {
                        if !payload.clear_text {
                            render_beamer_content_slide(
                                ui,
                                content,
                                &style,
                                fg,
                                highlight,
                                text_outline,
                            );
                        }
                    } else {
                        let line_size = style.lyrics_font_size.max(32.0);
                        for line in &payload.lines {
                            draw_outlined_beamer_label(
                                ui,
                                line,
                                line_size,
                                fg,
                                text_outline,
                                egui::Align::Center,
                            );
                        }
                    }
                });
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                if !is_fullscreen && !payload.blackout && !hint_text.is_empty() {
                    ui.label(
                        egui::RichText::new(&hint_text)
                            .small()
                            .color(fg.gamma_multiply(0.45)),
                    );
                }
                if !payload.blackout && !payload.copyright.trim().is_empty() {
                    ui.label(
                        egui::RichText::new(&payload.copyright)
                            .size(14.0)
                            .color(fg.gamma_multiply(0.65)),
                    );
                }
            });
        });

    if toggle_fullscreen {
        is_fullscreen = !is_fullscreen;
        if let Ok(mut state) = shared.lock() {
            state.fullscreen = is_fullscreen;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(is_fullscreen));
    }
}

fn render_beamer_content_slide(
    ui: &mut egui::Ui,
    content: &lyrics_core::plugin::ContentDescriptor,
    style: &PresentationStyle,
    default_fg: egui::Color32,
    highlight: egui::Color32,
    text_outline: Option<(egui::Color32, f32)>,
) {
    let config = content
        .metadata
        .get("config")
        .unwrap_or(&content.metadata);
    let fg = content
        .metadata
        .get("style")
        .and_then(|s| s.get("text_color"))
        .and_then(serde_json::Value::as_str)
        .map(|hex| {
            let rgb = lyrics_core::module::parse_hex_rgb(
                hex,
                [default_fg.r(), default_fg.g(), default_fg.b()],
            );
            egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
        })
        .unwrap_or(default_fg);

    let base_size = style.lyrics_font_size.max(28.0);
    let heading = config
        .get("heading")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| content.label.trim());

    match content.content_type.as_str() {
        "image" => {
            // Image itself is already rendered full-screen onto panel_rect; show optional caption.
            let caption = config
                .get("caption")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if !caption.is_empty() {
                ui.add_space(ui.available_height() * 0.62);
                draw_outlined_beamer_label(
                    ui,
                    caption,
                    (base_size * 0.95).max(26.0),
                    fg,
                    text_outline,
                    egui::Align::Center,
                );
            }
        }
        "schedule" => {
            if !heading.is_empty() {
                draw_outlined_beamer_label(
                    ui,
                    heading,
                    (base_size * 1.15).max(34.0),
                    highlight,
                    text_outline,
                    egui::Align::Center,
                );
                ui.add_space(22.0);
            }
            if let Some(rows) = config.get("rows").and_then(serde_json::Value::as_array) {
                egui::Grid::new("beamer_schedule_grid")
                    .num_columns(2)
                    .spacing([36.0, 14.0])
                    .show(ui, |ui| {
                        for row in rows {
                            let when = row
                                .get("when")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .trim();
                            let text = row
                                .get("text")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .trim();
                            if when.is_empty() && text.is_empty() {
                                continue;
                            }
                            draw_outlined_beamer_label(
                                ui,
                                when,
                                base_size * 0.92,
                                highlight,
                                text_outline,
                                egui::Align::LEFT,
                            );
                            draw_outlined_beamer_label(
                                ui,
                                text,
                                base_size * 0.92,
                                fg,
                                text_outline,
                                egui::Align::LEFT,
                            );
                            ui.end_row();
                        }
                    });
            }
        }
        "freetext" => {
            if !heading.is_empty() {
                draw_outlined_beamer_label(
                    ui,
                    heading,
                    (base_size * 1.15).max(34.0),
                    highlight,
                    text_outline,
                    egui::Align::Center,
                );
                ui.add_space(18.0);
            }
            let body = config
                .get("body")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            for line in body.lines() {
                if line.trim().is_empty() {
                    ui.add_space(base_size * 0.5);
                } else {
                    draw_outlined_beamer_label(
                        ui,
                        line,
                        base_size,
                        fg,
                        text_outline,
                        egui::Align::Center,
                    );
                }
            }
        }
        _ => {
            if !heading.is_empty() {
                draw_outlined_beamer_label(
                    ui,
                    heading,
                    base_size,
                    fg,
                    text_outline,
                    egui::Align::Center,
                );
            }
        }
    }
}

fn draw_import_conflict_modal(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let Some((current_num, total, remaining, conflict)) = app.pending_import_session.as_ref().and_then(|session| {
        session.current_conflict().map(|conflict| {
            (
                session.current_index + 1,
                session.conflicts.len(),
                session.remaining_conflicts(),
                conflict.clone(),
            )
        })
    }) else {
        return;
    };

    let heading = app.i18n.t_args(
        "dialog-import-conflict-title",
        &[("current", current_num.into()), ("total", total.into())],
    );
    let existing_title = song_display_title(&conflict.existing_song);
    let incoming_title = song_display_title(&conflict.incoming_song);
    let body = app.i18n.t_one("dialog-import-conflict-body", "title", &existing_title);
    let ref_line = app.i18n.t_args(
        "dialog-import-conflict-ref",
        &[
            ("source", conflict.matched_ref.source.as_str().into()),
            ("value", conflict.matched_ref.value.as_str().into()),
        ],
    );
    let changed_labels = conflict
        .changed_fields
        .iter()
        .map(|field| app.i18n.t(field.label_key()))
        .collect::<Vec<_>>()
        .join(", ");
    let changes_line = app
        .i18n
        .t_one("dialog-import-conflict-changes", "fields", changed_labels);
    let incoming_title_line = (incoming_title != existing_title).then(|| {
        app.i18n
            .t_one("dialog-import-conflict-incoming-title", "title", &incoming_title)
    });

    let overwrite_label = app.i18n.t("dialog-import-conflict-overwrite");
    let create_new_label = app.i18n.t("dialog-import-conflict-create-new");
    let skip_label = app.i18n.t("dialog-import-conflict-skip");
    let overwrite_all_label = app.i18n.t("dialog-import-conflict-overwrite-all");
    let create_new_all_label = app.i18n.t("dialog-import-conflict-create-new-all");
    let skip_all_label = app.i18n.t("dialog-import-conflict-skip-all");
    let muted = app.theme.text_muted;

    let mut single_choice: Option<ImportConflictResolution> = None;
    let mut batch_choice: Option<ImportConflictResolution> = None;

    let modal = egui::Modal::new(egui::Id::unique("import_conflict_modal")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.heading(&heading);
        ui.add_space(6.0);
        ui.label(&body);
        if let Some(ref line) = incoming_title_line {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(line).strong());
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new(&ref_line).small().color(muted));
        ui.label(egui::RichText::new(&changes_line).small().color(muted));
        ui.add_space(12.0);

        ui.horizontal_wrapped(|ui| {
            if ui.button(&overwrite_label).clicked() {
                single_choice = Some(ImportConflictResolution::Overwrite);
            }
            if ui.button(&create_new_label).clicked() {
                single_choice = Some(ImportConflictResolution::CreateNew);
            }
            if ui.button(&skip_label).clicked() {
                single_choice = Some(ImportConflictResolution::Skip);
            }
        });

        if remaining > 1 {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button(&overwrite_all_label).clicked() {
                    batch_choice = Some(ImportConflictResolution::Overwrite);
                }
                if ui.small_button(&create_new_all_label).clicked() {
                    batch_choice = Some(ImportConflictResolution::CreateNew);
                }
                if ui.small_button(&skip_all_label).clicked() {
                    batch_choice = Some(ImportConflictResolution::Skip);
                }
            });
        }
    });

    if let Some(choice) = batch_choice {
        app.resolve_all_remaining_import_conflicts(choice);
    } else if let Some(choice) = single_choice {
        app.resolve_current_import_conflict(choice);
    } else if modal.should_close() {
        app.resolve_current_import_conflict(ImportConflictResolution::Skip);
    }
}

fn draw_song_delete_confirmation(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    if !app.pending_song_delete {
        return;
    }

    let title = app.i18n.t("dialog-delete-song-title");
    let body = app.i18n.t("dialog-delete-song-body");
    let yes_label = app.i18n.t("common-yes");
    let no_label = app.i18n.t("common-no");

    let modal = egui::Modal::new(egui::Id::unique("delete_song_confirmation")).show(ctx, |ui| {
        ui.heading(&title);
        ui.label(&body);
        ui.horizontal(|ui| {
            let yes = ui.button(&yes_label).clicked();
            let no = ui.button(&no_label).clicked();
            (yes, no)
        })
    });

    if modal.inner.inner.0 {
        app.delete_current_song();
    } else if modal.inner.inner.1 || modal.should_close() {
        app.pending_song_delete = false;
        app.status_message = app.i18n.t("status-song-delete-cancelled");
    }
}

fn draw_session_delete_confirmation(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let Some(session_id) = app.pending_session_delete.clone() else {
        return;
    };
    let session_name = app
        .sessions
        .iter()
        .find(|s| s.session.id == session_id)
        .map(|s| s.session.name.clone())
        .unwrap_or_default();

    let title = app.i18n.t("dialog-delete-session-title");
    let body = app
        .i18n
        .t_one("dialog-delete-session-body", "name", &session_name);
    let yes_label = app.i18n.t("common-yes");
    let no_label = app.i18n.t("common-no");

    let modal =
        egui::Modal::new(egui::Id::unique("delete_session_confirmation")).show(ctx, |ui| {
            ui.heading(&title);
            ui.label(&body);
            ui.horizontal(|ui| {
                let yes = ui.button(&yes_label).clicked();
                let no = ui.button(&no_label).clicked();
                (yes, no)
            })
        });

    if modal.inner.inner.0 {
        app.delete_session_by_id(&session_id);
    } else if modal.inner.inner.1 || modal.should_close() {
        app.pending_session_delete = None;
    }
}

fn draw_ai_format_confirmation(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let Some(tags) = app.pending_ai_format_detect.clone() else {
        return;
    };

    let preview = if tags.len() > 5 {
        format!("{}, ...", tags[..5].join(", "))
    } else {
        tags.join(", ")
    };

    let title = app.i18n.t("dialog-ai-format-title");
    let body = app.i18n.t("dialog-ai-format-body");
    let detected = app
        .i18n
        .t_one("dialog-ai-format-detected-tags", "tags", preview);
    let chords_note = app.i18n.t("dialog-ai-format-chords-note");
    let yes_label = app.i18n.t("dialog-ai-format-yes");
    let no_label = app.i18n.t("dialog-ai-format-no");
    let cancel_label = app.i18n.t("common-cancel");

    let modal = egui::Modal::new(egui::Id::unique("ai_format_confirmation")).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.heading(&title);
        ui.add_space(6.0);
        ui.label(&body);
        ui.add_space(6.0);
        ui.label(&detected);
        ui.add_space(4.0);
        ui.small(&chords_note);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let use_ai = ui.button(&yes_label).clicked();
            let standard = ui.button(&no_label).clicked();
            let cancel = ui.button(&cancel_label).clicked();
            (use_ai, standard, cancel)
        })
    });

    let (use_ai, standard, cancel) = modal.inner.inner;
    if use_ai {
        app.apply_auto_detect_sections(true);
    } else if standard {
        app.apply_auto_detect_sections(false);
    } else if cancel || modal.should_close() {
        app.pending_ai_format_detect = None;
        app.status_message = app.i18n.t("status-auto-detect-cancelled");
    }
}

fn draw_pptx_first_slide_modal(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let Some(pending) = app.pending_pptx_import.clone() else {
        return;
    };

    let title = app.i18n.t("dialog-pptx-first-slide-title");
    let body = app.i18n.t("dialog-pptx-first-slide-body");
    let preview_label = app.i18n.t("dialog-pptx-first-slide-preview-label");
    let yes_label = app.i18n.t("dialog-pptx-first-slide-yes");
    let yes_always_label = app.i18n.t("dialog-pptx-first-slide-yes-always");
    let no_label = app.i18n.t("dialog-pptx-first-slide-no");
    let cancel_label = app.i18n.t("common-cancel");

    let modal = egui::Modal::new(egui::Id::unique("pptx_first_slide_confirmation")).show(
        ctx,
        |ui| {
            ui.set_max_width(500.0);
            ui.heading(&title);
            ui.add_space(6.0);
            ui.label(&body);

            if let Some(preview) = pending.first_slide_preview.as_deref() {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(&preview_label)
                        .small()
                        .color(app.theme.text_muted),
                );
                ui.add_space(3.0);
                egui::Frame::new()
                    .fill(app.theme.panel_fill)
                    .stroke(egui::Stroke::new(1.0, app.theme.border))
                    .corner_radius(4.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(preview)
                                .small()
                                .color(app.theme.text_primary),
                        );
                    });
            }

            ui.add_space(12.0);
            ui.vertical(|ui| {
                let yes = ui
                    .add_sized([ui.available_width(), 28.0], egui::Button::new(&yes_label))
                    .clicked();
                ui.add_space(4.0);
                let yes_always = ui
                    .add_sized(
                        [ui.available_width(), 28.0],
                        egui::Button::new(&yes_always_label),
                    )
                    .clicked();
                ui.add_space(4.0);
                let no = ui
                    .add_sized([ui.available_width(), 28.0], egui::Button::new(&no_label))
                    .clicked();
                ui.add_space(6.0);
                let cancel = ui.button(&cancel_label).clicked();
                (yes, yes_always, no, cancel)
            })
            .inner
        },
    );

    let (yes, yes_always, no, cancel) = modal.inner;
    if yes {
        app.resolve_pending_pptx_import(PptxFirstSlideMode::UseAsTitle, false);
    } else if yes_always {
        app.resolve_pending_pptx_import(PptxFirstSlideMode::UseAsTitle, true);
    } else if no {
        app.resolve_pending_pptx_import(PptxFirstSlideMode::ImportAsSection, false);
    } else if cancel || modal.should_close() {
        app.pending_pptx_import = None;
        app.status_message = app.i18n.t("status-pptx-import-cancelled");
    }
}

fn draw_audio_tag_import_modal(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    let Some(pending) = app.pending_audio_tag_import.clone() else {
        return;
    };

    let current_title = if app.song_title.trim().is_empty() {
        app.i18n.t("song-untitled")
    } else {
        app.song_title.clone()
    };
    let heading = app.i18n.t("dialog-audio-tags-title");
    let body = app
        .i18n
        .t_one("dialog-audio-tags-body", "filename", &pending.filename);
    let preview_label = app.i18n.t("dialog-audio-tags-preview-label");
    let merge_label = app
        .i18n
        .t_one("dialog-audio-tags-merge", "title", &current_title);
    let create_new_label = app.i18n.t("dialog-audio-tags-create-new");
    let cancel_label = app.i18n.t("common-cancel");

    let mut summary_lines: Vec<String> = Vec::new();
    let incoming_title = song_display_title(&pending.incoming);
    if !incoming_title.trim().is_empty() {
        summary_lines.push(format!("{}: {incoming_title}", app.i18n.t("song-title")));
    }
    if let Some(artist) = pending
        .incoming
        .metadata
        .credits
        .iter()
        .find(|c| c.role.eq_ignore_ascii_case("artist"))
    {
        summary_lines.push(format!("{}: {}", app.i18n.t("song-artist"), artist.name));
    }
    if !pending.incoming.metadata.album.is_empty() {
        summary_lines.push(format!(
            "{}: {}",
            app.i18n.t("properties-album"),
            pending.incoming.metadata.album
        ));
    }
    let mut musical_bits = Vec::new();
    if !pending.incoming.metadata.year.is_empty() {
        musical_bits.push(pending.incoming.metadata.year.clone());
    }
    if !pending.incoming.musical.original_key.is_empty() {
        musical_bits.push(format!(
            "{}: {}",
            app.i18n.t("song-key"),
            pending.incoming.musical.original_key
        ));
    }
    if !pending.incoming.musical.bpm.is_empty() {
        musical_bits.push(format!("{} BPM", pending.incoming.musical.bpm));
    }
    if !pending.incoming.musical.duration.is_empty() {
        musical_bits.push(pending.incoming.musical.duration.clone());
    }
    if !musical_bits.is_empty() {
        summary_lines.push(musical_bits.join(" · "));
    }
    let has_lyrics = pending
        .incoming
        .languages
        .values()
        .any(|l| !l.sections.is_empty());
    summary_lines.push(if has_lyrics {
        app.i18n.t("dialog-audio-tags-lyrics-present")
    } else {
        app.i18n.t("dialog-audio-tags-lyrics-absent")
    });
    let preview_text = summary_lines.join("\n");

    let modal = egui::Modal::new(egui::Id::unique("audio_tags_import_choice")).show(ctx, |ui| {
        ui.set_max_width(500.0);
        ui.heading(&heading);
        ui.add_space(6.0);
        ui.label(&body);

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(&preview_label)
                .small()
                .color(app.theme.text_muted),
        );
        ui.add_space(3.0);
        egui::Frame::new()
            .fill(app.theme.panel_fill)
            .stroke(egui::Stroke::new(1.0, app.theme.border))
            .corner_radius(4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(&preview_text)
                        .small()
                        .color(app.theme.text_primary),
                );
            });

        ui.add_space(12.0);
        ui.vertical(|ui| {
            let merge = ui
                .add_sized([ui.available_width(), 28.0], egui::Button::new(&merge_label))
                .clicked();
            ui.add_space(4.0);
            let create_new = ui
                .add_sized(
                    [ui.available_width(), 28.0],
                    egui::Button::new(&create_new_label),
                )
                .clicked();
            ui.add_space(6.0);
            let cancel = ui.button(&cancel_label).clicked();
            (merge, create_new, cancel)
        })
        .inner
    });

    let (merge, create_new, cancel) = modal.inner;
    if merge {
        app.resolve_pending_audio_tag_import(AudioTagImportAction::MergeIntoCurrent);
    } else if create_new {
        app.resolve_pending_audio_tag_import(AudioTagImportAction::CreateNew);
    } else if cancel || modal.should_close() {
        app.pending_audio_tag_import = None;
        app.status_message = app.i18n.t("status-audio-tags-cancelled");
    }
}

fn draw_category_manager_modal(app: &mut ProjectorCraftApp, ctx: &egui::Context) {
    if let Some(action) = app.pending_category_action.clone() {
        let affected_count = match &action {
            PendingCategoryAction::Rename { affected_paths, .. }
            | PendingCategoryAction::Delete { affected_paths, .. } => affected_paths.len(),
        };
        let heading = match &action {
            PendingCategoryAction::Rename { .. } => app.i18n.t("dialog-category-rename-title"),
            PendingCategoryAction::Delete { .. } => app.i18n.t("dialog-category-delete-title"),
        };
        let body = app
            .i18n
            .t_count("dialog-category-confirm-body", affected_count);
        let yes_label = app.i18n.t("common-yes");
        let no_label = app.i18n.t("common-no");

        let modal = egui::Modal::new(egui::Id::unique("category_action_confirmation")).show(
            ctx,
            |ui| {
                ui.set_max_width(420.0);
                ui.heading(&heading);
                ui.add_space(6.0);
                ui.label(&body);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let yes = ui.button(&yes_label).clicked();
                    let no = ui.button(&no_label).clicked();
                    (yes, no)
                })
            },
        );

        let (yes, no) = modal.inner.inner;
        if yes {
            app.confirm_pending_category_action();
        } else if no || modal.should_close() {
            app.cancel_pending_category_action();
        }
        return;
    }

    if !app.category_manager_open {
        return;
    }

    let tint = app.theme.text_primary;
    let danger = app.theme.danger;
    let i18n = app.i18n.clone();
    let mut add_requested = false;
    let mut rename_request = None;
    let mut delete_request = None;
    let mut close_requested = false;

    let modal = egui::Modal::new(egui::Id::unique("category_manager_modal")).show(ctx, |ui| {
        ui.set_width(380.0);
        draw_category_manager_contents(
            ui,
            &i18n,
            &mut app.category_manager_new_name,
            &mut app.category_edit_drafts,
            &app.library_summaries,
            tint,
            danger,
            &mut add_requested,
            &mut rename_request,
            &mut delete_request,
            &mut close_requested,
        );
    });

    if add_requested {
        app.add_catalog_category();
    } else if let Some((old_name, new_name)) = rename_request {
        app.request_category_rename(old_name, new_name);
    } else if let Some(name) = delete_request {
        app.request_category_delete(name);
    } else if close_requested || modal.should_close() {
        app.category_manager_open = false;
        app.sync_category_edit_drafts();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_category_manager_contents(
    ui: &mut egui::Ui,
    i18n: &I18n,
    new_category_name: &mut String,
    category_edit_drafts: &mut [(String, String)],
    library_summaries: &[lyrics_core::library::SongSummary],
    tint: egui::Color32,
    danger: egui::Color32,
    add_requested: &mut bool,
    rename_request: &mut Option<(String, String)>,
    delete_request: &mut Option<String>,
    close_requested: &mut bool,
) {
    ui.heading(i18n.t("dialog-category-manager-title"));
    ui.add_space(8.0);

    ui.horizontal(|ui| {
        let input_response = ui.add(
            egui::TextEdit::singleline(new_category_name)
                .hint_text(i18n.t("dialog-category-new-hint"))
                .desired_width(330.0),
        );
        let add_clicked = ui
            .add(egui::Button::image(icon_image("plus", 18.0, tint)).small())
            .on_hover_text(i18n.t("properties-add-category-tooltip"))
            .clicked();
        if add_clicked
            || (input_response.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            *add_requested = true;
        }
    });

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(4.0);

    if category_edit_drafts.is_empty() {
        ui.label(i18n.t("dialog-category-empty"));
    } else {
        let rename_label = i18n.t("common-rename");
        let delete_tooltip = i18n.t("dialog-category-delete-tooltip");
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (original, draft) in category_edit_drafts.iter_mut() {
                    let usage_count = affected_song_paths(library_summaries, original).len();
                    ui.horizontal(|ui| {
                        let response =
                            ui.add(egui::TextEdit::singleline(draft).desired_width(210.0));
                        ui.weak(format!("({usage_count})")).on_hover_text(
                            i18n.t_count("dialog-category-usage-tooltip", usage_count),
                        );
                        let trimmed = draft.trim();
                        let can_rename = !trimmed.is_empty() && trimmed != original.as_str();
                        let enter_pressed = response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        if ui
                            .add_enabled(can_rename, egui::Button::new(&rename_label))
                            .clicked()
                            || (enter_pressed && can_rename)
                        {
                            *rename_request = Some((original.clone(), trimmed.to_owned()));
                        }
                        if ui
                            .add(egui::Button::image(icon_image("trash", 18.0, danger)).small())
                            .on_hover_text(&delete_tooltip)
                            .clicked()
                        {
                            *delete_request = Some(original.clone());
                        }
                    });
                }
            });
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if ui.button(i18n.t("common-close")).clicked() {
            *close_requested = true;
        }
    });
}

/// Formats the remaining duration until `target_iso` (RFC3339) as `MM:SS` or `H:MM:SS`,
/// clamping cleanly to `00:00` once the countdown has expired.
#[cfg(test)]
fn format_countdown_remaining(target_iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let Ok(target) = chrono::DateTime::parse_from_rfc3339(target_iso) else {
        return target_iso.to_owned();
    };
    let remaining_secs = (target.with_timezone(&chrono::Utc) - now)
        .num_seconds()
        .max(0);
    let hours = remaining_secs / 3600;
    let minutes = (remaining_secs % 3600) / 60;
    let seconds = remaining_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::AppLocale;

    #[test]
    fn category_manager_modal_has_compact_stable_size() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let i18n = I18n::new(AppLocale::En);
        let mut new_name = String::new();
        let mut drafts = vec![
            ("Lobpreis".to_owned(), "Lobpreis".to_owned()),
            ("Weihnachten".to_owned(), "Weihnachten".to_owned()),
            ("Schlager".to_owned(), "Schlager".to_owned()),
        ];
        let mut sizes = Vec::new();

        for _ in 0..15 {
            let mut modal_size = egui::Vec2::ZERO;
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                let modal = egui::Modal::new(egui::Id::unique("category_manager_modal")).show(
                    ui.ctx(),
                    |ui| {
                        ui.set_width(380.0);
                        let mut add_requested = false;
                        let mut rename_request = None;
                        let mut delete_request = None;
                        let mut close_requested = false;
                        draw_category_manager_contents(
                            ui,
                            &i18n,
                            &mut new_name,
                            &mut drafts,
                            &[],
                            egui::Color32::WHITE,
                            egui::Color32::RED,
                            &mut add_requested,
                            &mut rename_request,
                            &mut delete_request,
                            &mut close_requested,
                        );
                    },
                );
                modal_size = modal.response.rect.size();
            });
            output.textures_delta.clear();
            sizes.push(modal_size);
        }

        let reference = sizes[2];
        assert!(
            reference.x > 300.0 && reference.x < 460.0,
            "modal width should stay compact: {sizes:?}"
        );
        assert!(
            reference.y > 100.0 && reference.y < 360.0,
            "modal height should stay compact instead of filling screen: {sizes:?}"
        );
        for size in &sizes[2..] {
            assert!(
                (size.x - reference.x).abs() < 0.1 && (size.y - reference.y).abs() < 0.1,
                "modal size should not flicker across frames: {sizes:?}"
            );
        }
    }

    #[test]
    fn format_countdown_remaining_handles_minutes_hours_and_expiry() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-27T15:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(
            format_countdown_remaining("2026-12-27T15:05:09Z", now),
            "05:09"
        );
        assert_eq!(
            format_countdown_remaining("2026-12-27T16:02:05Z", now),
            "1:02:05"
        );
        assert_eq!(
            format_countdown_remaining("2026-12-27T14:59:00Z", now),
            "00:00"
        );
    }

    #[test]
    fn beamer_viewport_schedules_live_countdown_repaints_independently() {
        let ctx = egui::Context::default();
        let target_iso = (chrono::Utc::now() + chrono::Duration::seconds(120)).to_rfc3339();
        let mut live = lyrics_core::live::LiveState::default();
        live.title = "Countdown Test".to_owned();
        live.lines = vec!["Line 1".to_owned()];
        live.stage_overlay = Some(StageOverlay::Countdown {
            target_iso,
            label: "Pause".to_owned(),
        });
        let shared = Arc::new(Mutex::new(BeamerViewportState {
            open: true,
            closed_by_user: false,
            fullscreen: false,
            payload: live.to_beamer_payload(),
            style: PresentationStyle::default(),
            hint_text: String::new(),
            library_root: None,
        }));

        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 450.0),
                )),
                ..Default::default()
            },
            |ui| {
                render_beamer_viewport_contents(ui, &shared);
            },
        );
        output.textures_delta.clear();

        let root_vp = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .expect("viewport output");
        assert!(
            root_vp.repaint_delay <= std::time::Duration::from_millis(600),
            "beamer countdown must keep scheduling periodic repaints: {:?}",
            root_vp.repaint_delay
        );
    }
}
