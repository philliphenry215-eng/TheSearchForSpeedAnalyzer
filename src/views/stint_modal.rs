use eframe::egui;
use egui_extras::{Column, TableBuilder};
use crate::{display_font, ui_size, with_alpha, WarRoomApp};
use crate::formatters::*;
use crate::models::*;
use crate::views::*;
use crate::discord_card;
use crate::stint_db;

pub(crate) fn render_tire_corner_card(
    ui: &mut egui::Ui,
    corner_title: &str,
    data: &TireCornerData,
    use_metric: bool,
    settings: &crate::settings::AppSettings,
) {
    let avg_wear = if data.has_wear() {
        (data.wear_l + data.wear_m + data.wear_r) / 3.0
    } else {
        0.0
    };

    let is_dark = settings.is_dark_theme();
    let white = settings.text_color();
    let muted = settings.text_muted();
    let primary = settings.primary_accent();

    let wear_color = if avg_wear >= 90.0 {
        settings.status_green()
    } else if avg_wear >= 80.0 {
        primary
    } else if avg_wear >= 70.0 {
        settings.status_amber()
    } else if avg_wear > 0.0 {
        settings.status_red()
    } else {
        muted
    };

    let press_str = if data.pressure > 0.1 {
        if use_metric {
            format!("{:.2} bar", data.pressure / 100.0)
        } else {
            format!("{:.1} psi", data.pressure * 0.145038)
        }
    } else {
        "— psi".to_string()
    };

    let is_left = corner_title.contains("LEFT") || corner_title.starts_with("LF") || corner_title.starts_with("LR");

    let zone_label = if is_left {
        "O·M·I"
    } else {
        "I·M·O"
    };

    let temp_str = if data.has_temps() {
        if use_metric {
            format!("{:.0}°\u{00A0}·\u{00A0}{:.0}°\u{00A0}·\u{00A0}{:.0}°C", data.temp_l, data.temp_m, data.temp_r)
        } else {
            format!("{:.0}°\u{00A0}·\u{00A0}{:.0}°\u{00A0}·\u{00A0}{:.0}°F", data.temp_l * 1.8 + 32.0, data.temp_m * 1.8 + 32.0, data.temp_r * 1.8 + 32.0)
        }
    } else {
        "—\u{00A0}·\u{00A0}—\u{00A0}·\u{00A0}—".to_string()
    };

    let wear_str = if data.has_wear() {
        format!("{:.0}%\u{00A0}·\u{00A0}{:.0}%\u{00A0}·\u{00A0}{:.0}%", data.wear_l, data.wear_m, data.wear_r)
    } else {
        "—%\u{00A0}·\u{00A0}—%\u{00A0}·\u{00A0}—%".to_string()
    };

    let card_border = if avg_wear > 0.0 {
        if is_dark {
            with_alpha(wear_color, 70)
        } else {
            with_alpha(wear_color, 140)
        }
    } else {
        settings.divider_color()
    };

    let card_fill = if is_dark {
        egui::Color32::from_rgb(25, 29, 38)
    } else {
        settings.card_elevated_color()
    };

    egui::Frame::none()
        .fill(card_fill)
        .stroke(egui::Stroke::new(1.0, card_border))
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(8.0, 7.0))
        .show(ui, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(2.0, 2.0);
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(corner_title).color(white).size(ui_size(12.5)).strong());
                if avg_wear > 0.0 {
                    ui.label(egui::RichText::new(format!("{:.0}%", avg_wear)).color(wear_color).size(ui_size(12.0)).strong());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(press_str).color(muted).size(ui_size(11.5)));
                });
            });
            ui.add_space(5.0);

            ui.label(egui::RichText::new(format!("TEMPS ({})", zone_label)).color(muted).size(ui_size(9.5)).extra_letter_spacing(0.4));
            let temp_resp = ui.add(
                egui::Button::new(egui::RichText::new(&temp_str).color(white).size(ui_size(12.0)).strong())
                    .fill(egui::Color32::TRANSPARENT)
                    .frame(false)
                    .wrap(false)
            );
            if temp_resp.clicked() && data.temp_m > 1.0 {
                let tsv = format_single_tire_temps_tsv(data, use_metric);
                ui.output_mut(|o| o.copied_text = tsv);
            }
            temp_resp.on_hover_text("Click to copy temperatures for Excel");

            ui.add_space(3.0);

            ui.label(egui::RichText::new(format!("WEAR ({})", zone_label)).color(muted).size(ui_size(9.5)).extra_letter_spacing(0.4));
            let wear_resp = ui.add(
                egui::Button::new(egui::RichText::new(&wear_str).color(wear_color).size(ui_size(12.0)).strong())
                    .fill(egui::Color32::TRANSPARENT)
                    .frame(false)
                    .wrap(false)
            );
            if wear_resp.clicked() && data.wear_m > 0.01 {
                let tsv = format_single_tire_wear_tsv(data);
                ui.output_mut(|o| o.copied_text = tsv);
            }
            wear_resp.on_hover_text("Click to copy wear for Excel");
        });
}

// ---------------------------------------------------------------------------
// Drag-to-zoom state shared by the single-stint and comparison lap charts.
// The zoom range is a visible lap-index window (inclusive, 0-based) stored in egui memory.
// ---------------------------------------------------------------------------

pub(crate) fn single_chart_zoom_id(stint: &StintData) -> egui::Id {
    egui::Id::new(("s4s_single_chart_zoom", stint.stint_number, stint.start_lap, stint.saved_id.clone()))
}

pub(crate) fn compare_chart_zoom_id<'a>(stints: impl Iterator<Item = &'a StintData>) -> egui::Id {
    let key: Vec<(i32, i32, String)> = stints
        .map(|s| (s.stint_number, s.start_lap, s.saved_id.clone()))
        .collect();
    egui::Id::new(("s4s_compare_chart_zoom", key))
}

/// Returns the active zoom window clamped to `n_laps`, or `None` when not zoomed.
pub(crate) fn chart_zoom_get(ctx: &egui::Context, id: egui::Id, n_laps: usize) -> Option<(usize, usize)> {
    if n_laps < 2 {
        return None;
    }
    let stored: Option<(usize, usize)> = ctx.data_mut(|d| d.get_temp::<Option<(usize, usize)>>(id)).flatten();
    stored.and_then(|(a, b)| {
        let b = b.min(n_laps - 1);
        if a < b { Some((a, b)) } else { None }
    })
}

fn chart_zoom_set(ctx: &egui::Context, id: egui::Id, zoom: Option<(usize, usize)>) {
    ctx.data_mut(|d| d.insert_temp(id, zoom));
}

/// Shows "Zoomed: Lx–Ly [Reset Zoom]" above a zoomed chart.
fn render_zoom_reset_row(ui: &mut egui::Ui, id: egui::Id, lo: usize, hi: usize, settings: &crate::settings::AppSettings) {
    let muted = settings.text_muted();
    let white = settings.text_color();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("Zoomed: L{} – L{}", lo + 1, hi + 1)).color(muted).size(ui_size(11.0)));
        if ui
            .add(egui::Button::new(egui::RichText::new("Reset Zoom").color(white).size(ui_size(11.0))).fill(settings.card_elevated_color()))
            .clicked()
        {
            chart_zoom_set(ui.ctx(), id, None);
        }
    });
    ui.add_space(2.0);
}

fn chart_x_to_lap_idx(x: f32, chart_rect: egui::Rect, lo: usize, hi: usize) -> usize {
    let n_vis = hi - lo + 1;
    if n_vis < 2 || chart_rect.width() <= 0.0 {
        return lo;
    }
    let frac = ((x - chart_rect.min.x) / chart_rect.width()).clamp(0.0, 1.0);
    lo + (frac * (n_vis - 1) as f32).round() as usize
}

/// Draws the drag selection box and commits the zoom range when the drag is released.
fn handle_chart_drag_zoom(
    ui: &egui::Ui,
    response: &egui::Response,
    painter: &egui::Painter,
    chart_rect: egui::Rect,
    lo: usize,
    hi: usize,
    zoom_id: egui::Id,
    color: egui::Color32,
) {
    let drag_state_id = zoom_id.with("active_drag_x");

    if response.double_clicked() || response.clicked_by(egui::PointerButton::Secondary) {
        ui.ctx().data_mut(|d| d.remove::<(f32, f32)>(drag_state_id));
        chart_zoom_set(ui.ctx(), zoom_id, None);
        ui.ctx().request_repaint();
        return;
    }

    let primary_down = ui.ctx().input(|i| i.pointer.primary_down());
    let origin = ui.ctx().input(|i| i.pointer.press_origin());
    let latest = ui
        .ctx()
        .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()));
    let stored_drag = ui.ctx().data_mut(|d| d.get_temp::<(f32, f32)>(drag_state_id));

    if primary_down {
        let active_pair = if let Some((start_x, prev_x)) = stored_drag {
            let cur_x = latest.map(|p| p.x).unwrap_or(prev_x);
            Some((start_x, cur_x))
        } else if response.dragged()
            || response.is_pointer_button_down_on()
            || origin.map_or(false, |o| response.rect.contains(o))
        {
            let start_pos = origin.or(latest);
            let cur_pos = latest.or(origin);
            if let (Some(o), Some(c)) = (start_pos, cur_pos) {
                Some((o.x, c.x))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((start_x, cur_x)) = active_pair {
            ui.ctx()
                .data_mut(|d| d.insert_temp(drag_state_id, (start_x, cur_x)));
            if (cur_x - start_x).abs() >= 3.0 {
                let x0 = start_x.clamp(chart_rect.min.x, chart_rect.max.x);
                let x1 = cur_x.clamp(chart_rect.min.x, chart_rect.max.x);
                let sel = egui::Rect::from_min_max(
                    egui::pos2(x0.min(x1), chart_rect.min.y),
                    egui::pos2(x0.max(x1), chart_rect.max.y),
                );
                painter.rect_filled(
                    sel,
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40),
                );
                painter.rect_stroke(sel, 2.0, egui::Stroke::new(1.0, color));
            }
        }
    }

    if (!primary_down || response.drag_stopped()) && stored_drag.is_some() {
        let (start_x, last_x) = stored_drag.unwrap();
        ui.ctx().data_mut(|d| d.remove::<(f32, f32)>(drag_state_id));
        let end_x = latest.map(|p| p.x).unwrap_or(last_x);
        let drag_dx = (end_x - start_x).abs();
        if drag_dx >= 4.0 && hi > lo {
            let a = chart_x_to_lap_idx(start_x, chart_rect, lo, hi);
            let b = chart_x_to_lap_idx(end_x, chart_rect, lo, hi);
            let (mut new_lo, mut new_hi) = (a.min(b), a.max(b));
            if new_hi == new_lo && drag_dx >= 12.0 {
                if end_x >= start_x {
                    if new_hi < hi {
                        new_hi += 1;
                    } else if new_lo > lo {
                        new_lo -= 1;
                    }
                } else if new_lo > lo {
                    new_lo -= 1;
                } else if new_hi < hi {
                    new_hi += 1;
                }
            }
            if new_hi > new_lo {
                chart_zoom_set(ui.ctx(), zoom_id, Some((new_lo, new_hi)));
                ui.ctx().request_repaint();
            }
        }
    }
}

fn x_label_interval(n_vis: usize) -> usize {
    if n_vis <= 15 { 1 } else if n_vis <= 35 { 2 } else if n_vis <= 70 { 5 } else { 10 }
}

pub(crate) fn render_stint_lap_chart(
    ui: &mut egui::Ui,
    stint: &StintData,
    height: f32,
    settings: &crate::settings::AppSettings,
) {
    let is_dark = settings.is_dark_theme();
    let muted = settings.text_muted();
    let white = settings.text_color();
    let primary = settings.primary_accent();
    let chart_bg = if is_dark { egui::Color32::from_rgb(14, 17, 23) } else { settings.panel_color() };
    let chart_border = if is_dark { egui::Color32::from_rgba_unmultiplied(255, 255, 255, 12) } else { settings.divider_color() };
    let grid_line_col = if is_dark { egui::Color32::from_rgb(28, 33, 44) } else { egui::Color32::from_rgb(226, 232, 240) };
    let tooltip_bg = if is_dark { egui::Color32::from_rgb(25, 29, 38) } else { settings.panel_color() };
    let tooltip_stroke = if is_dark { primary } else { settings.divider_color() };
    let green_col = settings.status_green();

    let valid_laps = stint.valid_laps();
    if valid_laps.is_empty() {
        ui.label(egui::RichText::new("No completed green laps recorded yet for this stint.").color(muted));
        return;
    }

    let n_all = valid_laps.len();
    let zoom_id = single_chart_zoom_id(stint);
    let zoom = chart_zoom_get(ui.ctx(), zoom_id, n_all);
    let (lo, hi) = zoom.unwrap_or((0, n_all - 1));
    if zoom.is_some() {
        render_zoom_reset_row(ui, zoom_id, lo, hi, settings);
    }

    // Overall best lap (kept highlighted even when zoomed); Y-axis fits only the visible laps.
    let min_t = valid_laps.iter().cloned().fold(f32::INFINITY, f32::min);
    let visible = &valid_laps[lo..=hi];
    let vis_min = visible.iter().cloned().fold(f32::INFINITY, f32::min);
    let vis_max = visible.iter().cloned().fold(f32::NEG_INFINITY, f32::max);

    let margin = (vis_max - vis_min).max(0.300) * 0.20;
    let y_min = (vis_min - margin).max(0.0);
    let y_max = vis_max + margin;
    let y_range = (y_max - y_min).max(0.001);

    let scaled_h = height + settings.font_size_offset * 5.0;
    let (response, painter) = ui
        .push_id(zoom_id.with("chart_canvas"), |ui| {
            ui.allocate_painter(egui::vec2(ui.available_width(), scaled_h), egui::Sense::click_and_drag())
        })
        .inner;
    let rect = response.rect;

    // Background & Soft Rounding
    painter.rect_filled(rect, 10.0, chart_bg);
    painter.rect_stroke(rect, 10.0, egui::Stroke::new(1.0, chart_border));

    let left_pad = 58.0 * settings.ui_col_scale();
    let right_pad = 20.0;
    let top_pad = 20.0 + settings.font_size_offset * 1.0;
    let bottom_pad = 26.0 + settings.font_size_offset * 1.5;

    let chart_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + left_pad, rect.min.y + top_pad),
        egui::pos2(rect.max.x - right_pad, rect.max.y - bottom_pad),
    );

    // Draw horizontal grid lines (Y-axis)
    let num_y_ticks = 4;
    for i in 0..=num_y_ticks {
        let frac = i as f32 / num_y_ticks as f32;
        let y_val = y_min + frac * y_range;
        let y_pos = chart_rect.max.y - frac * chart_rect.height();

        painter.line_segment(
            [egui::pos2(chart_rect.min.x, y_pos), egui::pos2(chart_rect.max.x, y_pos)],
            egui::Stroke::new(1.0, grid_line_col),
        );

        painter.text(
            egui::pos2(rect.min.x + 10.0, y_pos),
            egui::Align2::LEFT_CENTER,
            format_time(y_val),
            egui::FontId::proportional(ui_size(11.0)),
            muted,
        );
    }

    // Map visible lap points to screen coordinates
    let n_vis = hi - lo + 1;
    let x_step = if n_vis > 1 { chart_rect.width() / (n_vis - 1) as f32 } else { 0.0 };
    let label_interval = x_label_interval(n_vis);

    let mut points: Vec<(usize, egui::Pos2)> = Vec::new();
    for idx in lo..=hi {
        let t = valid_laps[idx];
        let rel = idx - lo;
        let x = if n_vis > 1 { chart_rect.min.x + rel as f32 * x_step } else { chart_rect.center().x };
        let y = chart_rect.max.y - ((t - y_min) / y_range) * chart_rect.height();
        points.push((idx, egui::pos2(x, y)));

        let lap_num = idx + 1;
        if n_vis <= 15 || rel == 0 || idx == hi || lap_num % label_interval == 0 {
            painter.text(
                egui::pos2(x, chart_rect.max.y + 12.0 + settings.font_size_offset * 0.6),
                egui::Align2::CENTER_CENTER,
                format!("L{}", lap_num),
                egui::FontId::proportional(ui_size(10.0)),
                muted,
            );
        }
    }

    // Draw Lap Trend Line
    for w in points.windows(2) {
        painter.line_segment([w[0].1, w[1].1], egui::Stroke::new(2.2, primary));
    }

    // Draw Data Points & Fast Lap Highlight
    let mouse_pos = response.hover_pos();
    let mut hovered_lap: Option<(usize, f32, egui::Pos2)> = None;

    for &(idx, pt) in points.iter() {
        let t = valid_laps[idx];
        let is_fast = (t - min_t).abs() < 0.0001;

        if is_fast {
            painter.circle_filled(pt, 5.5, green_col);
            painter.circle_stroke(pt, 5.5, egui::Stroke::new(1.5, white));
        } else {
            painter.circle_filled(pt, 3.5, primary);
            painter.circle_stroke(pt, 3.5, egui::Stroke::new(1.0, if is_dark { egui::Color32::BLACK } else { egui::Color32::WHITE }));
        }

        if let Some(mp) = mouse_pos {
            if (mp - pt).length() < 16.0 {
                hovered_lap = Some((idx + 1, t, pt));
            }
        }
    }

    // Hover Tooltip (suppressed while dragging a zoom selection)
    if !response.dragged() {
        if let Some((lap_num, lap_time, pt)) = hovered_lap {
            painter.circle_filled(pt, 7.0, white);
            let delta = lap_time - min_t;
            let tooltip_text = if delta <= 0.001 {
                format!("Lap {}: {} (Best)", lap_num, format_time(lap_time))
            } else {
                format!("Lap {}: {} (+{:.3}s)", lap_num, format_time(lap_time), delta)
            };

            let tooltip_pos = egui::pos2(pt.x, pt.y - 18.0);
            let galley = painter.layout_no_wrap(tooltip_text, egui::FontId::proportional(ui_size(12.0)), white);
            let bg_rect = egui::Rect::from_center_size(tooltip_pos, galley.size() + egui::vec2(14.0, 8.0));
            painter.rect_filled(bg_rect, 6.0, tooltip_bg);
            painter.rect_stroke(bg_rect, 6.0, egui::Stroke::new(1.0, tooltip_stroke));
            painter.galley(bg_rect.min + egui::vec2(7.0, 4.0), galley, white);
        }
    }

    handle_chart_drag_zoom(ui, &response, &painter, chart_rect, lo, hi, zoom_id, primary);
    response.on_hover_cursor(egui::CursorIcon::Crosshair);
}

pub(crate) fn render_multi_stint_lap_chart(
    ui: &mut egui::Ui,
    stints: &[(&StintData, String, egui::Color32)],
    height: f32,
    settings: &crate::settings::AppSettings,
) {
    let is_dark = settings.is_dark_theme();
    let muted = settings.text_muted();
    let white = settings.text_color();
    let primary = settings.primary_accent();
    let chart_bg = if is_dark { egui::Color32::from_rgb(14, 17, 23) } else { settings.panel_color() };
    let chart_border = if is_dark { egui::Color32::from_rgba_unmultiplied(255, 255, 255, 12) } else { settings.divider_color() };
    let grid_line_col = if is_dark { egui::Color32::from_rgb(28, 33, 44) } else { egui::Color32::from_rgb(226, 232, 240) };
    let tooltip_bg = if is_dark { egui::Color32::from_rgb(20, 24, 32) } else { settings.panel_color() };
    let tooltip_stroke = if is_dark { egui::Color32::from_rgb(60, 70, 90) } else { settings.divider_color() };

    let mut all_valid: Vec<Vec<f32>> = Vec::new();
    let mut max_laps = 0;

    for (st, _, _) in stints {
        let valid = st.valid_laps();
        max_laps = max_laps.max(valid.len());
        all_valid.push(valid);
    }

    if max_laps == 0 {
        ui.label(egui::RichText::new("No completed green laps recorded yet for the selected stints.").color(muted));
        return;
    }

    let zoom_id = compare_chart_zoom_id(stints.iter().map(|(s, _, _)| *s));
    let zoom = chart_zoom_get(ui.ctx(), zoom_id, max_laps);
    let (lo, hi) = zoom.unwrap_or((0, max_laps - 1));
    if zoom.is_some() {
        render_zoom_reset_row(ui, zoom_id, lo, hi, settings);
    }

    // Y-axis fits only the visible laps across all stints
    let mut vis_min = f32::INFINITY;
    let mut vis_max = f32::NEG_INFINITY;
    for valid in &all_valid {
        for idx in lo..=hi {
            if let Some(&t) = valid.get(idx) {
                vis_min = vis_min.min(t);
                vis_max = vis_max.max(t);
            }
        }
    }
    if vis_min.is_infinite() {
        ui.label(egui::RichText::new("No laps in the zoomed range. Click Reset Zoom.").color(muted));
        return;
    }

    let margin = (vis_max - vis_min).max(0.300) * 0.20;
    let y_min = (vis_min - margin).max(0.0);
    let y_max = vis_max + margin;
    let y_range = (y_max - y_min).max(0.001);

    let scaled_h = height + settings.font_size_offset * 5.0;
    let (response, painter) = ui
        .push_id(zoom_id.with("chart_canvas"), |ui| {
            ui.allocate_painter(egui::vec2(ui.available_width(), scaled_h), egui::Sense::click_and_drag())
        })
        .inner;
    let rect = response.rect;

    // Background & Soft Rounding
    painter.rect_filled(rect, 10.0, chart_bg);
    painter.rect_stroke(rect, 10.0, egui::Stroke::new(1.0, chart_border));

    let left_pad = 58.0 * settings.ui_col_scale();
    let right_pad = 20.0;
    let top_pad = 28.0 + settings.font_size_offset * 1.5; // Space for legend
    let bottom_pad = 26.0 + settings.font_size_offset * 1.5;

    let chart_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + left_pad, rect.min.y + top_pad),
        egui::pos2(rect.max.x - right_pad, rect.max.y - bottom_pad),
    );

    // Draw horizontal grid lines (Y-axis)
    let num_y_ticks = 4;
    for i in 0..=num_y_ticks {
        let frac = i as f32 / num_y_ticks as f32;
        let y_val = y_min + frac * y_range;
        let y_pos = chart_rect.max.y - frac * chart_rect.height();

        painter.line_segment(
            [egui::pos2(chart_rect.min.x, y_pos), egui::pos2(chart_rect.max.x, y_pos)],
            egui::Stroke::new(1.0, grid_line_col),
        );

        painter.text(
            egui::pos2(rect.min.x + 10.0, y_pos),
            egui::Align2::LEFT_CENTER,
            format_time(y_val),
            egui::FontId::proportional(ui_size(11.0)),
            muted,
        );
    }

    // Legend inside chart at top
    let mut legend_x = chart_rect.min.x;
    let legend_y = rect.min.y + 12.0 + settings.font_size_offset * 0.5;
    for (_, label, col) in stints {
        painter.circle_filled(egui::pos2(legend_x + 5.0, legend_y), 4.5, *col);
        let text_pos = egui::pos2(legend_x + 14.0, legend_y);
        let galley = painter.layout_no_wrap(label.clone(), egui::FontId::proportional(ui_size(11.0)), white);
        let text_w = galley.size().x;
        painter.galley(egui::pos2(text_pos.x, text_pos.y - galley.size().y * 0.5), galley, white);
        legend_x += text_w + 24.0;
    }

    // X-step over the visible lap window
    let n_vis = hi - lo + 1;
    let x_step = if n_vis > 1 { chart_rect.width() / (n_vis - 1) as f32 } else { 0.0 };

    // Draw X-axis tick labels
    let label_interval = x_label_interval(n_vis);
    for lap_idx in lo..=hi {
        let lap_num = lap_idx + 1;
        if lap_idx == lo || lap_idx == hi || lap_num % label_interval == 0 {
            let x = if n_vis > 1 { chart_rect.min.x + (lap_idx - lo) as f32 * x_step } else { chart_rect.center().x };
            painter.text(
                egui::pos2(x, chart_rect.max.y + 12.0 + settings.font_size_offset * 0.6),
                egui::Align2::CENTER_CENTER,
                format!("L{}", lap_num),
                egui::FontId::proportional(ui_size(10.0)),
                muted,
            );
        }
    }

    // Calculate and draw points and lines for each stint (visible window only).
    // stint_points[s][k] corresponds to absolute lap index lo + k.
    let mut stint_points: Vec<Vec<egui::Pos2>> = Vec::new();
    for (s_idx, valid) in all_valid.iter().enumerate() {
        let mut pts = Vec::new();
        let col = stints[s_idx].2;
        let stint_best = valid.iter().cloned().fold(f32::INFINITY, f32::min);

        for lap_idx in lo..=hi {
            let Some(&t) = valid.get(lap_idx) else { break };
            let x = if n_vis > 1 { chart_rect.min.x + (lap_idx - lo) as f32 * x_step } else { chart_rect.center().x };
            let y = chart_rect.max.y - ((t - y_min) / y_range) * chart_rect.height();
            pts.push(egui::pos2(x, y));
        }

        // Draw trend line
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], egui::Stroke::new(2.0, col));
        }

        // Draw dots
        for (k, &pt) in pts.iter().enumerate() {
            let t = valid[lo + k];
            let is_stint_best = (t - stint_best).abs() < 0.0001;
            if is_stint_best {
                painter.circle_filled(pt, 5.0, col);
                painter.circle_stroke(pt, 5.0, egui::Stroke::new(1.5, white));
            } else {
                painter.circle_filled(pt, 3.0, col);
                painter.circle_stroke(pt, 3.0, egui::Stroke::new(0.8, if is_dark { egui::Color32::BLACK } else { egui::Color32::WHITE }));
            }
        }

        stint_points.push(pts);
    }

    // Interactive Hover on Chart (suppressed while dragging a zoom selection)
    if !response.dragged() {
        if let Some(mouse_pos) = response.hover_pos() {
            if chart_rect.contains(mouse_pos) {
                let rel_x = (mouse_pos.x - chart_rect.min.x).clamp(0.0, chart_rect.width());
                let nearest_rel = if n_vis > 1 {
                    ((rel_x / x_step).round() as usize).min(n_vis - 1)
                } else {
                    0
                };
                let nearest_lap_idx = lo + nearest_rel;
                let nearest_x = if n_vis > 1 { chart_rect.min.x + nearest_rel as f32 * x_step } else { chart_rect.center().x };

                // Draw vertical cursor line
                painter.line_segment(
                    [egui::pos2(nearest_x, chart_rect.min.y), egui::pos2(nearest_x, chart_rect.max.y)],
                    egui::Stroke::new(1.0, if is_dark { egui::Color32::from_rgba_unmultiplied(255, 255, 255, 60) } else { egui::Color32::from_rgba_unmultiplied(0, 0, 0, 80) }),
                );

                // Find best time on this lap among active stints
                let mut best_lap_on_this = f32::INFINITY;
                for valid in &all_valid {
                    if nearest_lap_idx < valid.len() {
                        best_lap_on_this = best_lap_on_this.min(valid[nearest_lap_idx]);
                    }
                }

                let mut tooltip_lines = Vec::new();
                tooltip_lines.push(format!("——— Lap {} ———", nearest_lap_idx + 1));

                for (s_idx, valid) in all_valid.iter().enumerate() {
                    if nearest_lap_idx < valid.len() {
                        let pt = stint_points[s_idx][nearest_rel];
                        let col = stints[s_idx].2;
                        painter.circle_filled(pt, 6.0, col);
                        painter.circle_stroke(pt, 6.0, egui::Stroke::new(2.0, white));

                        let t = valid[nearest_lap_idx];
                        let delta = t - best_lap_on_this;
                        let line = if delta <= 0.0001 {
                            format!("{}: {} (Fastest)", stints[s_idx].1, format_time(t))
                        } else {
                            format!("{}: {} (+{:.3}s)", stints[s_idx].1, format_time(t), delta)
                        };
                        tooltip_lines.push(line);
                    }
                }

                let tooltip_text = tooltip_lines.join("\n");
                let tooltip_anchor = egui::pos2(nearest_x, chart_rect.min.y + 20.0);
                let galley = painter.layout_no_wrap(tooltip_text, egui::FontId::proportional(ui_size(11.5)), white);

                let mut tooltip_pos = tooltip_anchor;
                if tooltip_pos.x + galley.size().x + 20.0 > rect.max.x {
                    tooltip_pos.x -= galley.size().x + 20.0;
                } else {
                    tooltip_pos.x += 12.0;
                }

                let bg_rect = egui::Rect::from_min_size(tooltip_pos, galley.size() + egui::vec2(16.0, 10.0));
                painter.rect_filled(bg_rect, 6.0, tooltip_bg);
                painter.rect_stroke(bg_rect, 6.0, egui::Stroke::new(1.0, tooltip_stroke));
                painter.galley(bg_rect.min + egui::vec2(8.0, 5.0), galley, white);
            }
        }
    }

    handle_chart_drag_zoom(ui, &response, &painter, chart_rect, lo, hi, zoom_id, primary);
    response.on_hover_cursor(egui::CursorIcon::Crosshair);
}

impl WarRoomApp {
    /// Applies a newly saved/renamed `.sto` setup file to the specified stint, the driver,
    /// the live session state, and the Saved Stints database so the UI updates immediately.
    pub(crate) fn apply_saved_stint_setup(
        &mut self,
        target_car_idx: usize,
        stint_number: i32,
        saved_path: &std::path::Path,
    ) -> String {
        let saved_path_str = saved_path.to_string_lossy().to_string();
        let cleaned = clean_setup_name(&saved_path_str);
        let new_setup_name = if cleaned.is_empty() {
            "setup".to_string()
        } else {
            cleaned
        };

        let mut saved_id_to_update = String::new();
        let mut maybe_built_record: Option<stint_db::SavedStintRecord> = None;

        if let Ok(mut state_guard) = self.state.lock() {
            let is_player_car = target_car_idx == state_guard.player_car_idx;
            if is_player_car {
                state_guard.player_setup_name = new_setup_name.clone();
                state_guard.player_raw_setup_path = saved_path_str.clone();
            }

            if let Some(drv) = state_guard.drivers.get_mut(&target_car_idx) {
                let last_stint_num = drv.stints.last().map(|s| s.stint_number);
                if is_player_car || last_stint_num == Some(stint_number) {
                    drv.setup_name = new_setup_name.clone();
                    drv.raw_setup_path = saved_path_str.clone();
                }
                if let Some(st) = drv.stints.iter_mut().find(|st| st.stint_number == stint_number) {
                    st.setup_name = new_setup_name.clone();
                    st.raw_setup_path = saved_path_str.clone();
                    saved_id_to_update = st.saved_id.clone();
                }
            }

            if let Some(drv) = state_guard.drivers.get(&target_car_idx) {
                if let Some(st) = drv.stints.iter().find(|st| st.stint_number == stint_number) {
                    if is_player_car && !st.is_imported && st.laps_completed > 0 {
                        maybe_built_record = Some(stint_db::build_record_from_state(
                            &state_guard,
                            target_car_idx,
                            st,
                        ));
                    }
                }
            }
        }

        let mut updated_existing_db = false;
        if !saved_id_to_update.is_empty() {
            let mut cloned_for_file = None;
            if let Some(rec) = self
                .stint_db
                .records
                .iter_mut()
                .find(|r| r.id == saved_id_to_update)
            {
                rec.setup_name = new_setup_name.clone();
                rec.stint.setup_name = new_setup_name.clone();
                rec.stint.raw_setup_path = saved_path_str.clone();
                cloned_for_file = Some(rec.clone());
                updated_existing_db = true;
            }
            if let Some(rec_copy) = cloned_for_file {
                self.stint_db.mark_dirty();
                let _ = self.stint_db.write_individual_stint_file(&rec_copy);
                self.stint_db.save();
            }
        }

        if !updated_existing_db {
            if let Some(mut built) = maybe_built_record {
                built.setup_name = new_setup_name.clone();
                built.stint.setup_name = new_setup_name.clone();
                built.stint.raw_setup_path = saved_path_str;
                let id = built.id.clone();
                self.stint_db.upsert_stint(built);
                if let Ok(mut state_guard) = self.state.lock() {
                    if let Some(drv) = state_guard.drivers.get_mut(&target_car_idx) {
                        if let Some(st) = drv.stints.iter_mut().find(|st| st.stint_number == stint_number) {
                            if st.saved_id.is_empty() {
                                st.saved_id = id;
                            }
                        }
                    }
                }
            }
        }

        new_setup_name
    }

    pub fn sanitize_compare_slots(&mut self, s: &WarRoomState) {
        self.stint_compare_slots.retain(|slot| {
            if let Some(drv) = s.drivers.get(&slot.car_idx) {
                drv.stints.iter().any(|st| st.stint_number == slot.stint_number)
            } else {
                false
            }
        });
        if self.stint_compare_slots.len() > 3 {
            self.stint_compare_slots.truncate(3);
        }
    }

    pub fn ensure_compare_slots_populated(&mut self, s: &WarRoomState) {
        self.sanitize_compare_slots(s);

        let target_car = self.selected_driver_car_idx.unwrap_or(s.player_car_idx);

        // 1. If slots is empty, pick target driver's selected/latest stint, or first available driver with stints
        if self.stint_compare_slots.is_empty() {
            if let Some(drv) = s.drivers.get(&target_car) {
                let sel_num = self.selected_stint_num;
                if let Some(st) = sel_num.and_then(|num| drv.stints.iter().find(|st| st.stint_number == num)).or_else(|| drv.stints.last()) {
                    self.stint_compare_slots.push(StintCompareSlot { car_idx: target_car, stint_number: st.stint_number });
                }
            }
            if self.stint_compare_slots.is_empty() {
                if let Some((&car_idx, drv)) = s.drivers.iter().find(|(_, d)| !d.stints.is_empty()) {
                    if let Some(st) = drv.stints.last() {
                        self.stint_compare_slots.push(StintCompareSlot { car_idx, stint_number: st.stint_number });
                    }
                }
            }
        }

        // 2. If slots < 2, try to find another stint from the same driver first
        if self.stint_compare_slots.len() < 2 {
            if let Some(first_slot) = self.stint_compare_slots.first() {
                let car = first_slot.car_idx;
                if let Some(drv) = s.drivers.get(&car) {
                    if let Some(other_st) = drv.stints.iter().rev().find(|st| !self.stint_compare_slots.iter().any(|slot| slot.car_idx == car && slot.stint_number == st.stint_number)) {
                        self.stint_compare_slots.push(StintCompareSlot { car_idx: car, stint_number: other_st.stint_number });
                    }
                }
            }
        }

        // 3. If still < 2, fallback to any other driver with stints
        if self.stint_compare_slots.len() < 2 {
            for (&car_idx, drv) in &s.drivers {
                if !self.stint_compare_slots.iter().any(|slot| slot.car_idx == car_idx) && !drv.stints.is_empty() {
                    if let Some(st) = drv.stints.last() {
                        self.stint_compare_slots.push(StintCompareSlot { car_idx, stint_number: st.stint_number });
                        if self.stint_compare_slots.len() >= 2 {
                            break;
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn render_stint_comparison_content(&mut self, ui: &mut egui::Ui, s: &WarRoomState) {
        let primary = self.settings.primary_accent();
        let secondary = self.settings.secondary_accent();
        let white = self.settings.text_color();
        let muted = self.settings.text_muted();
        let elevated = self.settings.card_elevated_color();
        let green = self.settings.status_green();
        let amber = self.settings.status_amber();
        let is_metric = self.settings.use_metric;
        let fuel_conv = if is_metric { 1.0 } else { 0.264172 };
        let fuel_unit_str = if is_metric { "L" } else { "gal" };

        self.sanitize_compare_slots(s);

        if self.stint_compare_slots.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(30.0);
                ui.label(egui::RichText::new("No stints recorded yet in this session.").color(muted).size(ui_size(15.0)));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Complete laps on track (or re-import a saved stint from your database) to compare stints side by side.").color(muted).size(ui_size(12.5)));
                ui.add_space(12.0);
                if ui.add(
                    egui::Button::new(egui::RichText::new("📂 Open Saved Stints / Re-Import").color(egui::Color32::BLACK).size(ui_size(12.5)).strong())
                        .fill(primary)
                        .rounding(egui::Rounding::same(6.0))
                ).clicked() {
                    self.show_stint_db_modal = true;
                }
            });
            return;
        }

        struct ResolvedCompareEntry<'a> {
            #[allow(dead_code)]
            slot_idx: usize,
            car_idx: usize,
            stint_num: i32,
            driver_name: &'a str,
            car_num: &'a str,
            setup_name: &'a str,
            is_player: bool,
            stint: &'a StintData,
            color: egui::Color32,
            slot_label: &'static str,
        }

        let is_dark = self.settings.is_dark_theme();
        let slot_colors = if is_dark {
            [
                egui::Color32::from_rgb(0, 210, 255),  // Slot 0: Cyan
                egui::Color32::from_rgb(255, 175, 40), // Slot 1: Amber
                egui::Color32::from_rgb(220, 95, 255), // Slot 2: Purple
            ]
        } else {
            [
                egui::Color32::from_rgb(20, 105, 220),  // Slot 0: Deep Royal Blue
                egui::Color32::from_rgb(205, 110, 10),  // Slot 1: Deep Amber
                egui::Color32::from_rgb(140, 45, 210),  // Slot 2: Deep Violet
            ]
        };
        let slot_labels = ["STINT A", "STINT B", "STINT C"];

        let mut resolved: Vec<ResolvedCompareEntry> = Vec::new();
        for (idx, slot) in self.stint_compare_slots.iter().enumerate() {
            if let Some(drv) = s.drivers.get(&slot.car_idx) {
                if let Some(stint) = drv.stints.iter().find(|st| st.stint_number == slot.stint_number) {
                    let is_player = slot.car_idx == s.player_car_idx || stint.is_imported;
                    let setup_display = if is_player {
                        if !stint.setup_name.is_empty() && stint.setup_name != "—" && stint.setup_name != "Baseline" {
                            &stint.setup_name
                        } else if !drv.setup_name.is_empty() && drv.setup_name != "—" && drv.setup_name != "Baseline" {
                            &drv.setup_name
                        } else if !s.player_setup_name.is_empty() && s.player_setup_name != "Baseline" {
                            &s.player_setup_name
                        } else {
                            "Baseline"
                        }
                    } else {
                        "— (Hidden by iRacing sim)"
                    };

                    resolved.push(ResolvedCompareEntry {
                        slot_idx: idx,
                        car_idx: slot.car_idx,
                        stint_num: slot.stint_number,
                        driver_name: &drv.driver_name,
                        car_num: &drv.car_num,
                        setup_name: setup_display,
                        is_player,
                        stint,
                        color: slot_colors[idx % slot_colors.len()],
                        slot_label: slot_labels[idx % slot_labels.len()],
                    });
                }
            }
        }

        if resolved.is_empty() {
            ui.label(egui::RichText::new("No valid stints found for comparison.").color(muted));
            return;
        }

        let mut available_drivers: Vec<(usize, String, String, bool)> = Vec::new();
        for (&car_idx, drv) in &s.drivers {
            if !drv.stints.is_empty() {
                let is_player = car_idx == s.player_car_idx;
                let label = if is_player {
                    format!("★ #{} You ({})", drv.car_num, drv.driver_name)
                } else {
                    format!("#{} {}", drv.car_num, drv.driver_name)
                };
                available_drivers.push((car_idx, drv.car_num.clone(), label, is_player));
            }
        }
        available_drivers.sort_by(|a, b| {
            if a.3 != b.3 {
                b.3.cmp(&a.3)
            } else {
                a.1.cmp(&b.1)
            }
        });

        let mut remove_slot_idx: Option<usize> = None;
        let mut add_third_stint = false;
        let mut new_driver_for_slot: Option<(usize, usize)> = None;
        let mut new_stint_for_slot: Option<(usize, i32)> = None;
        let mut updated_notes: Option<(usize, i32, String)> = None;
        let mut updated_setup_for_slot: Option<(usize, i32, std::path::PathBuf)> = None;
        let col_scale = self.settings.ui_col_scale();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Action & Export Bar (responsive: wraps onto second row if narrow or large font)
            let render_compare_export_btns = |ui: &mut egui::Ui,
                                              this: &mut WarRoomApp,
                                              add_third_stint: &mut bool| {
                if ui.add(
                    egui::Button::new(egui::RichText::new("📂 Load Saved Stint").color(white).size(ui_size(11.5)))
                        .fill(elevated)
                ).on_hover_text("Re-import a saved stint from your database or paste a shared stint to compare").clicked() {
                    this.show_stint_db_modal = true;
                }

                if resolved.len() < 3 {
                    if ui.add(egui::Button::new(egui::RichText::new("➕ Add Stint").color(white).size(ui_size(11.5))).fill(elevated)).on_hover_text("Add another stint to comparison (up to 3)").clicked() {
                        *add_third_stint = true;
                    }
                }

                if ui.add(egui::Button::new(egui::RichText::new("Copy Comparison Table (TSV)").color(white).size(ui_size(11.5))).fill(elevated)).clicked() {
                    let export_info: Vec<(&StintData, &str, &str, &str, &str, bool)> = resolved.iter().map(|e| {
                        (e.stint, e.slot_label, e.driver_name, e.car_num, e.setup_name, e.is_player)
                    }).collect();
                    let tsv = format_stints_comparison_tsv(&export_info, &this.settings.active_avg_buckets, is_metric);
                    ui.output_mut(|o| o.copied_text = tsv);
                    this.toast_message = Some(("Copied Stint Comparison spreadsheet for Excel".to_string(), std::time::Instant::now()));
                }

                if ui.add(
                    egui::Button::new(egui::RichText::new("📸 Copy Discord Image").color(egui::Color32::BLACK).size(ui_size(11.5)).strong())
                        .fill(primary)
                ).on_hover_text("Generate a Stint Comparison graphic card and copy to clipboard for pasting (Ctrl+V) into Discord").clicked() {
                    let card_entries: Vec<discord_card::DiscordStintEntry> = resolved.iter().map(|e| {
                        discord_card::DiscordStintEntry {
                            slot_label: Some(e.slot_label),
                            driver_name: e.driver_name,
                            car_num: e.car_num,
                            setup_name: e.setup_name,
                            is_player: e.is_player,
                            stint: e.stint,
                            accent_rgb: [e.color.r(), e.color.g(), e.color.b()],
                        }
                    }).collect();
                    match discord_card::render_discord_stint_card(&card_entries, s, &this.settings)
                        .and_then(|img| discord_card::copy_rgba_image_to_clipboard(&img))
                    {
                        Ok(()) => {
                            this.toast_message = Some(("📸 Copied Stint Comparison image — press Ctrl+V in Discord!".to_string(), std::time::Instant::now()));
                        }
                        Err(err) => {
                            this.toast_message = Some((format!("⚠ Image copy failed: {}", err), std::time::Instant::now()));
                        }
                    }
                }
            };

            if ui.available_width() >= 900.0 * col_scale {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("COMPARE UP TO 3 STINTS SIDE-BY-SIDE").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        render_compare_export_btns(ui, self, &mut add_third_stint);
                    });
                });
            } else {
                ui.label(egui::RichText::new("COMPARE UP TO 3 STINTS SIDE-BY-SIDE").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    render_compare_export_btns(ui, self, &mut add_third_stint);
                });
            }

            ui.add_space(6.0);

            // 1. Stint Slot Selector Cards (3 Columns)
            ui.columns(3, |cols| {
                for c_idx in 0..3 {
                    if c_idx < resolved.len() {
                        let entry = &resolved[c_idx];
                        cols[c_idx].vertical(|ui| {
                            egui::Frame::none()
                                .fill(elevated)
                                .stroke(egui::Stroke::new(1.5, entry.color))
                                .rounding(egui::Rounding::same(8.0))
                                .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("●").color(entry.color).size(ui_size(13.0)));
                                        ui.label(egui::RichText::new(entry.slot_label).color(entry.color).strong().size(ui_size(12.5)));
                                        if entry.stint.is_imported {
                                            egui::Frame::none()
                                                .fill(with_alpha(secondary, 42))
                                                .rounding(egui::Rounding::same(4.0))
                                                .inner_margin(egui::Margin::symmetric(4.0, 1.0))
                                                .show(ui, |ui| {
                                                    ui.label(egui::RichText::new("Imported").color(secondary).strong().size(ui_size(10.0)));
                                                });
                                        } else if entry.is_player {
                                            egui::Frame::none()
                                                .fill(with_alpha(primary, 34))
                                                .rounding(egui::Rounding::same(4.0))
                                                .inner_margin(egui::Margin::symmetric(4.0, 1.0))
                                                .show(ui, |ui| {
                                                    ui.label(egui::RichText::new("You").color(primary).strong().size(ui_size(10.0)));
                                                });
                                        }
                                        if resolved.len() > 1 {
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.add(egui::Button::new(egui::RichText::new("×").color(muted).size(ui_size(11.0))).fill(egui::Color32::TRANSPARENT)).on_hover_text("Remove this stint from comparison").clicked() {
                                                    remove_slot_idx = Some(c_idx);
                                                }
                                            });
                                        }
                                    });

                                    ui.add_space(4.0);

                                    // Driver Picker
                                    let current_drv_name = format!("#{} {}", entry.car_num, entry.driver_name);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Driver:").color(muted).size(ui_size(11.0)));
                                        egui::ComboBox::from_id_source(format!("cmp_drv_slot_{}", c_idx))
                                            .selected_text(egui::RichText::new(&current_drv_name).color(white).size(ui_size(11.5)))
                                            .width(ui.available_width().max(80.0))
                                            .show_ui(ui, |ui| {
                                                for (car_idx, _c_num, d_label, _is_p) in &available_drivers {
                                                    let is_curr = *car_idx == entry.car_idx;
                                                    if ui.selectable_label(is_curr, d_label).clicked() {
                                                        new_driver_for_slot = Some((c_idx, *car_idx));
                                                    }
                                                }
                                            });
                                    });

                                    ui.add_space(2.0);

                                    // Stint Picker
                                    let st_curr_label = format!("{} ({} laps · Fast: {})", entry.stint.short_label(), entry.stint.laps_completed, format_time(entry.stint.fast_lap));
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("Stint:").color(muted).size(ui_size(11.0)));
                                        egui::ComboBox::from_id_source(format!("cmp_stint_slot_{}", c_idx))
                                            .selected_text(egui::RichText::new(&st_curr_label).color(white).size(ui_size(11.5)))
                                            .width(ui.available_width().max(80.0))
                                            .show_ui(ui, |ui| {
                                                if let Some(drv) = s.drivers.get(&entry.car_idx) {
                                                    for st in &drv.stints {
                                                        let tag = if st.is_active {
                                                            " · Live"
                                                        } else if st.is_imported {
                                                            " · Imported"
                                                        } else {
                                                            ""
                                                        };
                                                        let label = format!("{} ({} laps · Fast: {}{})", st.short_label(), st.laps_completed, format_time(st.fast_lap), tag);
                                                        let is_curr = st.stint_number == entry.stint_num;
                                                        if ui.selectable_label(is_curr, label).clicked() {
                                                            new_stint_for_slot = Some((c_idx, st.stint_number));
                                                        }
                                                    }
                                                }
                                            });
                                    });

                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(egui::RichText::new("Setup:").color(muted).size(ui_size(10.5)));
                                        ui.label(egui::RichText::new(entry.setup_name).color(if entry.is_player { white } else { muted }).size(ui_size(11.0)));
                                        if entry.is_player {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("💾 .sto")
                                                            .color(primary)
                                                            .size(ui_size(9.5))
                                                            .strong(),
                                                    )
                                                    .fill(with_alpha(elevated, 180))
                                                    .rounding(egui::Rounding::same(3.0)),
                                                )
                                                .on_hover_text("Open Windows File Explorer to save or rename this stint's .sto setup file")
                                                .clicked()
                                            {
                                                let drv_opt = s.drivers.get(&entry.car_idx);
                                                let raw_path = if !entry.stint.raw_setup_path.is_empty() {
                                                    entry.stint.raw_setup_path.as_str()
                                                } else if let Some(d) = drv_opt.filter(|d| !d.raw_setup_path.is_empty()) {
                                                    d.raw_setup_path.as_str()
                                                } else {
                                                    s.player_raw_setup_path.as_str()
                                                };
                                                let car_path_str = if let Some(d) = drv_opt.filter(|d| !d.car_path.is_empty()) {
                                                    d.car_path.as_str()
                                                } else {
                                                    s.player_car_path.as_str()
                                                };
                                                match crate::setup_file::save_or_rename_stint_setup(
                                                    raw_path,
                                                    entry.setup_name,
                                                    car_path_str,
                                                    &s.car_name,
                                                ) {
                                                    Ok(dest) => {
                                                        updated_setup_for_slot = Some((entry.car_idx, entry.stint_num, dest));
                                                    }
                                                    Err(err) => {
                                                        if err != "Export cancelled by user" {
                                                            self.toast_message = Some((format!("⚠ Save setup failed: {}", err), std::time::Instant::now()));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(egui::RichText::new("Track:").color(muted).size(ui_size(10.5)));
                                        let trk = if !entry.stint.track_temp_at_start.is_empty() && entry.stint.track_temp_at_start != "—" {
                                            &entry.stint.track_temp_at_start
                                        } else {
                                            &s.track_temp_raw
                                        };
                                        ui.label(egui::RichText::new(convert_unit(trk, is_metric)).color(white).size(ui_size(11.0)));

                                        ui.add_space(8.0);
                                        ui.label(egui::RichText::new("Air:").color(muted).size(ui_size(10.5)));
                                        let air = if !entry.stint.air_temp_at_start.is_empty() && entry.stint.air_temp_at_start != "—" {
                                            &entry.stint.air_temp_at_start
                                        } else {
                                            &s.air_temp_raw
                                        };
                                        ui.label(egui::RichText::new(convert_unit(air, is_metric)).color(white).size(ui_size(11.0)));
                                    });
                                });
                        });
                    } else if c_idx == resolved.len() && resolved.len() < 3 {
                        cols[c_idx].vertical(|ui| {
                            egui::Frame::none()
                                .fill(with_alpha(elevated, 90))
                                .stroke(egui::Stroke::new(1.0, with_alpha(primary, 90)))
                                .rounding(egui::Rounding::same(8.0))
                                .inner_margin(egui::Margin::same(12.0))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.add_space(16.0);
                                        let add_btn = egui::Button::new(
                                            egui::RichText::new(format!("➕ Add Stint {} to Compare", (b'A' + c_idx as u8) as char))
                                                .color(primary)
                                                .size(ui_size(12.5))
                                                .strong()
                                        )
                                        .fill(with_alpha(primary, 30))
                                        .rounding(egui::Rounding::same(6.0));
                                        if ui.add(add_btn).clicked() {
                                            add_third_stint = true;
                                        }
                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new("Select another stint or driver to compare").color(muted).size(ui_size(10.5)));
                                        ui.add_space(16.0);
                                    });
                                });
                        });
                    }
                }
            });

            ui.add_space(10.0);

            // 2. Summary Metrics Side-by-Side Comparison Card
            ui.label(egui::RichText::new("KEY METRICS & PACE COMPARISON").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
            ui.add_space(4.0);

            let overall_fastest_lap = resolved.iter().map(|e| e.stint.fast_lap).filter(|&t| t > 0.0).fold(f32::INFINITY, f32::min);
            let overall_best_avg = resolved.iter().map(|e| e.stint.full_average()).filter(|&t| t > 0.0).fold(f32::INFINITY, f32::min);
            let overall_best_std_dev = resolved.iter().map(|e| e.stint.std_dev()).filter(|&s| s > 0.0001).fold(f32::INFINITY, f32::min);

            egui::Frame::none()
                .fill(elevated)
                .rounding(egui::Rounding::same(10.0))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.columns(resolved.len(), |cols| {
                        for (i, entry) in resolved.iter().enumerate() {
                            cols[i].vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("●").color(entry.color).size(ui_size(13.0)));
                                    ui.label(egui::RichText::new(format!("{} (#{} {})", entry.slot_label, entry.car_num, entry.driver_name)).color(entry.color).strong().size(ui_size(12.0)));
                                });
                                ui.add_space(6.0);

                                // Laps Completed
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Stint Laps:").color(muted).size(ui_size(11.5)));
                                    ui.label(egui::RichText::new(format!("{}", entry.stint.laps_completed)).font(display_font(16.0)).color(white));
                                });

                                // Fastest Lap
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Fastest:").color(muted).size(ui_size(11.5)));
                                    if entry.stint.fast_lap > 0.0 {
                                        let is_best = (entry.stint.fast_lap - overall_fastest_lap).abs() < 0.0001;
                                        let delta = entry.stint.fast_lap - overall_fastest_lap;
                                        if is_best || resolved.len() == 1 {
                                            ui.label(egui::RichText::new(format_time(entry.stint.fast_lap)).font(display_font(16.0)).color(green));
                                            if resolved.len() > 1 {
                                                ui.label(egui::RichText::new("BEST").color(green).size(ui_size(10.0)).strong());
                                            }
                                        } else {
                                            ui.label(egui::RichText::new(format_time(entry.stint.fast_lap)).font(display_font(16.0)).color(white));
                                            ui.label(egui::RichText::new(format!("(+{:.3}s)", delta)).color(amber).size(ui_size(11.0)));
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("—").font(display_font(16.0)).color(muted));
                                    }
                                });

                                // Average Lap
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Average:").color(muted).size(ui_size(11.5)));
                                    let avg = entry.stint.full_average();
                                    if avg > 0.0 {
                                        let is_best = (avg - overall_best_avg).abs() < 0.0001;
                                        let delta = avg - overall_best_avg;
                                        if is_best || resolved.len() == 1 {
                                            ui.label(egui::RichText::new(format_time(avg)).font(display_font(16.0)).color(green));
                                            if resolved.len() > 1 {
                                                ui.label(egui::RichText::new("BEST").color(green).size(ui_size(10.0)).strong());
                                            }
                                        } else {
                                            ui.label(egui::RichText::new(format_time(avg)).font(display_font(16.0)).color(white));
                                            ui.label(egui::RichText::new(format!("(+{:.3}s)", delta)).color(amber).size(ui_size(11.0)));
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("—").font(display_font(16.0)).color(muted));
                                    }
                                });

                                // Consistency σ
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Consistency σ:").color(muted).size(ui_size(11.5)));
                                    let s_dev = entry.stint.std_dev();
                                    if s_dev > 0.0001 {
                                        let is_best = (s_dev - overall_best_std_dev).abs() < 0.0001;
                                        let col = if is_best && resolved.len() > 1 { green } else { white };
                                        ui.label(egui::RichText::new(format!("{:.3}", s_dev)).font(display_font(15.0)).color(col));
                                        if is_best && resolved.len() > 1 {
                                            ui.label(egui::RichText::new("LOWEST").color(green).size(ui_size(10.0)).strong());
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("—").font(display_font(15.0)).color(muted));
                                    }
                                });

                                // Pace Fall-off
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Fall-off (1-5 vs End):").color(muted).size(ui_size(11.5)));
                                    let drop = entry.stint.drop_off();
                                    if drop.abs() > 0.0001 {
                                        let sign = if drop >= 0.0 { "+" } else { "" };
                                        let col = if drop <= 0.20 { green } else if drop <= 0.60 { white } else { amber };
                                        ui.label(egui::RichText::new(format!("{}{:.3}s", sign, drop)).color(col).size(ui_size(12.5)).strong());
                                    } else {
                                        ui.label(egui::RichText::new("—").color(muted).size(ui_size(12.0)));
                                    }
                                });

                                // Fuel / Lap
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Fuel / Lap:").color(muted).size(ui_size(11.5)));
                                    if entry.is_player {
                                        let f_rate = entry.stint.fuel_per_lap();
                                        if f_rate > 0.0005 {
                                            ui.label(egui::RichText::new(format!("{:.3} {}", f_rate * fuel_conv, fuel_unit_str)).color(white).size(ui_size(12.0)).strong());
                                        } else {
                                            ui.label(egui::RichText::new("—").color(muted).size(ui_size(12.0)));
                                        }
                                    } else {
                                        ui.label(egui::RichText::new("— (Rival telemetry hidden)").color(muted).size(ui_size(11.0)));
                                    }
                                });

                                // Rolling pace buckets
                                if !self.settings.active_avg_buckets.is_empty() {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for &b in &self.settings.active_avg_buckets {
                                            let avg_val = entry.stint.avg_first_n(b);
                                            let val_str = if avg_val > 0.0 { format_time(avg_val) } else { "—".to_string() };
                                            ui.label(egui::RichText::new(format!("Avg {}:", b)).color(muted).size(ui_size(11.0)));
                                            ui.label(egui::RichText::new(val_str).color(white).size(ui_size(11.5)).strong());
                                            ui.add_space(4.0);
                                        }
                                    });
                                }
                            });
                        }
                    });
                });

            ui.add_space(10.0);

            // 3. Multi-Stint Overlay Line Chart
            ui.label(egui::RichText::new("LAP TIME PROGRESSION OVERLAY").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
            ui.add_space(4.0);
            let chart_stints: Vec<(&StintData, String, egui::Color32)> = resolved.iter().map(|e| {
                let lbl = format!("{} (#{} {})", e.slot_label, e.car_num, e.driver_name);
                (e.stint, lbl, e.color)
            }).collect();
            render_multi_stint_lap_chart(ui, &chart_stints, 185.0, &self.settings);

            ui.add_space(12.0);

            // 4. Lap-by-Lap Comparison Table
            let valid_laps_per_stint: Vec<Vec<f32>> = resolved.iter().map(|e| e.stint.valid_laps()).collect();
            let max_laps = valid_laps_per_stint.iter().map(|v| v.len()).max().unwrap_or(0);
            let table_zoom = chart_zoom_get(ui.ctx(), compare_chart_zoom_id(resolved.iter().map(|e| e.stint)), max_laps);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("LAP-BY-LAP COMPARISON LOG").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Copy Laps TSV").color(white).size(ui_size(11.5))).fill(elevated)).clicked() {
                        let export_info: Vec<(&StintData, &str, &str, &str, &str, bool)> = resolved.iter().map(|e| {
                            (e.stint, e.slot_label, e.driver_name, e.car_num, e.setup_name, e.is_player)
                        }).collect();
                        let tsv = format_stints_comparison_tsv(&export_info, &self.settings.active_avg_buckets, is_metric);
                        ui.output_mut(|o| o.copied_text = tsv);
                        self.toast_message = Some(("Copied Lap-by-Lap comparison for Excel".to_string(), std::time::Instant::now()));
                    }
                });
            });
            ui.add_space(4.0);

            if max_laps > 0 {
                let (table_bg, table_stroke) = if is_dark {
                    (egui::Color32::from_rgb(14, 17, 23), egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10))
                } else {
                    (self.settings.panel_color(), self.settings.divider_color())
                };
                let row_h = self.settings.ui_row_height(26.0);

                egui::Frame::none()
                    .fill(table_bg)
                    .stroke(egui::Stroke::new(1.0, table_stroke))
                    .rounding(egui::Rounding::same(10.0))
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        let mut table = TableBuilder::new(ui)
                            .striped(true)
                            .resizable(true)
                            .vscroll(false)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::initial(70.0 * col_scale)); // Stint Lap

                        for i in 0..resolved.len() {
                            table = table.column(Column::initial(130.0 * col_scale)); // Stint time
                            if i > 0 {
                                table = table.column(Column::initial(110.0 * col_scale)); // Delta vs Stint A
                            }
                        }
                        if resolved.len() > 1 {
                            table = table.column(Column::remainder().at_least(120.0 * col_scale)); // Fastest on lap
                        } else {
                            table = table.column(Column::remainder().at_least(160.0 * col_scale)); // Single stint info
                        }

                        let stint_best_laps: Vec<f32> = valid_laps_per_stint.iter().map(|v| {
                            v.iter().cloned().fold(f32::INFINITY, f32::min)
                        }).collect();

                        table
                            .header(row_h, |mut header| {
                                header.col(|ui| { ui.label(egui::RichText::new("Stint Lap").color(muted).size(ui_size(11.5))); });
                                for (i, entry) in resolved.iter().enumerate() {
                                    header.col(|ui| {
                                        ui.label(egui::RichText::new(format!("{} (#{})", entry.slot_label, entry.car_num)).color(entry.color).strong().size(ui_size(11.5)));
                                    });
                                    if i > 0 {
                                        let letter = (b'A' + i as u8) as char;
                                        header.col(|ui| {
                                            ui.label(egui::RichText::new(format!("Delta ({} vs A)", letter)).color(muted).size(ui_size(11.5)));
                                        });
                                    }
                                }
                                if resolved.len() > 1 {
                                    header.col(|ui| { ui.label(egui::RichText::new("Fastest on Lap").color(muted).size(ui_size(11.5))); });
                                } else {
                                    header.col(|ui| { ui.label(egui::RichText::new("Comparison Status").color(muted).size(ui_size(11.5))); });
                                }
                            })
                            .body(|mut body| {
                                for lap_idx in 0..max_laps {
                                    // Graph zoom: only list laps inside the zoomed window
                                    if let Some((z_lo, z_hi)) = table_zoom {
                                        if lap_idx < z_lo || lap_idx > z_hi {
                                            continue;
                                        }
                                    }
                                    let mut lap_times: Vec<Option<f32>> = Vec::new();
                                    for v in &valid_laps_per_stint {
                                        if lap_idx < v.len() {
                                            lap_times.push(Some(v[lap_idx]));
                                        } else {
                                            lap_times.push(None);
                                        }
                                    }

                                    let min_lap_in_row = lap_times.iter().filter_map(|&t| t).fold(f32::INFINITY, f32::min);

                                    body.row(row_h, |mut row| {
                                        // Stint Lap
                                        row.col(|ui| {
                                            let resp = ui.selectable_label(false, egui::RichText::new(format!("L{}", lap_idx + 1)).color(white).size(ui_size(12.5)));
                                            if resp.clicked() {
                                                ui.output_mut(|o| o.copied_text = format!("{}", lap_idx + 1));
                                                self.toast_message = Some((format!("Copied Lap L{}", lap_idx + 1), std::time::Instant::now()));
                                            }
                                        });

                                        // Each stint lap time and delta
                                        for (i, entry) in resolved.iter().enumerate() {
                                            row.col(|ui| {
                                                if let Some(t) = lap_times.get(i).copied().flatten() {
                                                    let is_stint_pb = stint_best_laps.get(i).map(|&b| (t - b).abs() < 0.0001).unwrap_or(false);
                                                    let is_row_fastest = (t - min_lap_in_row).abs() < 0.0001 && resolved.len() > 1;
                                                    let col = if is_stint_pb { green } else if is_row_fastest { entry.color } else { white };
                                                    let resp = ui.selectable_label(false, egui::RichText::new(format_time(t)).color(col).strong().size(ui_size(12.5)));
                                                    if resp.clicked() {
                                                        ui.output_mut(|o| o.copied_text = format!("{:.3}", t));
                                                        self.toast_message = Some((format!("Copied Lap Time {:.3}", t), std::time::Instant::now()));
                                                    }
                                                } else {
                                                    ui.label(egui::RichText::new("—").color(muted).size(ui_size(12.0)));
                                                }
                                            });

                                            if i > 0 {
                                                row.col(|ui| {
                                                    match (lap_times.get(0).copied().flatten(), lap_times.get(i).copied().flatten()) {
                                                        (Some(ta), Some(ti)) => {
                                                            let delta = ti - ta;
                                                            if delta < -0.0001 {
                                                                ui.label(egui::RichText::new(format!("{:.3}s", delta)).color(green).strong().size(ui_size(12.0)));
                                                            } else if delta > 0.0001 {
                                                                ui.label(egui::RichText::new(format!("+{:.3}s", delta)).color(amber).size(ui_size(12.0)));
                                                            } else {
                                                                ui.label(egui::RichText::new("0.000s").color(muted).size(ui_size(12.0)));
                                                            }
                                                        }
                                                        _ => { ui.label(egui::RichText::new("—").color(muted).size(ui_size(12.0))); }
                                                    }
                                                });
                                            }
                                        }

                                        // Remainder Column
                                        if resolved.len() > 1 {
                                            row.col(|ui| {
                                                if min_lap_in_row < f32::INFINITY {
                                                    let fast_idx = lap_times.iter().position(|&ot| ot == Some(min_lap_in_row)).unwrap_or(0);
                                                    if let Some(fast_entry) = resolved.get(fast_idx) {
                                                        ui.label(egui::RichText::new(format!("★ {} ({})", fast_entry.slot_label, format_time(min_lap_in_row))).color(fast_entry.color).strong().size(ui_size(11.5)));
                                                    } else {
                                                        ui.label(egui::RichText::new(format_time(min_lap_in_row)).color(white).size(ui_size(11.5)));
                                                    }
                                                } else {
                                                    ui.label(egui::RichText::new("—").color(muted).size(ui_size(12.0)));
                                                }
                                            });
                                        } else {
                                            row.col(|ui| {
                                                ui.label(egui::RichText::new("Add Stint B above to compare deltas").color(muted).size(ui_size(11.0)));
                                            });
                                        }
                                    });
                                }
                            });
                    });
            } else {
                let empty_bg = if is_dark { egui::Color32::from_rgb(14, 17, 23) } else { elevated };
                egui::Frame::none()
                    .fill(empty_bg)
                    .stroke(egui::Stroke::new(1.0, self.settings.divider_color()))
                    .rounding(egui::Rounding::same(8.0))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new("No completed green flag laps recorded yet in the selected stints.").color(muted).size(ui_size(12.0)));
                    });
            }

            ui.add_space(12.0);

            // 5. Post-Stint 4-Corner Tire Data Comparison (2x2 Side-by-Side: Fronts on top row, Rears on bottom row)
            ui.label(egui::RichText::new("POST-STINT TIRE WEAR & TEMPERATURES").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
            ui.add_space(6.0);

            ui.columns(resolved.len(), |tire_cols| {
                for (i, entry) in resolved.iter().enumerate() {
                    tire_cols[i].vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("●").color(entry.color).size(ui_size(13.0)));
                            ui.label(egui::RichText::new(format!("{} (#{} {})", entry.slot_label, entry.car_num, entry.driver_name)).color(entry.color).strong().size(ui_size(12.0)));
                        });
                        ui.add_space(4.0);

                        if entry.is_player {
                            if entry.stint.tires.has_data && entry.stint.laps_completed > 0 {
                                let compact_titles = ui.available_width() < 420.0 * col_scale;
                                let (lf_lbl, rf_lbl, lr_lbl, rr_lbl) = if compact_titles {
                                    ("LF", "RF", "LR", "RR")
                                } else {
                                    ("LF · Left Front", "RF · Right Front", "LR · Left Rear", "RR · Right Rear")
                                };
                                ui.columns(2, |corner_cols| {
                                    corner_cols[0].vertical(|ui| {
                                        render_tire_corner_card(ui, lf_lbl, &entry.stint.tires.lf, is_metric, &self.settings);
                                        ui.add_space(6.0);
                                        render_tire_corner_card(ui, lr_lbl, &entry.stint.tires.lr, is_metric, &self.settings);
                                    });
                                    corner_cols[1].vertical(|ui| {
                                        render_tire_corner_card(ui, rf_lbl, &entry.stint.tires.rf, is_metric, &self.settings);
                                        ui.add_space(6.0);
                                        render_tire_corner_card(ui, rr_lbl, &entry.stint.tires.rr, is_metric, &self.settings);
                                    });
                                });
                            } else {
                                egui::Frame::none()
                                    .fill(if is_dark { egui::Color32::from_rgb(20, 24, 32) } else { elevated })
                                    .stroke(egui::Stroke::new(1.0, self.settings.divider_color()))
                                    .rounding(egui::Rounding::same(8.0))
                                    .inner_margin(12.0)
                                    .show(ui, |ui| {
                                        ui.label(egui::RichText::new("ℹ No Pit Service Tire Data").color(muted).strong().size(ui_size(12.0)));
                                        ui.add_space(4.0);
                                        ui.label(egui::RichText::new("Tires were not changed on pit road during this stint. Tire wear and temperatures are recorded when a fresh set of tires is fitted.").color(muted).size(ui_size(11.0)));
                                    });
                            }
                        } else {
                            egui::Frame::none()
                                .fill(if is_dark { egui::Color32::from_rgb(20, 24, 32) } else { elevated })
                                .stroke(egui::Stroke::new(1.0, self.settings.divider_color()))
                                .rounding(egui::Rounding::same(8.0))
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.label(egui::RichText::new("ℹ Rival Telemetry Notice").color(secondary).strong().size(ui_size(12.0)));
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Tire wear, temps, and pressures are not broadcast over telemetry by iRacing for rival competitors.").color(muted).size(ui_size(11.0)));
                                    ui.add_space(4.0);
                                    ui.label(egui::RichText::new("Lap times, sector pace, and consistency are fully tracked for comparison.").color(white).size(ui_size(11.0)));
                                });
                        }
                    });
                }
            });

            ui.add_space(12.0);

            // 6. Driver & Engineer Notes
            ui.label(egui::RichText::new("DRIVER & ENGINEER NOTES").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
            ui.add_space(4.0);

            ui.columns(resolved.len(), |note_cols| {
                for (i, entry) in resolved.iter().enumerate() {
                    note_cols[i].vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("●").color(entry.color).size(ui_size(12.0)));
                            ui.label(egui::RichText::new(format!("{} Notes:", entry.slot_label)).color(entry.color).strong().size(ui_size(11.5)));
                        });
                        ui.add_space(2.0);

                        if entry.is_player {
                            let mut notes_buf = entry.stint.notes.clone();
                            if ui.add(
                                egui::TextEdit::multiline(&mut notes_buf)
                                    .hint_text("Setup changes, tire pressures, or run notes for this stint...")
                                    .desired_rows(3)
                                    .desired_width(ui.available_width())
                            ).changed() {
                                updated_notes = Some((entry.car_idx, entry.stint.stint_number, notes_buf));
                            }
                        } else {
                            let notes_text = if entry.stint.notes.is_empty() {
                                "No notes recorded for competitor stint."
                            } else {
                                &entry.stint.notes
                            };
                            ui.label(egui::RichText::new(notes_text).color(muted).size(ui_size(11.5)));
                        }
                    });
                }
            });
        });

        // Apply mutations
        if let Some(idx) = remove_slot_idx {
            if self.stint_compare_slots.len() > 1 && idx < self.stint_compare_slots.len() {
                self.stint_compare_slots.remove(idx);
            }
        }

        if add_third_stint && self.stint_compare_slots.len() < 3 {
            let mut found = None;
            // First try same driver as slot 0
            if let Some(first) = self.stint_compare_slots.first() {
                if let Some(drv) = s.drivers.get(&first.car_idx) {
                    for st in &drv.stints {
                        if !self.stint_compare_slots.iter().any(|slot| slot.car_idx == first.car_idx && slot.stint_number == st.stint_number) {
                            found = Some(StintCompareSlot { car_idx: first.car_idx, stint_number: st.stint_number });
                            break;
                        }
                    }
                }
            }
            // Next try any driver
            if found.is_none() {
                for (&car_idx, drv) in &s.drivers {
                    for st in &drv.stints {
                        if !self.stint_compare_slots.iter().any(|slot| slot.car_idx == car_idx && slot.stint_number == st.stint_number) {
                            found = Some(StintCompareSlot { car_idx, stint_number: st.stint_number });
                            break;
                        }
                    }
                    if found.is_some() { break; }
                }
            }
            if let Some(slot) = found {
                self.stint_compare_slots.push(slot);
            } else {
                self.toast_message = Some(("No other stints recorded in this session yet".to_string(), std::time::Instant::now()));
            }
        }

        if let Some((slot_idx, new_car_idx)) = new_driver_for_slot {
            if slot_idx < self.stint_compare_slots.len() {
                if let Some(drv) = s.drivers.get(&new_car_idx) {
                    let stint_num = drv.stints.last().map(|s| s.stint_number).unwrap_or(1);
                    self.stint_compare_slots[slot_idx] = StintCompareSlot {
                        car_idx: new_car_idx,
                        stint_number: stint_num,
                    };
                }
            }
        }

        if let Some((slot_idx, new_st_num)) = new_stint_for_slot {
            if slot_idx < self.stint_compare_slots.len() {
                self.stint_compare_slots[slot_idx].stint_number = new_st_num;
            }
        }

        if let Some((car_idx, s_num, new_notes)) = updated_notes {
            let mut saved_id_to_update = String::new();
            if let Ok(mut state_guard) = self.state.lock() {
                if let Some(drv) = state_guard.drivers.get_mut(&car_idx) {
                    if let Some(st) = drv.stints.iter_mut().find(|st| st.stint_number == s_num) {
                        st.notes = new_notes.clone();
                        saved_id_to_update = st.saved_id.clone();
                    }
                }
            }
            if !saved_id_to_update.is_empty() {
                if let Some(rec) = self.stint_db.records.iter_mut().find(|r| r.id == saved_id_to_update) {
                    rec.stint.notes = new_notes;
                    self.stint_db.mark_dirty();
                    self.stint_db.save();
                }
            }
        }

        if let Some((car_idx, s_num, dest)) = updated_setup_for_slot {
            let new_name = self.apply_saved_stint_setup(car_idx, s_num, &dest);
            self.toast_message = Some((
                format!("💾 Saved setup as '{}.sto'!", new_name),
                std::time::Instant::now(),
            ));
        }
    }

    pub(crate) fn render_stint_comparison_window(&mut self, ctx: &egui::Context, s: &WarRoomState) {
        if !self.show_stint_comparison_window { return; }
        self.ensure_compare_slots_populated(s);

        let screen_rect = ctx.screen_rect();
        let win_w = (screen_rect.width() * 0.90).clamp(980.0, 1420.0);
        let win_h = (screen_rect.height() * 0.88).clamp(580.0, 920.0);
        let elevated = self.settings.card_elevated_color();
        let white = self.settings.text_color();
        let btn_h = self.settings.ui_btn_height(26.0);

        let mut is_open = self.show_stint_comparison_window;
        let mut close_modal = false;

        egui::Window::new("⚖ Side-by-Side Stint Comparison · Up to 3 Stints")
            .id(egui::Id::new("stint_comparison_dedicated_window"))
            .open(&mut is_open)
            .default_size([win_w, win_h])
            .default_pos([screen_rect.min.x + 50.0, screen_rect.min.y + 50.0])
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close_modal = true;
                }

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("COMPARE UP TO 3 STINTS SIDE-BY-SIDE").color(self.settings.text_muted()).size(ui_size(11.0)).extra_letter_spacing(0.8));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(egui::RichText::new("× Close").color(white).size(ui_size(12.0))).fill(elevated).min_size(egui::vec2(72.0, btn_h))).clicked() {
                            close_modal = true;
                        }
                    });
                });

                ui.add_space(6.0);

                ui.push_id("popout_stint_comparison", |ui| {
                    self.render_stint_comparison_content(ui, s);
                });
            });

        if !is_open || close_modal {
            self.show_stint_comparison_window = false;
        }
    }

    pub(crate) fn render_stint_analyzer_modal(&mut self, ctx: &egui::Context, s: &WarRoomState) {
        if !self.show_stint_analyzer_modal { return; }

        let primary = self.settings.primary_accent();
        let secondary = self.settings.secondary_accent();
        let white = self.settings.text_color();
        let muted = self.settings.text_muted();
        let elevated = self.settings.card_elevated_color();
        let green = self.settings.status_green();
        let is_metric = self.settings.use_metric;
        let fuel_conv = if is_metric { 1.0 } else { 0.264172 };
        let fuel_unit_str = if is_metric { "L" } else { "gal" };
        let btn_h = self.settings.ui_btn_height(26.0);
        let row_h = self.settings.ui_row_height(26.0);
        let col_scale = self.settings.ui_col_scale();

        let is_compare = self.stint_analyzer_tab == StintAnalyzerTab::Compare;
        let any_driver_has_stints = s.drivers.values().any(|d| !d.stints.is_empty());

        let target_car_idx = self.selected_driver_car_idx.unwrap_or(s.player_car_idx);
        let target_driver = s.drivers.get(&target_car_idx).or_else(|| s.drivers.get(&s.player_car_idx));
        let (drv_ref, player_stints) = match target_driver {
            Some(d) if !d.stints.is_empty() => (d, &d.stints),
            _ => {
                if is_compare && any_driver_has_stints {
                    let fallback_drv = s.drivers.values().find(|d| !d.stints.is_empty()).unwrap();
                    (fallback_drv, &fallback_drv.stints)
                } else {
                    egui::Window::new("Stint Telemetry Analyzer")
                        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                        .collapsible(false)
                        .show(ctx, |ui| {
                            ui.label(egui::RichText::new("No stints recorded yet for this driver. Complete laps on track or re-import a saved stint to view telemetry.").color(muted));
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.add(
                                    egui::Button::new(egui::RichText::new("📂 Open Saved Stints / Re-Import").color(egui::Color32::BLACK).strong())
                                        .fill(primary)
                                ).clicked() {
                                    self.show_stint_analyzer_modal = false;
                                    self.show_stint_db_modal = true;
                                }
                                if ui.add(egui::Button::new(egui::RichText::new("Close").color(white)).fill(elevated)).clicked() {
                                    self.show_stint_analyzer_modal = false;
                                }
                            });
                        });
                    return;
                }
            }
        };

        let selected_num = self.selected_stint_num.unwrap_or_else(|| {
            player_stints.last().map(|st| st.stint_number).unwrap_or(1)
        });

        let stint = player_stints.iter().find(|st| st.stint_number == selected_num).unwrap_or_else(|| player_stints.last().unwrap());
        let single_setup_display = if !stint.setup_name.is_empty() && stint.setup_name != "—" && stint.setup_name != "Baseline" {
            stint.setup_name.as_str()
        } else if !drv_ref.setup_name.is_empty() && drv_ref.setup_name != "—" && drv_ref.setup_name != "Baseline" {
            drv_ref.setup_name.as_str()
        } else if target_car_idx == s.player_car_idx && !s.player_setup_name.is_empty() && s.player_setup_name != "Baseline" {
            s.player_setup_name.as_str()
        } else {
            "Baseline"
        };

        let screen_rect = ctx.screen_rect();
        let win_w = if is_compare {
            (screen_rect.width() * 0.90).clamp(980.0, 1420.0)
        } else {
            (screen_rect.width() * 0.78).clamp(760.0, 1140.0)
        };
        let win_h = if is_compare {
            (screen_rect.height() * 0.88).clamp(580.0, 920.0)
        } else {
            (screen_rect.height() * 0.82).clamp(520.0, 860.0)
        };

        let mut is_open = self.show_stint_analyzer_modal;
        let mut close_modal = false;
        let mut updated_notes: Option<(i32, String)> = None;
        let mut updated_setup_path: Option<(usize, i32, std::path::PathBuf)> = None;

        let window_title = if is_compare {
            "⚖ Stint Comparison (Side-by-Side) · Up to 3 Stints".to_string()
        } else {
            format!("Stint {} · #{} {} · Telemetry & Lap Log", stint.short_label(), drv_ref.car_num, drv_ref.driver_name)
        };

        egui::Window::new(window_title)
            .id(egui::Id::new("stint_analyzer_modal_window"))
            .open(&mut is_open)
            .default_size([win_w, win_h])
            .default_pos([screen_rect.min.x + 30.0, screen_rect.min.y + 30.0])
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close_modal = true;
                }

                // Helper to render the secondary action buttons (Discord Image, Share File, Saved Stints)
                let mut render_secondary_actions = |ui: &mut egui::Ui, this: &mut WarRoomApp| {
                    if !is_compare {
                        let discord_btn = egui::Button::new(
                            egui::RichText::new("📸 Copy Discord Image")
                                .color(egui::Color32::BLACK)
                                .size(ui_size(11.5))
                                .strong(),
                        )
                        .fill(primary)
                        .min_size(egui::vec2(0.0, btn_h));
                        if ui
                            .add(discord_btn)
                            .on_hover_text("Generate a Stint Summary graphic card and copy to clipboard for pasting (Ctrl+V) into Discord")
                            .clicked()
                        {
                            let single_entry = [discord_card::DiscordStintEntry {
                                slot_label: None,
                                driver_name: &drv_ref.driver_name,
                                car_num: &drv_ref.car_num,
                                setup_name: single_setup_display,
                                is_player: target_car_idx == s.player_car_idx,
                                stint,
                                accent_rgb: [primary.r(), primary.g(), primary.b()],
                            }];
                            match discord_card::render_discord_stint_card(&single_entry, s, &this.settings)
                                .and_then(|img| discord_card::copy_rgba_image_to_clipboard(&img))
                            {
                                Ok(()) => {
                                    this.toast_message = Some((format!("📸 Copied Stint S{} image — press Ctrl+V in Discord!", stint.stint_number), std::time::Instant::now()));
                                }
                                Err(err) => {
                                    this.toast_message = Some((format!("⚠ Image copy failed: {}", err), std::time::Instant::now()));
                                }
                            }
                        }

                        let share_btn = egui::Button::new(
                            egui::RichText::new("📎 Share Stint File")
                                .color(white)
                                .size(ui_size(11.5)),
                        )
                        .fill(elevated)
                        .min_size(egui::vec2(0.0, btn_h));
                        if ui
                            .add(share_btn)
                            .on_hover_text("Save this stint to your database and copy the physical .s4s.json file to clipboard (press Ctrl+V in Discord to attach)")
                            .clicked()
                        {
                            let record = stint_db::build_record_from_state(s, target_car_idx, stint);
                            this.stint_db.upsert_stint(record.clone());
                            let file_path = this.stint_db.record_file_path(&record);
                            match stint_db::copy_stint_file_to_clipboard(&file_path) {
                                Ok(()) => {
                                    this.toast_message = Some((
                                        format!("📎 Saved & copied Stint {} (.s4s.json) to clipboard — press Ctrl+V in Discord to attach!", stint.short_label()),
                                        std::time::Instant::now(),
                                    ));
                                }
                                Err(_) => {
                                    if let Ok(code) = stint_db::export_share_string(&record) {
                                        ui.output_mut(|o| o.copied_text = code);
                                    }
                                    this.toast_message = Some((
                                        format!("💾 Saved Stint {} to local Stint Database!", stint.short_label()),
                                        std::time::Instant::now(),
                                    ));
                                }
                            }
                        }

                        if target_car_idx == s.player_car_idx || stint.is_imported {
                            let sto_btn = egui::Button::new(
                                egui::RichText::new("💾 Save Setup (.sto)")
                                    .color(white)
                                    .size(ui_size(11.5)),
                            )
                            .fill(elevated)
                            .min_size(egui::vec2(0.0, btn_h));
                            if ui
                                .add(sto_btn)
                                .on_hover_text("Open Windows File Explorer to save or rename this stint's .sto setup file directly to your files")
                                .clicked()
                            {
                                let raw_path = if !stint.raw_setup_path.is_empty() {
                                    &stint.raw_setup_path
                                } else if !drv_ref.raw_setup_path.is_empty() {
                                    &drv_ref.raw_setup_path
                                } else {
                                    &s.player_raw_setup_path
                                };
                                let car_path_str = if !drv_ref.car_path.is_empty() {
                                    &drv_ref.car_path
                                } else {
                                    &s.player_car_path
                                };
                                match crate::setup_file::save_or_rename_stint_setup(
                                    raw_path,
                                    single_setup_display,
                                    car_path_str,
                                    &s.car_name,
                                ) {
                                    Ok(dest) => {
                                        updated_setup_path = Some((target_car_idx, stint.stint_number, dest));
                                    }
                                    Err(err) => {
                                        if err != "Export cancelled by user" {
                                            this.toast_message = Some((format!("⚠ Save setup failed: {}", err), std::time::Instant::now()));
                                        }
                                    }
                                }
                            }
                        }
                    }

                    let saved_btn = egui::Button::new(
                        egui::RichText::new("📂 Saved Stints")
                            .color(white)
                            .size(ui_size(11.5)),
                    )
                    .fill(elevated)
                    .min_size(egui::vec2(0.0, btn_h));
                    if ui
                        .add(saved_btn)
                        .on_hover_text("Open Saved Stints Database to re-import or share stints")
                        .clicked()
                    {
                        this.show_stint_db_modal = true;
                    }
                };

                // Row 1: Segmented Mode Switcher (Left) + Global Window Actions (Right)
                // When width is tight or fonts are scaled up, keep Row 1 clean (Mode Switcher + Popout/Close)
                // and put secondary export actions on Row 2 to prevent any button collisions.
                let single_row_min_w = if is_compare { 620.0 } else { 1220.0 } * col_scale;
                let can_fit_single_action_row = ui.available_width() >= single_row_min_w;

                ui.horizontal(|ui| {
                    let single_btn = egui::Button::new(
                        egui::RichText::new("🔍 Single Stint")
                            .color(if !is_compare { egui::Color32::WHITE } else { muted })
                            .size(ui_size(12.0))
                            .strong()
                    )
                    .fill(if !is_compare { with_alpha(primary, 190) } else { elevated })
                    .rounding(egui::Rounding::same(6.0))
                    .min_size(egui::vec2(0.0, btn_h));
                    if ui.add(single_btn).clicked() {
                        self.stint_analyzer_tab = StintAnalyzerTab::SingleStint;
                    }

                    let num_slots = self.stint_compare_slots.len().clamp(1, 3);
                    let compare_btn = egui::Button::new(
                        egui::RichText::new(format!("⚖ Compare Stints ({})", num_slots))
                            .color(if is_compare { egui::Color32::WHITE } else { muted })
                            .size(ui_size(12.0))
                            .strong()
                    )
                    .fill(if is_compare { with_alpha(secondary, 190) } else { elevated })
                    .rounding(egui::Rounding::same(6.0))
                    .min_size(egui::vec2(0.0, btn_h));
                    if ui.add(compare_btn).clicked() {
                        self.ensure_compare_slots_populated(s);
                        self.stint_analyzer_tab = StintAnalyzerTab::Compare;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close_btn = egui::Button::new(
                            egui::RichText::new("× Close").color(white).size(ui_size(12.0)),
                        )
                        .fill(elevated)
                        .min_size(egui::vec2(0.0, btn_h));
                        if ui.add(close_btn).clicked() {
                            close_modal = true;
                        }

                        let pop_btn = egui::Button::new(
                            egui::RichText::new("↗ Pop Out").color(white).size(ui_size(12.0)),
                        )
                        .fill(elevated)
                        .min_size(egui::vec2(0.0, btn_h));
                        if ui
                            .add(pop_btn)
                            .on_hover_text("Open Stint Comparison in a separate floating window")
                            .clicked()
                        {
                            self.ensure_compare_slots_populated(s);
                            self.show_stint_comparison_window = true;
                            self.show_stint_analyzer_modal = false;
                        }

                        if can_fit_single_action_row {
                            render_secondary_actions(ui, self);
                        }
                    });
                });

                if !can_fit_single_action_row {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        render_secondary_actions(ui, self);
                    });
                }

                // Row 2 (Single Stint Mode): Dedicated Stint Selector Strip (never collides with top buttons!)
                if !is_compare {
                    ui.add_space(5.0);
                    egui::Frame::none()
                        .fill(with_alpha(elevated, 140))
                        .rounding(egui::Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new("STINT").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                                ui.add_space(4.0);
                                for st in player_stints.iter() {
                                    let is_sel = st.stint_number == selected_num;
                                    let tab_title = if st.is_active {
                                        format!("{} · Live ({})", st.short_label(), st.laps_completed)
                                    } else {
                                        format!("{} ({})", st.short_label(), st.laps_completed)
                                    };

                                    let btn = egui::Button::new(
                                        egui::RichText::new(tab_title)
                                            .color(if is_sel { egui::Color32::WHITE } else { muted })
                                            .size(ui_size(12.0))
                                    )
                                    .fill(if is_sel { with_alpha(secondary, 190) } else { elevated })
                                    .rounding(egui::Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, self.settings.ui_btn_height(24.0)));

                                    if ui.add(btn).clicked() {
                                        self.selected_stint_num = Some(st.stint_number);
                                    }
                                }
                            });
                        });
                }

                ui.add_space(6.0);

                if self.stint_analyzer_tab == StintAnalyzerTab::Compare {
                    ui.push_id("modal_stint_comparison", |ui| {
                        self.render_stint_comparison_content(ui, s);
                    });
                } else {

                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    // Summary Metrics Bar
                    egui::Frame::none()
                        .fill(elevated)
                        .rounding(egui::Rounding::same(10.0))
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.columns(5, |cols| {
                                cols[0].vertical(|ui| {
                                    ui.label(egui::RichText::new("STINT LAPS").color(muted).size(ui_size(10.5)).extra_letter_spacing(0.6));
                                    ui.label(egui::RichText::new(format!("{}", stint.laps_completed)).font(display_font(20.0)).color(white));
                                });
                                cols[1].vertical(|ui| {
                                    ui.label(egui::RichText::new("FASTEST LAP").color(muted).size(ui_size(10.5)).extra_letter_spacing(0.6));
                                    ui.label(egui::RichText::new(format_time(stint.fast_lap)).font(display_font(20.0)).color(green));
                                });
                                cols[2].vertical(|ui| {
                                    ui.label(egui::RichText::new("AVERAGE LAP").color(muted).size(ui_size(10.5)).extra_letter_spacing(0.6));
                                    ui.label(egui::RichText::new(format_time(stint.full_average())).font(display_font(20.0)).color(white));
                                });
                                cols[3].vertical(|ui| {
                                    ui.label(egui::RichText::new("FUEL / LAP").color(muted).size(ui_size(10.5)).extra_letter_spacing(0.6));
                                    let f_rate = stint.fuel_per_lap();
                                    let fuel_str = if f_rate > 0.0005 {
                                        format!("{:.3} {}", f_rate * fuel_conv, fuel_unit_str)
                                    } else {
                                        "—".to_string()
                                    };
                                    ui.label(egui::RichText::new(fuel_str).font(display_font(20.0)).color(white));
                                });
                                cols[4].vertical(|ui| {
                                    ui.label(egui::RichText::new("CONSISTENCY σ").color(muted).size(ui_size(10.5)).extra_letter_spacing(0.6));
                                    ui.label(egui::RichText::new(format!("{:.3}", stint.std_dev())).font(display_font(20.0)).color(primary));
                                });
                            });
                        });

                    ui.add_space(8.0);

                    // Key Setup & Conditions Bar
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("Setup").color(muted).size(ui_size(12.0)));
                        let setup_display = if !stint.setup_name.is_empty() && stint.setup_name != "—" && stint.setup_name != "Baseline" {
                            &stint.setup_name
                        } else if !drv_ref.setup_name.is_empty() && drv_ref.setup_name != "—" && drv_ref.setup_name != "Baseline" {
                            &drv_ref.setup_name
                        } else if target_car_idx == s.player_car_idx && !s.player_setup_name.is_empty() && s.player_setup_name != "Baseline" {
                            &s.player_setup_name
                        } else {
                            "Baseline"
                        };
                        ui.label(egui::RichText::new(setup_display).color(white).strong().size(ui_size(12.5)));

                        if target_car_idx == s.player_car_idx || stint.is_imported {
                            let stint_raw_path = if !stint.raw_setup_path.is_empty() {
                                &stint.raw_setup_path
                            } else if !drv_ref.raw_setup_path.is_empty() {
                                &drv_ref.raw_setup_path
                            } else {
                                &s.player_raw_setup_path
                            };

                            ui.add_space(4.0);
                            let save_sto_btn = egui::Button::new(
                                egui::RichText::new("💾 Save / Rename .sto...")
                                    .color(primary)
                                    .size(ui_size(10.5))
                                    .strong(),
                            )
                            .fill(with_alpha(elevated, 180))
                            .rounding(egui::Rounding::same(4.0));
                            if ui
                                .add(save_sto_btn)
                                .on_hover_text("Open Windows File Explorer to save or rename this stint's .sto setup file directly to your files")
                                .clicked()
                            {
                                let car_path_str = if !drv_ref.car_path.is_empty() {
                                    &drv_ref.car_path
                                } else {
                                    &s.player_car_path
                                };
                                match crate::setup_file::save_or_rename_stint_setup(
                                    stint_raw_path,
                                    setup_display,
                                    car_path_str,
                                    &s.car_name,
                                ) {
                                    Ok(dest) => {
                                        updated_setup_path = Some((target_car_idx, stint.stint_number, dest));
                                    }
                                    Err(e) => {
                                        if e != "Export cancelled by user" {
                                            self.toast_message = Some((format!("⚠ Save failed: {}", e), std::time::Instant::now()));
                                        }
                                    }
                                }
                            }

                            let show_sto_btn = egui::Button::new(
                                egui::RichText::new("📂 Show in Explorer")
                                    .color(muted)
                                    .size(ui_size(10.5)),
                            )
                            .fill(with_alpha(elevated, 180))
                            .rounding(egui::Rounding::same(4.0));
                            if ui
                                .add(show_sto_btn)
                                .on_hover_text("Open and highlight this setup in Windows File Explorer")
                                .clicked()
                            {
                                let sto_file_path = crate::setup_file::resolve_sto_file(
                                    stint_raw_path,
                                    setup_display,
                                    &drv_ref.car_path,
                                    &drv_ref.driver_name,
                                ).or_else(|| {
                                    crate::setup_file::resolve_sto_file(
                                        stint_raw_path,
                                        setup_display,
                                        &s.player_car_path,
                                        &s.car_name,
                                    )
                                });
                                if let Some(ref sto_p) = sto_file_path {
                                    crate::stint_db::reveal_file_in_explorer(sto_p);
                                } else {
                                    let car_path_str = if !drv_ref.car_path.is_empty() {
                                        &drv_ref.car_path
                                    } else {
                                        &s.player_car_path
                                    };
                                    if let Some(car_dir) = crate::setup_file::resolve_car_setups_dir(stint_raw_path, car_path_str, &s.car_name) {
                                        crate::stint_db::open_folder_in_explorer(&car_dir);
                                    }
                                }
                            }
                        }
                        
                        ui.add_space(16.0);
                        ui.label(egui::RichText::new("Track").color(muted).size(ui_size(12.0)));
                        let track_raw = if !stint.track_temp_at_start.is_empty() && stint.track_temp_at_start != "—" {
                            &stint.track_temp_at_start
                        } else {
                            &s.track_temp_raw
                        };
                        ui.label(egui::RichText::new(convert_unit(track_raw, is_metric)).color(white).size(ui_size(12.5)));

                        ui.add_space(16.0);
                        ui.label(egui::RichText::new("Air").color(muted).size(ui_size(12.0)));
                        let air_raw = if !stint.air_temp_at_start.is_empty() && stint.air_temp_at_start != "—" {
                            &stint.air_temp_at_start
                        } else {
                            &s.air_temp_raw
                        };
                        ui.label(egui::RichText::new(convert_unit(air_raw, is_metric)).color(white).size(ui_size(12.5)));
                    });

                    // Rolling Averages Breakdown
                    if !self.settings.active_avg_buckets.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Rolling pace:").color(muted).size(ui_size(12.0)));
                            for &b in &self.settings.active_avg_buckets {
                                let avg_val = stint.avg_first_n(b);
                                let val_str = if avg_val > 0.0 { format_time(avg_val) } else { "—".to_string() };
                                ui.label(egui::RichText::new(format!("Avg {}:", b)).color(muted).size(ui_size(11.5)));
                                ui.label(egui::RichText::new(val_str).color(white).size(ui_size(12.0)).strong());
                                ui.add_space(8.0);
                            }
                        });
                    }

                    ui.add_space(10.0);

                    // Line Graph
                    ui.label(egui::RichText::new("LAP TIME PROGRESSION").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                    ui.add_space(4.0);
                    render_stint_lap_chart(ui, stint, 160.0, &self.settings);

                    ui.add_space(12.0);

                    // --- SECTION: LAP-BY-LAP SPREADSHEET TABLE ---
                    let valid_laps = stint.valid_laps();
                    let numbered_laps = stint.numbered_valid_laps();
                    let table_zoom = chart_zoom_get(ui.ctx(), single_chart_zoom_id(stint), valid_laps.len());
                    let render_lap_log_btns = |ui: &mut egui::Ui, this: &mut WarRoomApp| {
                        if ui.add(egui::Button::new(egui::RichText::new("⚖ Add to Compare").color(white).size(ui_size(11.5))).fill(elevated)).on_hover_text("Add this stint into the Side-by-Side Comparison").clicked() {
                            let slot_entry = StintCompareSlot { car_idx: target_car_idx, stint_number: stint.stint_number };
                            if !this.stint_compare_slots.contains(&slot_entry) {
                                if this.stint_compare_slots.len() >= 3 {
                                    this.stint_compare_slots.pop();
                                }
                                this.stint_compare_slots.push(slot_entry);
                            }
                            this.ensure_compare_slots_populated(s);
                            this.stint_analyzer_tab = StintAnalyzerTab::Compare;
                            this.toast_message = Some((format!("Added S{} to Stint Comparison", stint.stint_number), std::time::Instant::now()));
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Copy Lap Times").color(white).size(ui_size(11.5))).fill(elevated)).clicked() {
                            let tsv = format_laps_column_tsv(stint);
                            ui.output_mut(|o| o.copied_text = tsv);
                            this.toast_message = Some((format!("Copied {} lap times for Excel", valid_laps.len()), std::time::Instant::now()));
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Copy Spreadsheet (TSV)").color(egui::Color32::BLACK).size(ui_size(11.5)).strong()).fill(primary)).clicked() {
                            let tsv = format_stint_laps_spreadsheet_tsv(stint);
                            ui.output_mut(|o| o.copied_text = tsv);
                            this.toast_message = Some((format!("Copied {} laps spreadsheet for Excel", valid_laps.len()), std::time::Instant::now()));
                        }
                    };

                    if ui.available_width() >= 640.0 * col_scale {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("LAP-BY-LAP LOG").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                render_lap_log_btns(ui, self);
                            });
                        });
                    } else {
                        ui.label(egui::RichText::new("LAP-BY-LAP LOG").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            render_lap_log_btns(ui, self);
                        });
                    }
                    ui.add_space(4.0);

                    if !valid_laps.is_empty() {
                        let mut sum_lap_times = 0.0;

                        let (table_bg, table_stroke) = if self.settings.is_dark_theme() {
                            (egui::Color32::from_rgb(14, 17, 23), egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10))
                        } else {
                            (self.settings.panel_color(), self.settings.divider_color())
                        };

                        egui::Frame::none()
                            .fill(table_bg)
                            .stroke(egui::Stroke::new(1.0, table_stroke))
                            .rounding(egui::Rounding::same(10.0))
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                TableBuilder::new(ui)
                                    .striped(true)
                                    .resizable(true)
                                    .vscroll(false)
                                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                                    .column(Column::initial(95.0 * col_scale))  // Stint Lap
                                    .column(Column::initial(95.0 * col_scale))  // Lap
                                    .column(Column::initial(130.0 * col_scale)) // Lap Time
                                    .column(Column::initial(140.0 * col_scale)) // Avg Lap Time
                                    .column(Column::remainder().at_least(95.0 * col_scale)) // Action
                                    .header(row_h, |mut header| {
                                        header.col(|ui| { ui.label(egui::RichText::new("Stint Lap").color(muted).size(ui_size(11.5))); });
                                        header.col(|ui| { ui.label(egui::RichText::new("Session Lap").color(muted).size(ui_size(11.5))); });
                                        header.col(|ui| { ui.label(egui::RichText::new("Lap Time").color(muted).size(ui_size(11.5))); });
                                        header.col(|ui| { ui.label(egui::RichText::new("Running Avg").color(muted).size(ui_size(11.5))); });
                                        header.col(|ui| { ui.label(egui::RichText::new("Action").color(muted).size(ui_size(11.5))); });
                                    })
                                    .body(|mut body| {
                                        let min_t = valid_laps.iter().cloned().fold(f32::INFINITY, f32::min);
                                        for (i, &(overall_lap, t)) in numbered_laps.iter().enumerate() {
                                            sum_lap_times += t;
                                            let cum_avg = sum_lap_times / (i + 1) as f32;
                                            let is_fast = (t - min_t).abs() < 0.0001;

                                            // Graph zoom: only list laps inside the zoomed window (running avg stays cumulative)
                                            if let Some((z_lo, z_hi)) = table_zoom {
                                                if i < z_lo || i > z_hi {
                                                    continue;
                                                }
                                            }

                                            body.row(row_h, |mut row| {
                                                row.col(|ui| {
                                                    let resp = ui.selectable_label(false, egui::RichText::new(format!("L{}", i + 1)).color(white).size(ui_size(12.5)));
                                                    if resp.clicked() {
                                                        ui.output_mut(|o| o.copied_text = format!("{}", i + 1));
                                                        self.toast_message = Some((format!("Copied Stint Lap {}", i + 1), std::time::Instant::now()));
                                                    }
                                                });

                                                row.col(|ui| {
                                                    let resp = ui.selectable_label(false, egui::RichText::new(format!("{}", overall_lap)).color(muted).size(ui_size(12.5)));
                                                    if resp.clicked() {
                                                        ui.output_mut(|o| o.copied_text = format!("{}", overall_lap));
                                                        self.toast_message = Some((format!("Copied Lap {}", overall_lap), std::time::Instant::now()));
                                                    }
                                                });

                                                row.col(|ui| {
                                                    let time_text = format_time(t);
                                                    let col = if is_fast { green } else { white };
                                                    let resp = ui.selectable_label(false, egui::RichText::new(time_text).color(col).strong().size(ui_size(12.5)));
                                                    if resp.clicked() {
                                                        ui.output_mut(|o| o.copied_text = format!("{:.3}", t));
                                                        self.toast_message = Some((format!("Copied Lap Time {:.3}", t), std::time::Instant::now()));
                                                    }
                                                });

                                                row.col(|ui| {
                                                    let avg_text = format_time(cum_avg);
                                                    let resp = ui.selectable_label(false, egui::RichText::new(avg_text).color(muted).size(ui_size(12.5)));
                                                    if resp.clicked() {
                                                        ui.output_mut(|o| o.copied_text = format!("{:.3}", cum_avg));
                                                        self.toast_message = Some((format!("Copied Avg Lap Time {:.3}", cum_avg), std::time::Instant::now()));
                                                    }
                                                });

                                                row.col(|ui| {
                                                    if ui.add(egui::Button::new(egui::RichText::new("Copy row").color(muted).size(ui_size(11.0))).fill(elevated)).clicked() {
                                                        let row_tsv = format!("{}\t{}\t{:.3}\t{:.3}", i + 1, overall_lap, t, cum_avg);
                                                        ui.output_mut(|o| o.copied_text = row_tsv);
                                                        self.toast_message = Some((format!("Copied Lap {} row for Excel", i + 1), std::time::Instant::now()));
                                                    }
                                                });
                                            });
                                        }
                                    });
                            });
                    }

                    ui.add_space(12.0);

                    // --- SECTION: 4-CORNER POST-STINT TIRE DATA ---
                    let empty_tires = StintTireSet::default();
                    let stint_has_tires = stint.tires.has_data && stint.laps_completed > 0;
                    let stint_tires = if stint_has_tires {
                        &stint.tires
                    } else {
                        &empty_tires
                    };

                    let header_lbl = if stint_has_tires {
                        "POST-STINT TIRES & EXPORT"
                    } else {
                        "POST-STINT TIRES · NO PIT SERVICE"
                    };

                    let render_tire_export_btns = |ui: &mut egui::Ui, this: &mut WarRoomApp| {
                        if stint_has_tires {
                            if ui.add(egui::Button::new(egui::RichText::new("Copy Temps").color(white).size(ui_size(11.0))).fill(elevated)).clicked() {
                                let tsv = format_temps_excel_tsv(stint_tires, is_metric);
                                ui.output_mut(|o| o.copied_text = tsv);
                                this.toast_message = Some(("Copied 4-Corner Temps for Excel".to_string(), std::time::Instant::now()));
                            }
                            if ui.add(egui::Button::new(egui::RichText::new("Copy Wear").color(white).size(ui_size(11.0))).fill(elevated)).clicked() {
                                let tsv = format_wear_excel_tsv(stint_tires);
                                ui.output_mut(|o| o.copied_text = tsv);
                                this.toast_message = Some(("Copied 4-Corner Wear for Excel".to_string(), std::time::Instant::now()));
                            }
                            if ui.add(egui::Button::new(egui::RichText::new("Copy 4-Tire Table").color(white).size(ui_size(11.0))).fill(elevated)).clicked() {
                                let tsv = format_tires_excel_tsv(stint_tires, is_metric);
                                ui.output_mut(|o| o.copied_text = tsv);
                                this.toast_message = Some(("Copied 4-Corner Tires Table for Excel".to_string(), std::time::Instant::now()));
                            }
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Copy Full Stint").color(white).size(ui_size(11.0))).fill(elevated)).clicked() {
                            let tsv = format_full_stint_excel_tsv(stint, &this.settings.active_avg_buckets, is_metric);
                            ui.output_mut(|o| o.copied_text = tsv);
                            this.toast_message = Some((format!("Copied Stint S{} Full Log for Excel", stint.stint_number), std::time::Instant::now()));
                        }
                        if ui.add(
                            egui::Button::new(egui::RichText::new("📸 Copy Discord Image").color(egui::Color32::BLACK).size(ui_size(11.0)).strong()).fill(primary)
                        ).on_hover_text("Copy Stint S{} summary graphic card to clipboard for Discord (Ctrl+V)").clicked() {
                            let single_entry = [discord_card::DiscordStintEntry {
                                slot_label: None,
                                driver_name: &drv_ref.driver_name,
                                car_num: &drv_ref.car_num,
                                setup_name: single_setup_display,
                                is_player: target_car_idx == s.player_car_idx,
                                stint,
                                accent_rgb: [primary.r(), primary.g(), primary.b()],
                            }];
                            match discord_card::render_discord_stint_card(&single_entry, s, &this.settings)
                                .and_then(|img| discord_card::copy_rgba_image_to_clipboard(&img))
                            {
                                Ok(()) => {
                                    this.toast_message = Some((format!("📸 Copied Stint S{} image — press Ctrl+V in Discord!", stint.stint_number), std::time::Instant::now()));
                                }
                                Err(err) => {
                                    this.toast_message = Some((format!("⚠ Image copy failed: {}", err), std::time::Instant::now()));
                                }
                            }
                        }
                    };

                    let tire_bar_min_w = if stint_has_tires { 820.0 } else { 560.0 } * col_scale;
                    if ui.available_width() >= tire_bar_min_w {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(header_lbl).color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                render_tire_export_btns(ui, self);
                            });
                        });
                    } else {
                        ui.label(egui::RichText::new(header_lbl).color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            render_tire_export_btns(ui, self);
                        });
                    }
                    ui.add_space(6.0);

                    // 4 Visual Tire Cards
                    ui.columns(2, |tire_cols| {
                        tire_cols[0].vertical(|ui| {
                            render_tire_corner_card(ui, "LF · Left Front", &stint_tires.lf, is_metric, &self.settings);
                            ui.add_space(6.0);
                            render_tire_corner_card(ui, "LR · Left Rear", &stint_tires.lr, is_metric, &self.settings);
                        });
                        tire_cols[1].vertical(|ui| {
                            render_tire_corner_card(ui, "RF · Right Front", &stint_tires.rf, is_metric, &self.settings);
                            ui.add_space(6.0);
                            render_tire_corner_card(ui, "RR · Right Rear", &stint_tires.rr, is_metric, &self.settings);
                        });
                    });

                    ui.add_space(12.0);

                    // Notes Section
                    ui.label(egui::RichText::new("DRIVER & ENGINEER NOTES").color(muted).size(ui_size(11.0)).extra_letter_spacing(0.8));
                    ui.add_space(4.0);
                    let mut notes_buf = stint.notes.clone();
                    if ui.add(
                        egui::TextEdit::multiline(&mut notes_buf)
                            .hint_text("Type setup adjustments, driver feedback, tire pressure changes, or run notes for this stint...")
                            .desired_rows(3)
                            .desired_width(ui.available_width())
                    ).changed() {
                        updated_notes = Some((stint.stint_number, notes_buf));
                    }
                });
            }
        });

        if !is_compare {
            if let Some((s_num, new_notes)) = updated_notes {
                let mut saved_id_to_update = String::new();
                if let Ok(mut state_guard) = self.state.lock() {
                    if let Some(drv) = state_guard.drivers.get_mut(&target_car_idx) {
                        if let Some(st) = drv.stints.iter_mut().find(|st| st.stint_number == s_num) {
                            st.notes = new_notes.clone();
                            saved_id_to_update = st.saved_id.clone();
                        }
                    }
                }
                if !saved_id_to_update.is_empty() {
                    if let Some(rec) = self.stint_db.records.iter_mut().find(|r| r.id == saved_id_to_update) {
                        rec.stint.notes = new_notes;
                        self.stint_db.mark_dirty();
                        self.stint_db.save();
                    }
                }
            }
            if let Some((car_idx, s_num, dest)) = updated_setup_path {
                let new_name = self.apply_saved_stint_setup(car_idx, s_num, &dest);
                self.toast_message = Some((
                    format!("💾 Saved setup as '{}.sto'!", new_name),
                    std::time::Instant::now(),
                ));
            }
        }

        if !is_open || close_modal {
            self.show_stint_analyzer_modal = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_stint_with_laps(num: i32, count: usize) -> StintData {
        let mut lap_times = Vec::with_capacity(count);
        let mut lap_numbers = Vec::with_capacity(count);
        for i in 0..count {
            lap_times.push(30.0 + (i as f32) * 0.1);
            lap_numbers.push((i + 1) as i32);
        }
        StintData {
            stint_number: num,
            start_lap: 0,
            end_lap: count as i32,
            out_lap_completed: true,
            laps_completed: count as i32,
            lap_times,
            lap_numbers,
            last_lap: 30.0 + (count.saturating_sub(1) as f32) * 0.1,
            fast_lap: 30.0,
            is_active: false,
            setup_name: "Baseline".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_single_and_compare_chart_drag_zoom_commits_on_release() {
        let ctx = egui::Context::default();
        let settings = crate::settings::AppSettings::default();
        let stint_a = sample_stint_with_laps(1, 20);
        let stint_b = sample_stint_with_laps(2, 20);
        let single_id = single_chart_zoom_id(&stint_a);
        let compare_entries = vec![
            (&stint_a, "S1".to_string(), egui::Color32::from_rgb(0, 210, 255)),
            (&stint_b, "S2".to_string(), egui::Color32::from_rgb(255, 175, 40)),
        ];
        let compare_id = compare_chart_zoom_id(compare_entries.iter().map(|(st, _, _)| *st));

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 800.0));

        // Frame 1: initial layout pass
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_stint_lap_chart(ui, &stint_a, 160.0, &settings);
                render_multi_stint_lap_chart(ui, &compare_entries, 180.0, &settings);
            });
        });
        assert_eq!(chart_zoom_get(&ctx, single_id, 20), None);
        assert_eq!(chart_zoom_get(&ctx, compare_id, 20), None);

        // Drag on single stint chart (around y = 90, x = 200 -> 600)
        let start_pos = egui::pos2(200.0, 90.0);
        let mid_pos = egui::pos2(420.0, 90.0);
        let end_pos = egui::pos2(600.0, 90.0);

        raw.events = vec![
            egui::Event::PointerMoved(start_pos),
            egui::Event::PointerButton {
                pos: start_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_stint_lap_chart(ui, &stint_a, 160.0, &settings);
            });
        });

        raw.events = vec![egui::Event::PointerMoved(mid_pos)];
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_stint_lap_chart(ui, &stint_a, 160.0, &settings);
            });
        });

        raw.events = vec![
            egui::Event::PointerMoved(end_pos),
            egui::Event::PointerButton {
                pos: end_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_stint_lap_chart(ui, &stint_a, 160.0, &settings);
            });
        });

        let zoomed_single = chart_zoom_get(&ctx, single_id, 20);
        assert!(
            zoomed_single.is_some(),
            "Expected single stint chart zoom range to commit on mouse release"
        );
        let (lo, hi) = zoomed_single.unwrap();
        assert!(lo > 0 && hi < 19 && hi > lo, "Unexpected zoom bounds: ({}, {})", lo, hi);

        // Drag on compare chart as well
        let cmp_start = egui::pos2(250.0, 90.0);
        let cmp_end = egui::pos2(700.0, 90.0);
        raw.events = vec![
            egui::Event::PointerMoved(cmp_start),
            egui::Event::PointerButton {
                pos: cmp_start,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_multi_stint_lap_chart(ui, &compare_entries, 180.0, &settings);
            });
        });
        raw.events = vec![
            egui::Event::PointerMoved(cmp_end),
            egui::Event::PointerButton {
                pos: cmp_end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let _ = ctx.run(raw.clone(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_multi_stint_lap_chart(ui, &compare_entries, 180.0, &settings);
            });
        });

        let zoomed_cmp = chart_zoom_get(&ctx, compare_id, 20);
        assert!(
            zoomed_cmp.is_some(),
            "Expected compare chart zoom range to commit on mouse release"
        );
    }

    #[test]
    fn test_saved_setup_persists_across_unchanged_yaml_poll() {
        let mut state = WarRoomState::default();
        let yaml = r#"
WeekendInfo:
  TrackDisplayName: Charlotte Motor Speedway
  TrackLength: 1.50 mi
  SessionID: 100
  SubSessionID: 200
DriverInfo:
  DriverCarIdx: 0
  DriverSetupName: setups\nascar\baseline.sto
  Drivers:
    - CarIdx: 0
      UserName: Test Driver
      CarNumber: "24"
      CarScreenName: NASCAR Cup Next Gen Chevrolet
      CarPath: stockcars\chevycamarozl12022
"#;
        crate::telemetry::parse_iracing_session_yaml(yaml, &mut state);
        assert_eq!(state.player_setup_name, "Baseline");

        // User saves/renames the setup to "Charlotte_Q_Run1.sto"
        state.player_setup_name = "Charlotte_Q_Run1".to_string();
        state.player_raw_setup_path = r"C:\Setups\stockcars\chevycamarozl12022\Charlotte_Q_Run1.sto".to_string();
        if let Some(drv) = state.drivers.get_mut(&0) {
            drv.setup_name = "Charlotte_Q_Run1".to_string();
            drv.raw_setup_path = state.player_raw_setup_path.clone();
            let mut st = sample_stint_with_laps(1, 5);
            st.setup_name = "Charlotte_Q_Run1".to_string();
            st.raw_setup_path = state.player_raw_setup_path.clone();
            drv.stints.push(st);
        }

        // Subsequent 1Hz YAML poll arrives with the same unchanged DriverSetupName
        crate::telemetry::parse_iracing_session_yaml(yaml, &mut state);
        assert_eq!(state.player_setup_name, "Charlotte_Q_Run1");
        let drv = state.drivers.get(&0).unwrap();
        assert_eq!(drv.setup_name, "Charlotte_Q_Run1");
        assert_eq!(drv.stints[0].setup_name, "Charlotte_Q_Run1");
    }
}
