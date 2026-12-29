//! Porcelain Instrument UI: 128px orb, centered hover capsule, and 360x300 details panel.
//! Coordinates follow the previous QML layout pixel-for-pixel.

use crate::platform::{capsule_hit, orb_hit, work_area_for_point};
use crate::state::{AppState, SharedState};
use egui::{
    Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    epaint::PathShape, epaint::PathStroke,
    epaint::text::{FontTweak, HintingTarget, SmoothHinting},
    pos2, vec2,
    text::{FontData, FontDefinitions, FontFamily, LayoutJob, TextFormat},
};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(((hex >> 16) & 0xff) as u8, ((hex >> 8) & 0xff) as u8, (hex & 0xff) as u8)
}

fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
        alpha,
    )
}

const C_SURFACE_ORB_HI: u32 = 0xF9FBF7;
const C_SURFACE_ORB_MID: u32 = 0xEEF3EC;
const C_SURFACE_ORB_LO: u32 = 0xDEE8DE;
const C_PANEL: u32 = 0xF4F7F2;
const C_HEADER: u32 = 0xEBF1EA;
const C_INSET: u32 = 0xE8F0E8;
const C_HIGHLIGHT: u32 = 0xFFFFFF;
const C_BORDER_OUTER: u32 = 0x7E9486;
const C_BORDER_PANEL: u32 = 0xC3D2C6;
const C_BORDER_DIVIDER: u32 = 0xD4DFD5;
const C_BORDER_DISABLED: u32 = 0xB4C5B8;
const C_TEXT_PRIMARY: u32 = 0x1C2E26;
const C_TEXT_SECONDARY: u32 = 0x52665B;
const C_TEXT_MUTED: u32 = 0x5B6F64;
const C_TEXT_ACCENT: u32 = 0x247548;
const C_TEXT_WARN: u32 = 0x9B5A0C;
const C_TEXT_DANGER: u32 = 0xAE3A34;
const C_TEXT_ON_SOLID: u32 = 0xF7FBF8;
const C_DISABLED_TEXT: u32 = 0x3D5147;
const C_TRACK: u32 = 0xD3E0D5;
const C_PROGRESS_NORMAL: u32 = 0x2E8B57;
const C_PROGRESS_WARN: u32 = 0xA6640C;
const C_PROGRESS_LOW: u32 = 0xB84038;
const C_PROGRESS_ERROR: u32 = 0x667C6D;
const C_SHADOW: u32 = 0x526A5D;
const C_BTN_PRIMARY: u32 = 0x247548;
const C_BTN_PRIMARY_HOVER: u32 = 0x1C633D;
const C_BTN_PRIMARY_PRESSED: u32 = 0x165031;
const C_BTN_DISABLED: u32 = 0xC6D6C9;
const C_CLOSE_HOVER: u32 = 0xE4ECE4;

const F_UI_REG: &str = "quota_ui_reg";
const F_UI_BOLD: &str = "quota_ui_bold";
const F_NUM_REG: &str = "quota_num_reg";
const F_NUM_BOLD: &str = "quota_num_bold";

pub fn setup_fonts(ctx: &egui::Context) {
    let mut defs = ctx.fonts(|f| f.definitions().clone());
    // Sharper glyph rasterization: horizontal grid-fitting for crisp stems and
    // no sub-pixel binning (egui docs: binning "leads to text looking more blurry").
    let tweak = FontTweak {
        hinting: Some(true),
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: false,
            symmetric_rendering: true,
            preserve_linear_metrics: false,
        }),
        subpixel_binning: Some(false),
        ..Default::default()
    };
    let add = |defs: &mut FontDefinitions, key: &str, path: &str, index: u32| {
        if let Ok(bytes) = std::fs::read(path) {
            let data = FontData::from_blob(Arc::new(bytes), index).tweak(tweak.clone());
            defs.font_data.insert(key.into(), Arc::new(data));
        }
    };
    let fonts = "C:/Windows/Fonts";
    add(&mut defs, F_UI_REG, &format!("{fonts}/msyh.ttc"), 0);
    add(&mut defs, F_UI_BOLD, &format!("{fonts}/msyhbd.ttc"), 0);
    add(&mut defs, F_NUM_REG, &format!("{fonts}/segoeui.ttf"), 0);
    add(&mut defs, F_NUM_BOLD, &format!("{fonts}/segoeuib.ttf"), 0);

    defs.families.insert(
        FontFamily::Name(F_UI_REG.into()),
        vec![F_UI_REG.into(), F_NUM_REG.into()],
    );
    defs.families.insert(
        FontFamily::Name(F_UI_BOLD.into()),
        vec![F_UI_BOLD.into(), F_NUM_BOLD.into()],
    );
    defs.families.insert(
        FontFamily::Name(F_NUM_REG.into()),
        vec![F_NUM_REG.into(), F_UI_REG.into()],
    );
    defs.families.insert(
        FontFamily::Name(F_NUM_BOLD.into()),
        vec![F_NUM_BOLD.into(), F_UI_BOLD.into()],
    );
    if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, F_UI_REG.into());
    }
    ctx.set_fonts(defs);
}

fn ui_reg(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(F_UI_REG.into()))
}
fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(F_UI_BOLD.into()))
}
fn num_reg(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(F_NUM_REG.into()))
}
fn num_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(F_NUM_BOLD.into()))
}

pub struct UiState {
    pub expanded: bool,
    pub expand_alpha: f32,
    pub hover_orb: bool,
    pub hover_capsule: bool,
    pub press_active: bool,
    pub drag_started: bool,
    pub press_client: Option<(f32, f32)>,
    pub hover_since: Option<Instant>,
    pub leave_since: Option<Instant>,
    pub transition_since: Option<Instant>,
    pub transition_from: f32,
    pub transition_to: f32,
    pub cooldown_until: Option<Instant>,
    pub drag_watchdog: Option<Instant>,
    pub details_pos: Option<(i32, i32)>,
    pub last_orb_pos: Option<(i32, i32)>,
    pub btn_hover_refresh: bool,
    pub btn_hover_send: bool,
    pub btn_hover_close: bool,
    pub btn_pressed_refresh: bool,
    pub btn_pressed_send: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            expanded: false,
            expand_alpha: 0.0,
            hover_orb: false,
            hover_capsule: false,
            press_active: false,
            drag_started: false,
            press_client: None,
            hover_since: None,
            leave_since: None,
            transition_since: None,
            transition_from: 0.0,
            transition_to: 0.0,
            cooldown_until: None,
            drag_watchdog: None,
            details_pos: None,
            last_orb_pos: None,
            btn_hover_refresh: false,
            btn_hover_send: false,
            btn_hover_close: false,
            btn_pressed_refresh: false,
            btn_pressed_send: false,
        }
    }
}

impl UiState {
    pub fn transition_to(&mut self, target: f32, now: Instant) {
        if (self.transition_to - target).abs() < f32::EPSILON {
            return;
        }
        self.transition_from = self.expand_alpha;
        self.transition_to = target;
        self.transition_since = Some(now);
    }

    fn update_animation(&mut self, now: Instant) {
        if let Some(start) = self.transition_since {
            let duration = if self.transition_to > self.transition_from {
                Duration::from_millis(200)
            } else {
                Duration::from_millis(160)
            };
            let t = (now.duration_since(start).as_secs_f32() * 1000.0 / duration.as_secs_f32()).clamp(0.0, 1.0);
            let eased = if self.transition_to > self.transition_from {
                1.0 - (1.0 - t).powi(3) // OutCubic
            } else {
                1.0 - t.powi(3) // InCubic inverse of InCubic fade-out: alpha goes 1 -> 0 smoothly
            };
            self.expand_alpha = self.transition_from + (self.transition_to - self.transition_from) * eased;
            if t >= 1.0 {
                self.expand_alpha = self.transition_to;
                self.transition_since = None;
            }
        }
    }

    /// Updates hover/expand/collapse state machine from the true global cursor position,
    /// which keeps working even when the cursor moves over HTTRANSPARENT regions.
    pub fn tick(&mut self, cursor: Option<(f32, f32)>, details_open: bool, now: Instant) {
        let (hx, hy) = cursor.unwrap_or((-9999.0, -9999.0));
        self.hover_orb = orb_hit(hx, hy);
        self.hover_capsule = self.expand_alpha > 0.02 && capsule_hit(hx, hy);
        let any_hover = self.hover_orb || self.hover_capsule;
        let cooling = self.cooldown_until.is_some_and(|t| now < t);
        let dragging = self.drag_watchdog.is_some_and(|t| now < t) && self.drag_started;

        if details_open {
            self.expanded = false;
            self.hover_since = None;
            self.leave_since = None;
        } else if dragging || cooling {
            self.expanded = false;
            self.hover_since = None;
            self.leave_since = None;
        } else if any_hover {
            self.leave_since = None;
            if self.hover_since.is_none() {
                self.hover_since = Some(now);
            }
            if self.hover_since.is_some_and(|t| now.duration_since(t) >= Duration::from_millis(160)) {
                self.expanded = true;
            }
        } else {
            self.hover_since = None;
            if self.expanded && self.leave_since.is_none() {
                self.leave_since = Some(now);
            }
            if self.leave_since.is_some_and(|t| now.duration_since(t) >= Duration::from_millis(260)) {
                self.expanded = false;
            }
        }
        if !dragging && self.drag_watchdog.is_some_and(|t| now >= t) {
            self.drag_watchdog = None;
            self.drag_started = false;
            self.press_active = false;
        }
        self.transition_to(if self.expanded { 1.0 } else { 0.0 }, now);
        self.update_animation(now);
    }
}

pub fn status_color(state: &AppState) -> Color32 {
    rgb(match state.status_color_key() {
        "progressNormal" => C_PROGRESS_NORMAL,
        "progressWarn" => C_PROGRESS_WARN,
        "progressLow" => C_PROGRESS_LOW,
        _ => C_PROGRESS_ERROR,
    })
}

pub fn percent_color(state: &AppState) -> Color32 {
    rgb(match state.percent_color_key() {
        "textMuted" => C_TEXT_MUTED,
        "textWarn" => C_TEXT_WARN,
        "textDanger" => C_TEXT_DANGER,
        _ => C_TEXT_ACCENT,
    })
}

fn sample_gradient(stops: &[(f32, u32)], t: f32) -> Color32 {
    if t <= stops[0].0 {
        return rgb(stops[0].1);
    }
    for pair in stops.windows(2) {
        if t <= pair[1].0 {
            let k = (t - pair[0].0) / (pair[1].0 - pair[0].0);
            let a = rgb(pair[0].1).to_array();
            let b = rgb(pair[1].1).to_array();
            let mix = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * k).round() as u8;
            return Color32::from_rgb(mix(0), mix(1), mix(2));
        }
    }
    rgb(stops[stops.len() - 1].1)
}


fn gradient_color_at(stops: &[(f32, u32)], rect: Rect, y: f32, alpha: u8) -> Color32 {
    let t = ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    rgba_from(sample_gradient(stops, t), alpha)
}

/// Vertical-gradient rounded rect rendered as a vertex-colored triangle fan,
/// so edges get egui's analytic anti-aliasing instead of strip quantization.
fn paint_gradient_round_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    stops: &[(f32, u32)],
    border: Color32,
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let a = (255.0 * alpha).clamp(0.0, 255.0) as u8;
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let corner_centers = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32, 0.0),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0, 90.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0, 180.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0, 270.0),
    ];
    let mut mesh = Mesh::default();
    let center_idx = mesh.vertices.len() as u32;
    let mid_y = rect.center().y;
    mesh.colored_vertex(rect.center(), gradient_color_at(stops, rect, mid_y, a));
    let seg = 16;
    let mut prev: Option<u32> = None;
    // Walk the perimeter starting from the top-left corner so edges connect.
    for (c, a0, a1) in [
        corner_centers[3],
        corner_centers[0],
        corner_centers[1],
        corner_centers[2],
    ] {
        for i in 0..=seg {
            let ang = (a0 + (a1 - a0) * i as f32 / seg as f32).to_radians();
            let p = pos2(c.x + r * ang.cos(), c.y + r * ang.sin());
            let idx = mesh.vertices.len() as u32;
            mesh.colored_vertex(p, gradient_color_at(stops, rect, p.y, a));
            if let Some(prev) = prev {
                mesh.add_triangle(center_idx, prev, idx);
            }
            prev = Some(idx);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, r, Stroke::new(1.0, rgba_from(border, a)), StrokeKind::Middle);
}

fn rgba_from(color: Color32, alpha: u8) -> Color32 {
    let c = color.to_array();
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha)
}

fn paint_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start_deg: f32,
    end_deg: f32,
    width: f32,
    color: Color32,
) {
    let steps = ((end_deg - start_deg).abs() / 2.0).ceil().max(2.0) as usize;
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let deg = start_deg + (end_deg - start_deg) * (i as f32 / steps as f32);
        let rad = deg.to_radians();
        points.push(pos2(center.x + radius * rad.cos(), center.y + radius * rad.sin()));
    }
    // Round caps via small discs, matching Canvas lineCap = "round".
    if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) {
        painter.circle_filled(first, width * 0.5, color);
        painter.circle_filled(last, width * 0.5, color);
    }
    painter.add(PathShape::line(points, PathStroke::new(width, color)));
}

fn paint_dashed_ring(painter: &Painter, center: Pos2, radius: f32, width: f32, color: Color32) {
    // 4px on / 4px off along circumference
    let circumference = std::f32::consts::TAU * radius;
    let dash_count = (circumference / 8.0).round() as i32;
    let step = 360.0 / dash_count as f32;
    for i in 0..dash_count {
        let start = -90.0 + i as f32 * step;
        let end = start + step * 0.5;
        let a = start.to_radians();
        let b = end.to_radians();
        painter.line_segment(
            [
                pos2(center.x + radius * a.cos(), center.y + radius * a.sin()),
                pos2(center.x + radius * b.cos(), center.y + radius * b.sin()),
            ],
            Stroke::new(width, color),
        );
    }
}

fn paint_baseline_galley(ctx: &egui::Context, painter: &Painter, center_x: f32, baseline_y: f32, job: LayoutJob) {
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let ascent = galley
        .rows
        .first()
        .and_then(|r| r.glyphs.first())
        .map(|g| g.pos.y)
        .unwrap_or(galley.size().y * 0.78);
    let x = center_x - galley.size().x * 0.5;
    painter.galley(pos2(x, baseline_y - ascent), galley, Color32::WHITE);
}

/// Positions a centered galley by its TOP edge (mirrors QML `Text { y: ... }`).
fn paint_top_galley(ctx: &egui::Context, painter: &Painter, center_x: f32, top_y: f32, job: LayoutJob) {
    let galley = ctx.fonts_mut(|f| f.layout_job(job));
    let x = center_x - galley.size().x * 0.5;
    painter.galley(pos2(x, top_y), galley, Color32::WHITE);
}

fn run(job: &mut LayoutJob, text: &str, font: FontId, color: Color32, leading: f32, spacing: f32) {
    job.append(
        text,
        leading,
        TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
}

const ORB_GRADIENT: &[(f32, u32)] = &[
    (0.0, C_SURFACE_ORB_HI),
    (0.52, C_SURFACE_ORB_MID),
    (1.0, C_SURFACE_ORB_LO),
];

fn paint_orb(ctx: &egui::Context, painter: &Painter, state: &AppState) {
    let shadow = rgb(C_SHADOW);
    painter.circle_filled(pos2(70.0, 74.0), 66.0, rgba_from(shadow, 20));
    painter.circle_filled(pos2(70.0, 72.0), 68.0, rgba_from(shadow, 10));

    let orb_rect = Rect::from_min_size(pos2(6.0, 6.0), vec2(128.0, 128.0));
    paint_gradient_round_rect(painter, orb_rect, 64.0, ORB_GRADIENT, rgb(C_BORDER_OUTER), 1.0);

    painter.circle_stroke(pos2(70.0, 70.0), 55.0, Stroke::new(1.0, rgba(C_HIGHLIGHT, 166)));
    painter.rect_filled(
        Rect::from_min_size(pos2(40.0, 20.0), vec2(60.0, 16.0)),
        8.0,
        rgba(C_HIGHLIGHT, 115),
    );

    let center = pos2(70.0, 70.0);
    paint_arc(painter, center, 57.0, 0.0, 360.0, 3.5, rgb(C_TRACK));
    paint_arc(painter, center, 53.8, 0.0, 360.0, 1.0, rgba(C_HIGHLIGHT, 140));
    if state.read_failed {
        paint_dashed_ring(painter, center, 57.0, 3.0, rgb(C_PROGRESS_ERROR));
    } else if state.remaining > 0 {
        let color = status_color(state);
        let end = -90.0 + 360.0 * state.remaining as f32 / 100.0;
        paint_arc(painter, center, 57.0, -90.0, end, 3.5, color);
        let rad = end.to_radians();
        painter.circle_filled(pos2(center.x + 57.0 * rad.cos(), center.y + 57.0 * rad.sin()), 2.5, color);
    }

    let failed = state.read_failed || (state.is_refreshing && !state.has_usage);
    let low = !state.read_failed && state.remaining < 30;
    let mut job = LayoutJob::default();
    if failed {
        run(&mut job, "--", num_bold(26.0), rgb(C_TEXT_MUTED), 0.0, 0.0);
    } else {
        run(&mut job, &state.remaining.to_string(), num_bold(30.0), percent_color(state), 0.0, 0.0);
        run(&mut job, "%", num_reg(16.0), rgb(C_TEXT_SECONDARY), 2.0, 0.0);
    }
    paint_baseline_galley(ctx, painter, 70.0, 46.0, job);

    let mut job = LayoutJob::default();
    run(&mut job, "剩余额度", ui_reg(11.0), rgb(C_TEXT_SECONDARY), 0.0, 0.5);
    paint_baseline_galley(ctx, painter, 70.0, 63.0, job);

    painter.line_segment([pos2(55.0, 71.0), pos2(73.0, 71.0)], Stroke::new(1.0, rgb(C_BORDER_DIVIDER)));

    let mut job = LayoutJob::default();
    let countdown = if failed { "--:--" } else { &state.countdown };
    let cd_galley = ctx.fonts_mut(|f| f.layout_no_wrap("00:00".to_string(), num_bold(16.0), Color32::WHITE));
    let cd_advance = cd_galley.size().x;
    run(&mut job, countdown, num_bold(16.0), if failed { rgb(C_TEXT_MUTED) } else { rgb(C_TEXT_PRIMARY) }, 0.0, 0.0);
    // Pin countdown column width so "后重置" never jitters.
    let current_w = ctx.fonts_mut(|f| f.layout_no_wrap(countdown.to_string(), num_bold(16.0), Color32::WHITE)).size().x;
    run(&mut job, "后重置", ui_reg(11.0), rgb(C_TEXT_SECONDARY), 5.0 + (cd_advance - current_w).max(0.0), 0.0);
    paint_baseline_galley(ctx, painter, 70.0, 86.0, job);

    let mut job = LayoutJob::default();
    if state.read_failed {
        run(&mut job, "读取失败", ui_bold(11.0), rgb(C_TEXT_DANGER), 0.0, 0.0);
    } else if !state.has_usage {
        run(&mut job, "读取中", ui_bold(11.0), rgb(C_TEXT_SECONDARY), 0.0, 0.0);
    } else {
        let reset = state.reset_label.strip_prefix("重置 ").unwrap_or(&state.reset_label);
        run(&mut job, reset, num_reg(11.0), rgb(C_TEXT_ACCENT), 0.0, 0.0);
    }
    paint_baseline_galley(ctx, painter, 70.0, 103.0, job);
    let _ = low;
}

fn paint_capsule(ctx: &egui::Context, painter: &Painter, state: &AppState, alpha: f32) {
    if alpha <= 0.005 {
        return;
    }
    let a = (255.0 * alpha).clamp(0.0, 255.0) as u8;
    let shadow = rgba_from(rgb(C_SHADOW), (20.0 * alpha) as u8);
    painter.rect_filled(Rect::from_min_size(pos2(142.0, 34.0), vec2(216.0, 80.0)), 40.0, shadow);
    paint_gradient_round_rect(
        painter,
        Rect::from_min_size(pos2(140.0, 30.0), vec2(216.0, 80.0)),
        40.0,
        ORB_GRADIENT,
        rgb(C_BORDER_OUTER),
        alpha,
    );
    painter.rect_filled(Rect::from_min_size(pos2(180.0, 31.0), vec2(136.0, 1.0)), 0.0, rgba(C_HIGHLIGHT, (179.0 * alpha) as u8));
    painter.rect_filled(Rect::from_min_size(pos2(248.0, 48.0), vec2(1.0, 44.0)), 0.0, rgba_from(rgb(C_BORDER_DIVIDER), a));

    let left_cx = 140.0 + 16.0 + 46.0;
    let right_cx = 140.0 + 108.0 + 46.0;

    painter.text(
        pos2(left_cx, 16.0 + 30.0),
        Align2::CENTER_TOP,
        "剩余额度",
        ui_reg(10.0),
        rgba_from(rgb(C_TEXT_MUTED), a),
    );
    let mut job = LayoutJob::default();
    let pct = if state.read_failed { "--" } else { &state.remaining.to_string() };
    run(&mut job, pct, num_bold(22.0), percent_color(state), 0.0, 0.0);
    run(&mut job, "%", num_bold(12.0), percent_color(state), 1.0, 0.0);
    // QML: pctGroup y: 32 inside the capsule (capsule y=30) -> top-aligned at 62.
    paint_top_galley(ctx, painter, left_cx, 32.0 + 30.0, job);

    let status = if state.read_failed { "读取失败" } else { &state.send_status };
    let status_color = if !state.send_error.is_empty() || state.read_failed {
        rgb(C_TEXT_DANGER)
    } else {
        rgb(C_TEXT_SECONDARY)
    };
    painter.text(
        pos2(left_cx, 58.0 + 30.0),
        Align2::CENTER_TOP,
        status,
        ui_bold(10.0),
        rgba_from(status_color, a),
    );

    painter.text(
        pos2(right_cx, 16.0 + 30.0),
        Align2::CENTER_TOP,
        "重置倒计时",
        ui_reg(10.0),
        rgba_from(rgb(C_TEXT_MUTED), a),
    );
    let countdown = if state.read_failed { "--:--" } else { &state.countdown };
    painter.text(
        pos2(right_cx, 32.0 + 30.0),
        Align2::CENTER_TOP,
        countdown,
        num_bold(17.0),
        rgba_from(rgb(C_TEXT_PRIMARY), a),
    );
    let reset = state.reset_label.strip_prefix("重置 ").unwrap_or(&state.reset_label);
    painter.text(
        pos2(right_cx, 58.0 + 30.0),
        Align2::CENTER_TOP,
        format!("{reset} 重置"),
        ui_bold(10.0),
        rgba_from(if state.read_failed { rgb(C_TEXT_DANGER) } else { rgb(C_TEXT_ACCENT) }, a),
    );
}

/// Full 362x140 main overlay frame (orb + animated capsule).
pub fn paint_orb_frame(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    state: &AppState,
    ui_state: &mut UiState,
) {
    let painter = ui.painter_at(Rect::from_min_max(pos2(0.0, 0.0), pos2(362.0, 140.0)));
    paint_orb(ctx, &painter, state);
    paint_capsule(ctx, &painter, state, ui_state.expand_alpha);
}

/// 360x300 details window.
pub fn paint_details_frame(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    state: &SharedState,
    ui_state: &mut UiState,
) {
    let s = state.lock().unwrap();
    let painter = ui.painter_at(Rect::from_min_max(pos2(0.0, 0.0), pos2(360.0, 300.0)));

    painter.rect_filled(Rect::from_min_size(pos2(2.0, 4.0), vec2(356.0, 294.0)), 16.0, rgba(C_SHADOW, 20));
    let panel = Rect::from_min_size(pos2(0.0, 0.0), vec2(360.0, 300.0));
    painter.rect_filled(panel, 18.0, rgb(C_PANEL));
    painter.rect_stroke(panel, 18.0, Stroke::new(1.0, rgb(C_BORDER_OUTER)), StrokeKind::Middle);

    // Header band (52px)
    painter.rect_filled(Rect::from_min_size(pos2(1.0, 1.0), vec2(358.0, 52.0)), 17.0, rgb(C_HEADER));
    painter.rect_filled(Rect::from_min_size(pos2(1.0, 34.0), vec2(358.0, 19.0)), 0.0, rgb(C_HEADER));
    painter.rect_filled(Rect::from_min_size(pos2(40.0, 1.0), vec2(280.0, 1.0)), 0.0, rgba(C_HIGHLIGHT, 179));
    painter.rect_filled(Rect::from_min_size(pos2(18.0, 21.0), vec2(8.0, 8.0)), 4.0, status_color(&s));
    painter.text(pos2(32.0, 17.0), Align2::LEFT_TOP, "额度监视", ui_bold(14.0), rgb(C_TEXT_PRIMARY));

    let close_rect = Rect::from_min_size(pos2(318.0, 6.0), vec2(32.0, 32.0));
    let close_resp = ui.interact(close_rect, ui.scope_id().with("close"), Sense::click());
    ui_state.btn_hover_close = close_resp.hovered();
    if close_resp.hovered() {
        painter.rect_filled(Rect::from_min_size(pos2(322.0, 10.0), vec2(28.0, 28.0)), 14.0, rgb(C_CLOSE_HOVER));
    }
    painter.text(pos2(334.0, 22.0), Align2::CENTER_CENTER, "×", ui_reg(20.0), rgb(C_TEXT_MUTED));
    if close_resp.clicked() {
        crate::state::request_repaints(&s.repaints);
        drop(s);
        toggle_details(state);
        return;
    }

    // Stats card
    let card = Rect::from_min_size(pos2(16.0, 68.0), vec2(328.0, 96.0));
    painter.rect_filled(card, 14.0, rgb(C_INSET));
    painter.rect_stroke(card, 14.0, Stroke::new(1.0, rgb(C_BORDER_PANEL)), StrokeKind::Middle);
    painter.text(pos2(32.0, 82.0), Align2::LEFT_TOP, "剩余额度", ui_reg(11.0), rgb(C_TEXT_MUTED));

    let pct = if s.read_failed { "--" } else { &s.remaining.to_string() };
    let mut pct_job = LayoutJob::default();
    run(&mut pct_job, pct, num_bold(28.0), percent_color(&s), 0.0, 0.0);
    let pct_galley = ctx.fonts_mut(|f| f.layout_job(pct_job));
    painter.galley(pos2(32.0, 100.0), pct_galley, Color32::WHITE);
    let num_w = ctx.fonts_mut(|f| f.layout_no_wrap(pct.to_string(), num_bold(28.0), Color32::WHITE)).size().x;
    painter.text(pos2(32.0 + num_w + 1.0, 100.0 + 9.0), Align2::LEFT_TOP, "%", num_bold(15.0), percent_color(&s));
    let used_text = if s.read_failed { "--".to_string() } else { s.used.to_string() };
    painter.text(
        pos2(32.0, 138.0),
        Align2::LEFT_TOP,
        format!("已使用 {used_text}%"),
        ui_reg(11.0),
        rgb(C_TEXT_SECONDARY),
    );

    painter.text(pos2(204.0, 82.0), Align2::LEFT_TOP, "下次重置", ui_reg(11.0), rgb(C_TEXT_MUTED));
    let countdown = if s.read_failed { "--:--" } else { &s.countdown };
    painter.text(pos2(204.0, 102.0), Align2::LEFT_TOP, countdown, num_bold(17.0), rgb(C_TEXT_PRIMARY));
    let reset = s.reset_label.strip_prefix("重置 ").unwrap_or(&s.reset_label);
    painter.text(
        pos2(204.0, 138.0),
        Align2::LEFT_TOP,
        format!("{reset} 重置"),
        ui_bold(11.0),
        if s.read_failed { rgb(C_TEXT_DANGER) } else { rgb(C_TEXT_ACCENT) },
    );

    painter.text(pos2(20.0, 190.0), Align2::LEFT_TOP, "发送通道", ui_reg(11.0), rgb(C_TEXT_MUTED));
    painter.text(pos2(178.0, 190.0), Align2::LEFT_TOP, s.channel(), ui_bold(11.0), rgb(C_TEXT_PRIMARY));
    painter.text(pos2(20.0, 215.0), Align2::LEFT_TOP, "下一条消息", ui_reg(11.0), rgb(C_TEXT_MUTED));
    painter.text(pos2(316.0, 215.0), Align2::RIGHT_TOP, "111", num_bold(11.0), rgb(C_TEXT_PRIMARY));

    let error = if !s.read_error.is_empty() { &s.read_error } else { &s.send_error };
    painter.text(pos2(20.0, 238.0), Align2::LEFT_TOP, elide_right(error, 320.0, ui_reg(10.0), ctx), ui_reg(10.0), rgb(C_TEXT_DANGER));

    // Refresh button
    let refresh_rect = Rect::from_min_size(pos2(16.0, 258.0), vec2(118.0, 30.0));
    let refresh_resp = ui.interact(refresh_rect, ui.scope_id().with("refresh"), Sense::click());
    let refresh_enabled = !s.is_refreshing;
    ui_state.btn_hover_refresh = refresh_resp.hovered() && refresh_enabled;
    ui_state.btn_pressed_refresh = refresh_resp.is_pointer_button_down_on() && refresh_enabled;
    let refresh_color = if !refresh_enabled {
        rgb(C_BTN_DISABLED)
    } else if refresh_resp.is_pointer_button_down_on() {
        rgb(C_BTN_PRIMARY_PRESSED)
    } else if refresh_resp.hovered() {
        rgb(C_BTN_PRIMARY_HOVER)
    } else {
        rgb(C_BTN_PRIMARY)
    };
    painter.rect_filled(refresh_rect, 8.0, refresh_color);
    if !refresh_enabled {
        painter.rect_stroke(refresh_rect, 8.0, Stroke::new(1.0, rgb(C_BORDER_DISABLED)), StrokeKind::Middle);
    }
    let refresh_text = if s.is_refreshing { "刷新中…" } else { "刷新额度" };
    painter.text(
        pos2(75.0, 273.0 + if ui_state.btn_pressed_refresh { 1.0 } else { 0.0 }),
        Align2::CENTER_CENTER,
        refresh_text,
        ui_bold(11.0),
        if refresh_enabled { rgb(C_TEXT_ON_SOLID) } else { rgb(C_DISABLED_TEXT) },
    );

    // Send button
    let send_rect = Rect::from_min_size(pos2(146.0, 258.0), vec2(128.0, 30.0));
    let send_resp = ui.interact(send_rect, ui.scope_id().with("send"), Sense::click());
    let send_enabled = !s.is_sending;
    ui_state.btn_hover_send = send_resp.hovered() && send_enabled;
    ui_state.btn_pressed_send = send_resp.is_pointer_button_down_on() && send_enabled;
    let send_color = if !send_enabled {
        rgb(C_BTN_DISABLED)
    } else if send_resp.is_pointer_button_down_on() {
        rgb(0xDDE8DE)
    } else if send_resp.hovered() {
        rgb(C_INSET)
    } else {
        rgb(C_PANEL)
    };
    painter.rect_filled(send_rect, 8.0, send_color);
    painter.rect_stroke(
        send_rect,
        8.0,
        Stroke::new(1.0, if !send_enabled { rgb(C_BORDER_DISABLED) } else { rgb(C_BORDER_PANEL) }),
        StrokeKind::Middle,
    );
    let send_text = if s.is_sending { "发送中…" } else { "发送测试 111" };
    painter.text(
        pos2(210.0, 273.0 + if ui_state.btn_pressed_send { 1.0 } else { 0.0 }),
        Align2::CENTER_CENTER,
        send_text,
        ui_reg(11.0),
        if send_enabled { rgb(C_TEXT_PRIMARY) } else { rgb(C_DISABLED_TEXT) },
    );

    let do_refresh = refresh_resp.clicked() && refresh_enabled;
    let do_send = send_resp.clicked() && send_enabled;

    // Exit button (quits the whole app via root viewport close)
    let exit_rect = Rect::from_min_size(pos2(282.0, 258.0), vec2(62.0, 30.0));
    let exit_resp = ui.interact(exit_rect, ui.scope_id().with("exit"), Sense::click());
    let exit_hover = exit_resp.hovered();
    painter.rect_filled(exit_rect, 8.0, if exit_hover { rgb(0xF3E5E4) } else { rgb(C_PANEL) });
    painter.rect_stroke(exit_rect, 8.0, Stroke::new(1.0, rgb(C_BORDER_PANEL)), StrokeKind::Middle);
    painter.text(
        pos2(313.0, 273.0 + if exit_resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }),
        Align2::CENTER_CENTER,
        "退出",
        ui_reg(11.0),
        rgb(C_TEXT_DANGER),
    );
    let do_exit = exit_resp.clicked();
    drop(s);
    if do_refresh {
        crate::state::refresh(Arc::clone(state), true);
    }
    if do_send {
        crate::state::send_test(Arc::clone(state));
    }
    if do_exit {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
    }
}

fn elide_right(text: &str, max_width: f32, font: FontId, ctx: &egui::Context) -> String {
    if text.is_empty() {
        return String::new();
    }
    let full = ctx.fonts_mut(|f| f.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE));
    if full.size().x <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let candidate = format!("{out}{ch}…");
        let w = ctx.fonts_mut(|f| f.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE)).size().x;
        if w > max_width {
            break;
        }
        out.push(ch);
    }
    format!("{out}…")
}

pub fn toggle_details(state: &SharedState) {
    let mut s = state.lock().unwrap();
    s.details_open = !s.details_open;
    s.mark_dirty();
}

/// Place the details window near the orb, clamped to the current monitor work area.
pub fn place_details(
    orb_pos: (i32, i32),
    details_size: (f32, f32),
    workspace: (f32, f32, f32, f32),
) -> (i32, i32) {
    let (ax, ay, aw, ah) = workspace;
    let (dw, dh) = details_size;
    let margin = 12.0;
    let (min_x, min_y) = (ax + margin, ay + margin);
    let (max_x, max_y) = (ax + aw - dw - margin, ay + ah - dh - margin);
    let clamp_x = |v: f32| v.max(min_x).min(max_x);
    let clamp_y = |v: f32| v.max(min_y).min(max_y);
    let fits = |px: f32, py: f32| px >= min_x && px <= max_x && py >= min_y && py <= max_y;

    let orb_x = orb_pos.0 as f32;
    let orb_y = orb_pos.1 as f32;
    let cx = orb_x + 181.0;
    let cy = orb_y + 70.0;
    let candidates = [
        (cx - dw * 0.5, orb_y + 140.0 + margin),
        (cx - dw * 0.5, orb_y - dh - margin),
        (orb_x - dw - margin, cy - dh * 0.5),
        (orb_x + 362.0 + margin, cy - dh * 0.5),
    ];
    for (px, py) in candidates {
        if fits(px, py) {
            return (px.round() as i32, py.round() as i32);
        }
        let (cxp, cyp) = (clamp_x(px), clamp_y(py));
        if fits(cxp, cyp) {
            return (cxp.round() as i32, cyp.round() as i32);
        }
    }
    (clamp_x(candidates[0].0).round() as i32, clamp_y(candidates[0].1).round() as i32)
}

pub fn work_area_near(x: f32, y: f32) -> (f32, f32, f32, f32) {
    work_area_for_point(x, y)
}
