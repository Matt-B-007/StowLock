// SPDX-License-Identifier: GPL-3.0-or-later
//! Look and feel: House Standard v1.3 light and dark palettes (navy hull,
//! emerald accent), the Inter font,
//! Lucide icons, cards, badges, buttons, segmented switches, the step
//! tracker and toasts.
#![allow(non_snake_case)]

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, RichText, Stroke, Ui, Vec2,
};
use std::sync::atomic::{AtomicBool, Ordering};

// ------------------------------------------------------------------ palette

struct Pal {
    bg: Color32,
    side: Color32,
    card: Color32,
    control: Color32,
    hover: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_btn: Color32,
    on_accent: Color32,
    accent_soft: Color32,
    success: Color32,
    warning: Color32,
    error: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// House Standard v1.3, dark: a navy hull with StowLock's emerald. Filled
/// buttons carry ink text. Every text colour meets 4.5:1 contrast on every
/// background it's used on (the tests below check).
const DARK: Pal = Pal {
    bg: rgb(0x0C1016),
    side: rgb(0x080B10),
    card: rgb(0x131922),
    control: rgb(0x1A212C),
    hover: rgb(0x212A37),
    border: rgb(0x263040),
    text: rgb(0xE8EDF4),
    muted: rgb(0xB0BBCB),
    accent: rgb(0x34D399),
    accent_btn: rgb(0x34D399),
    on_accent: rgb(0x0C1016),
    accent_soft: rgb(0x10302A),
    success: rgb(0x6EE7B7),
    warning: rgb(0xFBBF24),
    error: rgb(0xF87171),
};

/// House Standard v1.3, light.
const LIGHT: Pal = Pal {
    bg: rgb(0xF5F7FA),
    side: rgb(0xEDF1F5),
    card: rgb(0xFFFFFF),
    control: rgb(0xF1F4F8),
    hover: rgb(0xE9EEF4),
    border: rgb(0xDCE3EB),
    text: rgb(0x0F1620),
    muted: rgb(0x465264),
    accent: rgb(0x047857),
    accent_btn: rgb(0x047857),
    on_accent: rgb(0xFFFFFF),
    accent_soft: rgb(0xDCF3EA),
    success: rgb(0x047857),
    warning: rgb(0x975A06),
    error: rgb(0xB91C1C),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);

fn pal() -> &'static Pal {
    if IS_LIGHT.load(Ordering::Relaxed) {
        &LIGHT
    } else {
        &DARK
    }
}

pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

pub fn BG() -> Color32 {
    pal().bg
}
pub fn SIDE() -> Color32 {
    pal().side
}
pub fn CARD() -> Color32 {
    pal().card
}
pub fn CONTROL() -> Color32 {
    pal().control
}
pub fn BORDER() -> Color32 {
    pal().border
}
pub fn TEXT() -> Color32 {
    pal().text
}
pub fn MUTED() -> Color32 {
    pal().muted
}
pub fn HOVER() -> Color32 {
    pal().hover
}
pub fn ACCENT() -> Color32 {
    pal().accent
}
pub fn ACCENT_BTN() -> Color32 {
    pal().accent_btn
}
pub fn ON_ACCENT() -> Color32 {
    pal().on_accent
}
pub fn ACCENT_SOFT() -> Color32 {
    pal().accent_soft
}
/// What dims the screen behind a pop-up that asks something.
pub fn BACKDROP() -> Color32 {
    Color32::from_black_alpha(if is_light() { 90 } else { 150 })
}
pub fn SUCCESS() -> Color32 {
    pal().success
}
pub fn WARNING() -> Color32 {
    pal().warning
}
pub fn ERROR() -> Color32 {
    pal().error
}
/// GitHub's builds in the active list (blue, apart from StowLock's own work).
pub fn INFO() -> Color32 {
    if is_light() {
        Color32::from_rgb(0x1D, 0x4E, 0xD8)
    } else {
        Color32::from_rgb(0x60, 0xA5, 0xFA)
    }
}

/// A status mark for a project in the list. Each state has its own shape,
/// so they can be told apart without colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Hollow,
    /// Working: a dot in a ring. Steady, so the screen has one spinner (in
    /// the card doing the work); the time beside it still counts up.
    Busy,
    Filled,
    Tick,
    Cross,
    Square,
    /// A ring filling up (GitHub's build), 0.0–1.0.
    Ring(f32),
}

/// Draw a status mark in a 14 px square.
pub fn mark(ui: &mut Ui, m: Mark, color: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let thin = Stroke::new(1.5_f32, color);
    match m {
        Mark::Hollow => {
            p.circle_stroke(c, 5.5, thin);
        }
        Mark::Filled => {
            p.circle_filled(c, 6.0, color);
        }
        Mark::Square => {
            p.rect_filled(
                egui::Rect::from_center_size(c, Vec2::splat(9.0)),
                CornerRadius::same(2),
                color,
            );
        }
        Mark::Tick => {
            p.circle_filled(c, 7.0, color.gamma_multiply(0.2));
            p.line_segment([c + Vec2::new(-3.5, 0.0), c + Vec2::new(-1.0, 2.8)], thin);
            p.line_segment([c + Vec2::new(-1.0, 2.8), c + Vec2::new(3.8, -2.8)], thin);
        }
        Mark::Cross => {
            p.circle_filled(c, 7.0, color.gamma_multiply(0.2));
            let d = 2.8;
            p.line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], thin);
            p.line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], thin);
        }
        Mark::Busy => {
            p.circle_stroke(c, 6.0, thin);
            p.circle_filled(c, 3.0, color);
            // The clock beside it moves once a second.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        Mark::Ring(f) => {
            p.circle_stroke(c, 5.5, Stroke::new(2.0_f32, BORDER()));
            let f = f.clamp(0.02, 1.0);
            let start = -std::f32::consts::FRAC_PI_2;
            let pts: Vec<egui::Pos2> = (0..=24)
                .map(|k| {
                    let a = start + k as f32 / 24.0 * std::f32::consts::TAU * f;
                    c + Vec2::new(a.cos(), a.sin()) * 5.5
                })
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(2.0_f32, color)));
        }
    }
    resp
}

/// Name a widget for screen readers (and the click-through tests) when the
/// label beside it isn't tied to it.
pub fn named(resp: egui::Response, name: &str) -> egui::Response {
    resp.ctx
        .accesskit_node_builder(resp.id, |n| n.set_label(name));
    resp
}

// ------------------------------------------------------------------ icons

/// Lucide icon glyphs (from the bundled, trimmed icon font). Not every
/// glyph in the font is used on screen yet.
#[allow(dead_code)]
pub mod icon {
    pub const UPLOAD: &str = "\u{e19e}";
    pub const LAYERS: &str = "\u{e529}";
    pub const HISTORY: &str = "\u{e1f5}";
    pub const ACTIVITY: &str = "\u{e038}";
    pub const BUG: &str = "\u{e20c}";
    pub const SLIDERS: &str = "\u{e29a}";
    pub const CHECK: &str = "\u{e06c}";
    pub const PACKAGE: &str = "\u{e129}";
    pub const FOLDER: &str = "\u{e0d7}";
    pub const X: &str = "\u{e1b2}";
    pub const CIRCLE_HELP: &str = "\u{e082}";
    pub const KEYBOARD: &str = "\u{e284}";
    pub const SEARCH: &str = "\u{e151}";
    pub const TIMER: &str = "\u{e1e0}";
    pub const SHIELD_ALERT: &str = "\u{e1fe}";
    pub const CIRCLE_CHECK: &str = "\u{e226}";
    pub const CIRCLE_ALERT: &str = "\u{e077}";
    pub const TRIANGLE_ALERT: &str = "\u{e193}";
    pub const REFRESH: &str = "\u{e145}";
    pub const EXTERNAL: &str = "\u{e0b9}";
    pub const COPY: &str = "\u{e09e}";
    pub const DOWNLOAD: &str = "\u{e0b2}";
    pub const SAVE: &str = "\u{e14d}";
    pub const TRASH: &str = "\u{e18e}";
    pub const ROTATE_CCW: &str = "\u{e148}";
    pub const FOLDER_OPEN: &str = "\u{e247}";
    pub const PLAY: &str = "\u{e13c}";
    pub const TERMINAL: &str = "\u{e181}";
    pub const INFO: &str = "\u{e0f9}";
    pub const ARROW_UP: &str = "\u{e07b}";
    pub const SHIELD: &str = "\u{e1ff}";
    pub const TAG: &str = "\u{e17f}";
    pub const BRANCH: &str = "\u{e0e2}";
    pub const ARCHIVE: &str = "\u{e041}";
    pub const USER: &str = "\u{e19f}";
    pub const CHEVRON: &str = "\u{e06f}";
    pub const PLUS: &str = "\u{e13d}";
    pub const UNDO: &str = "\u{e2a1}";
    pub const SUN: &str = "\u{e178}";
    pub const MOON: &str = "\u{e11e}";
    pub const MONITOR: &str = "\u{e11d}";
    pub const FILE_TEXT: &str = "\u{e0cc}";
    pub const CIRCLE: &str = "\u{e076}";
    pub const CIRCLE_X: &str = "\u{e084}";
    pub const PEN: &str = "\u{e172}";
    pub const EYE_OFF: &str = "\u{e0bb}";
    pub const LOG_OUT: &str = "\u{e10e}";
}

// ------------------------------------------------------------------ fonts

/// Inter for text (with egui's own fonts as fallback) and the Lucide icon
/// font as a fallback in every family, so an icon can sit inside any text.
pub fn install_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    f.font_data.insert(
        "inter".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    f.font_data.insert(
        "inter-semibold".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    f.font_data.insert(
        "lucide".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/lucide.ttf"
        ))),
    );
    let prop = f.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "inter".into());
    prop.push("lucide".into());
    f.families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("lucide".into());
    let mut semi = vec!["inter-semibold".to_string()];
    semi.extend(
        f.families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n != "inter"),
    );
    // Space Grotesk for large titles only (House Standard v1.3); body text stays Inter.
    f.font_data.insert(
        "space-grotesk".into(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/SpaceGrotesk-SemiBold.ttf"
        ))),
    );
    let mut display = vec!["space-grotesk".to_string()];
    display.extend(semi.iter().cloned());
    f.families.insert(FontFamily::Name("semibold".into()), semi);
    f.families
        .insert(FontFamily::Name("display".into()), display);
    ctx.set_fonts(f);
}

/// A faint dot grid (4 % of the text colour), drawn behind a screen's cards
/// so it only shows in the empty areas.
pub fn dot_grid(p: &egui::Painter, r: egui::Rect) {
    const STEP: f32 = 24.0;
    let tex = dot_texture(p.ctx());
    // One rectangle with a repeating one-dot picture, instead of a circle
    // per dot (about 1,600 of them in a normal window, more on 4K).
    let uv = egui::Rect::from_min_max(
        egui::pos2(r.left() / STEP + 0.5, r.top() / STEP + 0.5),
        egui::pos2(r.right() / STEP + 0.5, r.bottom() / STEP + 0.5),
    );
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(r, uv, TEXT().gamma_multiply(0.04));
    p.add(egui::Shape::mesh(mesh));
}

/// The dot picture for `dot_grid`: 24×24 with a soft dot in the middle,
/// made once and kept by egui.
fn dot_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::unique("stowlock-dot-grid");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let n = 24;
    let mut px = vec![0u8; n * n * 4];
    // A 1-point dot with soft edges, as the drawn circles had.
    for (dx, dy, a) in [
        (0i32, 0i32, 255u8),
        (-1, 0, 110),
        (1, 0, 110),
        (0, -1, 110),
        (0, 1, 110),
        (-1, -1, 40),
        (1, -1, 40),
        (-1, 1, 40),
        (1, 1, 40),
    ] {
        let x = (12 + dx) as usize;
        let y = (12 + dy) as usize;
        let i = (y * n + x) * 4;
        px[i..i + 4].copy_from_slice(&[255, 255, 255, a]);
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([n, n], &px);
    let opts = egui::TextureOptions {
        wrap_mode: egui::TextureWrapMode::Repeat,
        ..egui::TextureOptions::LINEAR
    };
    let t = ctx.load_texture("dot-grid", img, opts);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// A large title in Space Grotesk.
pub fn display(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into())
        .size(size)
        .family(FontFamily::Name("display".into()))
}

/// Text in Inter SemiBold.
pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into())
        .family(FontFamily::Name("semibold".into()))
        .size(size)
}

/// The app's four text sizes. Every label uses one of these (code and
/// icons aside), so screens look like one app.
pub const TITLE: f32 = 26.0;
/// Card headings, pop-up titles, names that stand out.
pub const HEADING: f32 = 16.0;
/// Normal text and buttons.
pub const BODY: f32 = 14.0;
/// Help lines, details, badges.
pub const SMALL: f32 = 13.0;

/// A screen's title.
pub fn title(ui: &mut Ui, text: &str, subtitle: &str) {
    ui.label(display(text, TITLE).color(TEXT()));
    if !subtitle.is_empty() {
        ui.add_space(-4.0);
        ui.label(RichText::new(subtitle).size(BODY).color(MUTED()));
    }
}

// ------------------------------------------------------------------ theme

/// Apply the light or dark palette. Cheap; call when the theme changes.
pub fn apply_theme(ctx: &egui::Context, light: bool) {
    IS_LIGHT.store(light, Ordering::Relaxed);
    let p = pal();
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if light { 30 } else { 90 }),
    };
    v.extreme_bg_color = p.control;
    v.faint_bg_color = p.control;
    v.code_bg_color = p.control;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_btn.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_stroke = Stroke::new(1.0_f32, p.accent.gamma_multiply(0.18));
    v.menu_corner_radius = CornerRadius::same(8);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.weak_bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.bg_fill = p.control;
    v.widgets.inactive.weak_bg_fill = p.control;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.muted);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.active.bg_fill = p.hover;
    v.widgets.active.weak_bg_fill = p.hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.open.bg_fill = p.hover;
    v.widgets.open.weak_bg_fill = p.hover;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        // egui's own buttons the same height as ours.
        s.spacing.interact_size.y = 36.0;
        s.spacing.window_margin = Margin::same(20);
        s.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(HEADING, FontFamily::Name("semibold".into())),
        );
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(BODY));
        // Every button's text in SemiBold, so egui's own buttons match ours.
        s.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(BODY, FontFamily::Name("semibold".into())),
        );
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(SMALL));
        s.text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    });
}

// ------------------------------------------------------------------ pieces

/// A rounded card with generous padding.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_active(ui, false, add)
}

/// The accent at a given strength (0–1), for edges and glows.
pub fn accent_alpha(strength: f32) -> Color32 {
    ACCENT().gamma_multiply(strength)
}

/// A card. Its edge is the accent at low strength (like the logo's edge);
/// the card where things are happening gets a stronger accent edge.
pub fn card_active<R>(ui: &mut Ui, active: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let edge = if active { 0.55 } else { 0.18 };
    egui::Frame::new()
        .fill(CARD())
        .stroke(Stroke::new(1.0_f32, accent_alpha(edge)))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A small "?" that explains a term when you hover over it (or focus it).
pub fn help_mark(ui: &mut Ui, text: &str) -> egui::Response {
    let r = ui.add(
        egui::Label::new(
            RichText::new(icon::CIRCLE_HELP)
                .size(SMALL + 1.0)
                .color(MUTED()),
        )
        .sense(egui::Sense::hover()),
    );
    named(r, "What does this mean?").on_hover_text(text)
}

/// A finished section folded to one line: a chevron, its name and a short
/// summary. Clicking it opens (or folds) the section. Named for screen
/// readers: "Checks, folded" or "Checks, open".
pub fn fold_row(ui: &mut Ui, open: bool, title: &str, summary: &str) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 44.0), egui::Sense::click());
    let p = ui.painter();
    let fill = if resp.hovered() { HOVER() } else { CARD() };
    p.rect(
        rect,
        CornerRadius::same(12),
        fill,
        Stroke::new(1.0_f32, accent_alpha(0.18)),
        egui::StrokeKind::Inside,
    );
    // The chevron, drawn: right when folded, down when open.
    let mut x = rect.left() + 18.0;
    let c = egui::pos2(x + 5.0, rect.center().y);
    let pts = if open {
        [
            c + Vec2::new(-4.5, -2.5),
            c + Vec2::new(0.0, 2.5),
            c + Vec2::new(4.5, -2.5),
        ]
    } else {
        [
            c + Vec2::new(-2.0, -5.0),
            c + Vec2::new(3.0, 0.0),
            c + Vec2::new(-2.0, 5.0),
        ]
    };
    p.line(pts.to_vec(), Stroke::new(1.8_f32, MUTED()));
    x += 24.0;
    let t = p.layout_no_wrap(
        title.to_string(),
        egui::FontId::new(BODY, egui::FontFamily::Name("semibold".into())),
        TEXT(),
    );
    let tw = t.size().x;
    p.galley(egui::pos2(x, rect.center().y - t.size().y / 2.0), t, TEXT());
    x += tw.max(120.0) + 16.0;
    let room = rect.right() - 16.0 - x;
    if room > 40.0 {
        let job = egui::text::LayoutJob {
            wrap: egui::text::TextWrapping::truncate_at_width(room),
            ..egui::text::LayoutJob::single_section(
                summary.to_string(),
                egui::TextFormat::simple(egui::FontId::proportional(SMALL), MUTED()),
            )
        };
        let s = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(
            egui::pos2(x, rect.center().y - s.size().y / 2.0),
            s,
            MUTED(),
        );
    }
    let state = if open { "open" } else { "folded" };
    resp.ctx.accesskit_node_builder(resp.id, |n| {
        n.set_role(egui::accesskit::Role::Button);
        n.set_label(format!("{title}, {state}"));
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// An on/off switch with its label (one control: clicking either part
/// flips it). Long labels wrap.
pub fn switch(ui: &mut Ui, on: &mut bool, text: &str) -> egui::Response {
    switch_impl(ui, on, text, true)
}

/// Just the switch, with `name` for screen readers and tests (the label is
/// drawn beside it by `setting_switch`).
pub fn switch_bare(ui: &mut Ui, on: &mut bool, name: &str) -> egui::Response {
    switch_impl(ui, on, name, false)
}

fn switch_impl(ui: &mut Ui, on: &mut bool, text: &str, show_text: bool) -> egui::Response {
    let track = Vec2::new(34.0, 20.0);
    let gap = 10.0;
    let wrap = (ui.available_width() - track.x - gap).max(80.0);
    let color = if ui.is_enabled() { TEXT() } else { MUTED() };
    let galley = ui.painter().layout(
        text.to_string(),
        egui::FontId::proportional(BODY),
        color,
        wrap,
    );
    let size = if show_text {
        Vec2::new(
            track.x + gap + galley.size().x,
            galley.size().y.max(track.y) + 4.0,
        )
    } else {
        track + Vec2::new(0.0, 4.0)
    };
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (enabled, state, label) = (ui.is_enabled(), *on, text.to_string());
    resp.widget_info(move || {
        egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, state, &label)
    });
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool(resp.id, *on);
        let tr = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + 2.0), track);
        let p = ui.painter();
        let off = if resp.hovered() { BORDER() } else { CONTROL() };
        let fill = off.lerp_to_gamma(ACCENT_BTN(), t);
        let fade = if enabled { 1.0 } else { 0.5 };
        p.rect(
            tr,
            CornerRadius::same(10),
            fill.gamma_multiply(fade),
            Stroke::new(1.0_f32, BORDER().lerp_to_gamma(ACCENT(), t)),
            egui::StrokeKind::Inside,
        );
        let x = egui::lerp((tr.left() + 10.0)..=(tr.right() - 10.0), t);
        let knob = MUTED().lerp_to_gamma(ON_ACCENT(), t);
        p.circle_filled(egui::pos2(x, tr.center().y), 6.5, knob.gamma_multiply(fade));
        if resp.has_focus() {
            p.rect_stroke(
                tr.expand(2.0),
                CornerRadius::same(12),
                Stroke::new(1.5_f32, ACCENT()),
                egui::StrokeKind::Outside,
            );
        }
        if show_text {
            p.galley(
                egui::pos2(
                    tr.right() + gap,
                    rect.top() + 2.0 + (track.y - 18.0).max(0.0) / 2.0,
                ),
                galley,
                color,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A tick box with its words, clearly visible in both themes (egui's own
/// box was nearly invisible in the light theme). Clicking the words ticks it
/// too.
pub fn tick(ui: &mut Ui, on: &mut bool, text: &str) -> egui::Response {
    let bx = 18.0;
    let gap = if text.is_empty() { 0.0 } else { 8.0 };
    let wrap = (ui.available_width() - bx - gap).max(80.0);
    let enabled = ui.is_enabled();
    let color = if enabled { TEXT() } else { MUTED() };
    let galley = ui.painter().layout(
        text.to_string(),
        egui::FontId::proportional(BODY),
        color,
        wrap,
    );
    let size = Vec2::new(bx + gap + galley.size().x, galley.size().y.max(bx) + 2.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let (state, label) = (*on, text.to_string());
    resp.widget_info(move || {
        egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, state, &label)
    });
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let b = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.center().y - bx / 2.0),
            Vec2::splat(bx),
        );
        let fade = if enabled { 1.0 } else { 0.45 };
        if *on {
            p.rect_filled(b, CornerRadius::same(4), ACCENT_BTN().gamma_multiply(fade));
            let pts = vec![
                egui::pos2(b.left() + 4.0, b.center().y),
                egui::pos2(b.left() + 7.5, b.bottom() - 4.5),
                egui::pos2(b.right() - 4.0, b.top() + 5.0),
            ];
            p.add(egui::Shape::line(
                pts,
                Stroke::new(2.0_f32, ON_ACCENT().gamma_multiply(fade)),
            ));
        } else {
            let edge = if resp.hovered() { TEXT() } else { MUTED() };
            p.rect(
                b,
                CornerRadius::same(4),
                CONTROL(),
                Stroke::new(1.5_f32, edge.gamma_multiply(fade)),
                egui::StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            p.rect_stroke(
                b.expand(2.0),
                CornerRadius::same(6),
                Stroke::new(1.5_f32, ACCENT()),
                egui::StrokeKind::Outside,
            );
        }
        p.galley(
            egui::pos2(b.right() + gap, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One setting: its name, and a grey line saying what it does, on the left;
/// its control on the right. A faint line separates it from the one above.
pub fn setting<R>(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let top = ui.cursor().top() - ui.spacing().item_spacing.y / 2.0;
    let r = ui.max_rect();
    ui.painter().line_segment(
        [egui::pos2(r.left(), top), egui::pos2(r.right(), top)],
        Stroke::new(1.0_f32, BORDER().gamma_multiply(0.6)),
    );
    ui.add_space(4.0);
    // The control's width from the last frame decides where the text stops;
    // the control is laid out left to right (so a segmented switch keeps
    // its order) at the right edge.
    // Each row's label is its key, so labels must differ within a screen
    // (two rows with one label would fight over the width; tests catch it).
    let id = egui::Id::unique(("setting", label));
    let hid = id.with("h");
    #[cfg(debug_assertions)]
    {
        let pass = ui.ctx().cumulative_pass_nr();
        let seen_id = egui::Id::unique("setting-labels-this-pass");
        let dup = ui.data_mut(|d| {
            let seen = d.get_temp_mut_or_default::<(u64, Vec<egui::Id>)>(seen_id);
            if seen.0 != pass {
                *seen = (pass, Vec::new());
            }
            let dup = seen.1.contains(&id);
            seen.1.push(id);
            dup
        });
        debug_assert!(!dup, "two settings rows are labelled {label:?}");
    }
    let ctrl_w: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let full = ui.available_rect_before_wrap();
    let text_w = (full.width() - ctrl_w - 16.0).max(140.0);
    let enabled = ui.is_enabled();
    let text = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(
                    full.min,
                    egui::vec2(text_w, f32::INFINITY),
                ))
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_width(text_w);
                // A name with no line under it sits level with a taller
                // control (Theme beside its three-way switch).
                if help.is_empty() {
                    let ctrl_h: f32 = ui.data(|d| d.get_temp(hid)).unwrap_or(0.0);
                    ui.add_space(((ctrl_h - 20.0) / 2.0).max(0.0));
                }
                ui.add(
                    egui::Label::new(semibold(label, BODY).color(if enabled {
                        TEXT()
                    } else {
                        MUTED()
                    }))
                    .wrap(),
                );
                if !help.is_empty() {
                    ui.add_space(-4.0);
                    ui.add(egui::Label::new(muted(help).size(SMALL)).wrap());
                }
            },
        )
        .response
        .rect;
    let row_h = text.height().max(ui.spacing().interact_size.y);
    let ctrl = ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(full.right() - ctrl_w, full.top()),
                egui::vec2(ctrl_w.max(1.0), row_h),
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        control,
    );
    let used_w = ctrl.response.rect.width();
    let used_h = ctrl.response.rect.height();
    if help.is_empty() && (ui.data(|d| d.get_temp::<f32>(hid)).unwrap_or(0.0) - used_h).abs() > 0.5
    {
        ui.data_mut(|d| d.insert_temp(hid, used_h));
        ui.ctx().request_repaint();
    }
    if (used_w - ctrl_w).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, used_w));
        ui.ctx().request_repaint();
    }
    let h = row_h.max(ctrl.response.rect.height());
    ui.allocate_rect(
        egui::Rect::from_min_size(full.min, egui::vec2(full.width(), h)),
        egui::Sense::hover(),
    );
    ui.add_space(4.0);
    ctrl.inner
}

/// A setting that's on or off: the switch on the right, named after the
/// setting.
pub fn setting_switch(ui: &mut Ui, on: &mut bool, label: &str, help: &str) -> egui::Response {
    setting(ui, label, help, |ui| switch_bare(ui, on, label))
}

/// A number in a box with its unit after it ("300 seconds"), kept between
/// `min` and `max`. Typing a number that's out of range puts it back in
/// range when the box loses focus.
pub fn number_field<T>(
    ui: &mut Ui,
    value: &mut T,
    min: T,
    max: T,
    unit: &str,
    name: &str,
) -> egui::Response
where
    T: Copy + PartialOrd + std::str::FromStr + std::fmt::Display,
{
    let id = ui.make_persistent_id(("number", name));
    let mut text: String = ui
        .data_mut(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| value.to_string());
    let out = egui::Frame::new()
        .fill(CONTROL())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().interact_size.y = 24.0;
                let r = named(
                    ui.add_sized(
                        [48.0, 24.0],
                        egui::TextEdit::singleline(&mut text)
                            .frame(egui::Frame::NONE)
                            .font(egui::TextStyle::Monospace)
                            .align(egui::Align2::RIGHT_CENTER),
                    ),
                    name,
                );
                ui.label(muted(unit).size(SMALL));
                r
            })
            .inner
        })
        .inner;
    if out.changed() {
        if let Ok(v) = text.trim().parse::<T>() {
            if v >= min && v <= max {
                *value = v;
            }
        }
    }
    if out.lost_focus() || !out.has_focus() {
        let v = match text.trim().parse::<T>() {
            Ok(v) if v < min => min,
            Ok(v) if v > max => max,
            Ok(v) => v,
            Err(_) => *value,
        };
        *value = v;
        ui.data_mut(|d| d.remove::<String>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    out
}

/// A quieter inset panel inside a card.
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(BG())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A tinted banner (info / warning / error / success).
pub fn banner<R>(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(color.linear_multiply(if is_light() { 0.08 } else { 0.12 }))
        .stroke(Stroke::new(1.0_f32, color.linear_multiply(0.55)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A one-line notice (a new zip in Downloads): like `banner`, thinner.
pub fn slim_banner<R>(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(color.linear_multiply(if is_light() { 0.06 } else { 0.08 }))
        .stroke(Stroke::new(1.0_f32, color.linear_multiply(0.4)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The small capitals heading at the top of a card: the one heading style
/// for cards. Versions, paths and names with digits keep their case
/// ("GITHUB IS BUILDING v0.2.0-beta.1").
pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(semibold(heading_case(text), SMALL).color(MUTED()));
}

/// Capitals for a heading, leaving words with digits or slashes alone.
pub fn heading_case(text: &str) -> String {
    text.split(' ')
        .map(|w| {
            if w.chars().any(|c| c.is_ascii_digit() || c == '/') {
                w.to_string()
            } else {
                w.to_uppercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A small pill such as NEW REPO / UPDATE / BETA.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.linear_multiply(if is_light() { 0.12 } else { 0.18 }))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(10, 3))
        .show(ui, |ui| {
            ui.label(semibold(text, SMALL).color(color));
        });
}

/// An outlined pill ("UPDATE", "BETA"): small capitals in a colour.
pub fn pill(ui: &mut Ui, text: &str, color: Color32, filled: bool) {
    let mut f = egui::Frame::new()
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(8, 2));
    f = if filled {
        f.fill(CONTROL())
    } else {
        f.stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
    };
    f.show(ui, |ui| {
        ui.label(semibold(text, SMALL).color(color));
    });
}

/// Where a step of the flow is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow {
    Todo,
    Active,
    Done,
    Failed,
    /// Stopped by you before it finished.
    Stopped,
    /// Left out (checks turned off, or nothing to build).
    Skipped,
}

/// The flow along the top of Stage: Zip → Route → Check → Review → GitHub build.
pub fn step_rail(ui: &mut Ui, steps: &[(&str, Flow)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, (name, st)) in steps.iter().enumerate() {
            if i > 0 {
                let (r, _) = ui.allocate_exact_size(Vec2::new(16.0, 20.0), egui::Sense::hover());
                ui.painter().line_segment(
                    [r.left_center(), r.right_center()],
                    Stroke::new(1.0_f32, BORDER()),
                );
            }
            let (col, mark) = match st {
                Flow::Done => (SUCCESS(), icon::CHECK),
                Flow::Failed => (ERROR(), icon::X),
                Flow::Active => (ACCENT(), ""),
                Flow::Stopped => (WARNING(), ""),
                Flow::Todo | Flow::Skipped => (MUTED(), ""),
            };
            let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
            let p = ui.painter();
            match st {
                Flow::Done | Flow::Failed => {
                    p.circle_filled(r.center(), 10.0, col.gamma_multiply(0.18));
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        mark,
                        egui::FontId::proportional(11.0),
                        col,
                    );
                }
                Flow::Active => {
                    p.circle_stroke(r.center(), 9.0, Stroke::new(2.0_f32, col));
                }
                Flow::Stopped => {
                    p.circle_filled(r.center(), 10.0, col.gamma_multiply(0.18));
                    p.rect_filled(
                        egui::Rect::from_center_size(r.center(), Vec2::splat(7.0)),
                        CornerRadius::same(1),
                        col,
                    );
                }
                Flow::Skipped => {
                    p.circle_stroke(r.center(), 9.5, Stroke::new(1.0_f32, BORDER()));
                    p.line_segment(
                        [
                            r.center() - Vec2::new(4.0, 0.0),
                            r.center() + Vec2::new(4.0, 0.0),
                        ],
                        Stroke::new(1.5_f32, col),
                    );
                }
                Flow::Todo => {
                    p.circle_stroke(r.center(), 9.5, Stroke::new(1.0_f32, BORDER()));
                }
            }
            let t = RichText::new(*name).size(SMALL).color(col);
            ui.label(if *st == Flow::Active { t.strong() } else { t });
        }
    });
}

/// How a job is doing, for its row on the checks card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lane {
    Waiting,
    Running,
    Passed,
    Failed,
    CantRun,
    GitHubOnly,
    /// Ran; its result shows when every job has finished.
    Finished,
    /// You stopped the checks before or while it ran.
    Stopped,
    /// Left out of a re-check of another job; no result yet.
    NotRun,
}

/// One job's row: status mark, name and detail, a bar or a word, and time.
pub fn job_lane(ui: &mut Ui, name: &str, detail: &str, lane: Lane, right: &str) {
    let running = lane == Lane::Running;
    let mut f = egui::Frame::new()
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 10));
    f = if running {
        f.fill(CONTROL())
    } else {
        f.stroke(Stroke::new(1.0_f32, BORDER()))
    };
    f.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
            let p = ui.painter();
            match lane {
                Lane::Running => {
                    let t = ui.input(|i| i.time) as f32;
                    let glow = 0.25 + 0.15 * (t * 3.0).sin().abs();
                    p.circle_filled(r.center(), 8.0, ACCENT().gamma_multiply(glow));
                    p.circle_filled(r.center(), 5.0, ACCENT());
                    ui.ctx().request_repaint_after(SLOW_FRAME);
                }
                Lane::Passed => {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::CHECK,
                        egui::FontId::proportional(14.0),
                        SUCCESS(),
                    );
                }
                Lane::Failed => {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::X,
                        egui::FontId::proportional(14.0),
                        ERROR(),
                    );
                }
                Lane::CantRun => {
                    p.circle_stroke(r.center(), 6.0, Stroke::new(1.5_f32, WARNING()));
                }
                Lane::Stopped => {
                    p.rect_filled(
                        egui::Rect::from_center_size(r.center(), Vec2::splat(8.0)),
                        CornerRadius::same(1),
                        WARNING(),
                    );
                }
                Lane::Waiting | Lane::GitHubOnly | Lane::NotRun => {
                    p.circle_stroke(r.center(), 6.0, Stroke::new(1.0_f32, MUTED()));
                }
                Lane::Finished => {
                    p.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::CHECK,
                        egui::FontId::proportional(14.0),
                        MUTED(),
                    );
                }
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                // Room is kept for the status on the right, so a long job
                // name shortens with … instead of running under it.
                ui.set_max_width((ui.available_width() - 190.0).max(80.0));
                let n = semibold(name, BODY);
                ui.add(
                    egui::Label::new(if lane == Lane::GitHubOnly {
                        n.color(MUTED())
                    } else {
                        n
                    })
                    .truncate(),
                )
                .on_hover_text(name);
                if !detail.is_empty() {
                    ui.add(egui::Label::new(muted(detail).size(SMALL)).truncate());
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (word, col) = match lane {
                    Lane::Waiting => ("Waiting", MUTED()),
                    Lane::Running => ("", ACCENT()),
                    Lane::Passed => ("Passed", SUCCESS()),
                    Lane::Failed => ("Failed", ERROR()),
                    Lane::CantRun => ("Can't run here", WARNING()),
                    Lane::GitHubOnly => ("On GitHub", MUTED()),
                    Lane::Finished => ("Done", MUTED()),
                    Lane::Stopped => ("Stopped", WARNING()),
                    Lane::NotRun => ("Not run", MUTED()),
                };
                if !right.is_empty() {
                    // This job alone; the bottom bar has the total.
                    ui.label(mono(right).size(SMALL).color(TEXT()))
                        .on_hover_text("This job's time: left, from last time, or so far");
                }
                if running {
                    // The ring on the checks card shows how far along; the
                    // row says it's the one running.
                    ui.label(semibold("Running", SMALL).color(ACCENT()));
                } else {
                    ui.label(RichText::new(word).size(SMALL).color(col));
                }
            });
        });
    });
}

/// The countdown ring: how far along, with big text in the middle.
pub fn ring(ui: &mut Ui, diameter: f32, fraction: f32, big: &str, small: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(diameter), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let radius = diameter / 2.0 - 6.0;
    let width = 8.0_f32;
    // The track and the arc go through the same points, drawn the same way,
    // so the green sits exactly on the grey (egui's own circle came out a
    // little bigger than a line through the same radius).
    let track = ring_points(c, radius, 1.0);
    p.add(egui::Shape::closed_line(
        track[..track.len() - 1].to_vec(),
        Stroke::new(width, BORDER()),
    ));
    let arc = ring_points(c, radius, fraction);
    if arc.len() > 1 {
        // Round ends.
        p.circle_filled(arc[0], width / 2.0, ACCENT());
        p.circle_filled(*arc.last().unwrap(), width / 2.0, ACCENT());
        p.add(egui::Shape::line(arc, Stroke::new(width, ACCENT())));
    }
    p.text(
        c - Vec2::new(0.0, 8.0),
        egui::Align2::CENTER_CENTER,
        big,
        egui::FontId::new(diameter * 0.22, FontFamily::Name("display".into())),
        TEXT(),
    );
    p.text(
        c + Vec2::new(0.0, diameter * 0.16),
        egui::Align2::CENTER_CENTER,
        small,
        egui::FontId::proportional(SMALL),
        MUTED(),
    );
}

/// Points around a circle from the top, clockwise, for `fraction` of the way
/// round (the ring's track is 1.0). The arc's points are the track's, so
/// the two always line up.
pub fn ring_points(c: egui::Pos2, radius: f32, fraction: f32) -> Vec<egui::Pos2> {
    const N: usize = 96;
    let end = (N as f32 * fraction.clamp(0.0, 1.0)).round() as usize;
    (0..=end)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / N as f32 * std::f32::consts::TAU;
            c + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect()
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).monospace()
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(MUTED())
}

/// Icon + label, for buttons.
pub fn with_icon(icon: &str, text: &str) -> String {
    if icon.is_empty() {
        text.to_string()
    } else {
        format!("{icon}  {text}")
    }
}

/// The main action button (filled emerald).
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let btn =
        egui::Button::new(semibold(text, BODY).color(if enabled { ON_ACCENT() } else { MUTED() }))
            .fill(if enabled { ACCENT_BTN() } else { CONTROL() })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(150.0, 40.0));
    ui.add_enabled(enabled, btn)
}

/// The window's single main action: a primary button with a soft accent
/// glow (only ever one at a time).
pub fn primary_glow(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let behind = ui.painter().add(egui::Shape::Noop);
    let r = primary(ui, text, enabled);
    if enabled {
        let glow = egui::epaint::Shadow {
            offset: [0, 0],
            blur: 12,
            spread: 0,
            color: accent_alpha(0.35),
        };
        ui.painter()
            .set(behind, glow.as_shape(r.rect, CornerRadius::same(8)));
    }
    r
}

/// A normal outlined button with an optional icon (the second of the two
/// button styles; `primary` is the first).
pub fn button(ui: &mut Ui, icon: &str, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(semibold(with_icon(icon, text), BODY).color(TEXT()))
            .min_size(Vec2::new(0.0, 36.0)),
    )
}

/// A compact outlined button for actions inside a row or list (Copy,
/// Open, Not now): the same style as `button`, shorter.
pub fn small_btn(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(semibold(text, SMALL).color(TEXT())).min_size(Vec2::new(0.0, 28.0)))
}

/// The compact red button, for a row in a list.
pub fn danger_small(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(semibold(text, SMALL).color(ERROR()))
            .stroke(Stroke::new(1.0_f32, ERROR().gamma_multiply(0.5)))
            .min_size(Vec2::new(0.0, 28.0)),
    )
}

/// A button that deletes or clears something: outlined, in red.
pub fn danger(ui: &mut Ui, icon: &str, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(semibold(with_icon(icon, text), BODY).color(ERROR()))
            .stroke(Stroke::new(1.0_f32, ERROR().gamma_multiply(0.5)))
            .min_size(Vec2::new(0.0, 36.0)),
    )
}

/// Same as [`button`] but can be disabled.
pub fn button_enabled(ui: &mut Ui, enabled: bool, icon: &str, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(semibold(with_icon(icon, text), BODY)).min_size(Vec2::new(0.0, 36.0)),
    )
}

/// A segmented switch. Returns the index picked this frame, if any.
pub fn segmented(ui: &mut Ui, options: &[&str], selected: usize, width: f32) -> Option<usize> {
    let mut picked = None;
    egui::Frame::new()
        .fill(BG())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let each = (ui.available_width() - 2.0 * (options.len() as f32 - 1.0))
                    / options.len() as f32;
                for (i, o) in options.iter().enumerate() {
                    let on = i == selected;
                    let b = egui::Button::new(semibold(*o, SMALL).color(if on {
                        TEXT()
                    } else {
                        MUTED()
                    }))
                    .fill(if on { CARD() } else { Color32::TRANSPARENT })
                    .stroke(if on {
                        Stroke::new(1.0_f32, BORDER())
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(each, 30.0));
                    if ui.add(b).clicked() && !on {
                        picked = Some(i);
                    }
                }
            });
        });
    picked
}

/// A sidebar entry: icon, label, optional count badge.
pub fn nav_item(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    on: bool,
    badge: Option<&str>,
    compact: bool,
) -> egui::Response {
    let fill = if on {
        ACCENT_SOFT()
    } else {
        Color32::TRANSPARENT
    };
    let color = if on { ACCENT() } else { MUTED() };
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), egui::Sense::click());
    let hovered = resp.hovered();
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::same(8),
        if hovered && !on { pal().hover } else { fill },
    );
    let c = if hovered { TEXT() } else { color };
    let c = if on { ACCENT() } else { c };
    if compact {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            FontId::proportional(18.0),
            c,
        );
    } else {
        painter.text(
            egui::pos2(rect.left() + 14.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            icon,
            FontId::proportional(17.0),
            c,
        );
        painter.text(
            egui::pos2(rect.left() + 44.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::new(BODY, FontFamily::Name("semibold".into())),
            c,
        );
        if let Some(b) = badge {
            let galley =
                painter.layout_no_wrap(b.to_string(), FontId::proportional(SMALL), ACCENT());
            let bw = galley.size().x + 14.0;
            let br = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 10.0 - bw / 2.0, rect.center().y),
                Vec2::new(bw, 20.0),
            );
            painter.rect_filled(br, CornerRadius::same(255), ACCENT_SOFT());
            painter.galley(br.center() - galley.size() / 2.0, galley, ACCENT());
        }
    }
    // A real, named button for screen readers (and the click-through tests).
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if compact {
        resp.on_hover_text(label)
    } else {
        resp
    }
}

/// Draw a toast in the bottom-right corner. Returns false once it's gone.
pub fn toast(ctx: &egui::Context, text: &str, age_secs: f32, bottom_gap: f32) -> bool {
    const SHOW: f32 = 4.0;
    if age_secs > SHOW {
        return false;
    }
    let alpha = ((SHOW - age_secs) / 0.4).clamp(0.0, 1.0);
    egui::Area::new(egui::Id::unique("toast"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-24.0, -bottom_gap))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::new()
                .fill(CARD())
                .stroke(Stroke::new(1.0_f32, BORDER()))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(if is_light() { 30 } else { 110 }),
                })
                .show(ui, |ui| {
                    ui.set_max_width(380.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icon::CIRCLE_CHECK).size(18.0).color(ACCENT()));
                        ui.add(egui::Label::new(RichText::new(text).size(BODY)).wrap());
                    });
                });
        });
    // Redraw only to start the fade and while fading, not every frame.
    let fade_at = SHOW - 0.4;
    ctx.request_repaint_after(if age_secs < fade_at {
        std::time::Duration::from_secs_f32(fade_at - age_secs)
    } else {
        SPIN_FRAME
    });
    true
}

/// How often a spinner moves: 15 times a second looks smooth enough and
/// costs a quarter of drawing every frame (egui's own spinner does that).
pub const SPIN_FRAME: std::time::Duration = std::time::Duration::from_millis(66);
/// For slow glows and pulses.
pub const SLOW_FRAME: std::time::Duration = std::time::Duration::from_millis(250);

/// Draw a turning arc around `c`, and ask for the next frame in SPIN_FRAME.
/// Every spinner on screen shares that one timer.
pub fn paint_spinner(ui: &egui::Ui, c: egui::Pos2, radius: f32, width: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let start = t * 4.0;
    let pts: Vec<egui::Pos2> = (0..=20)
        .map(|k| {
            let a = start + k as f32 / 20.0 * std::f32::consts::TAU * 0.7;
            c + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(pts, Stroke::new(width, color)));
    ui.ctx().request_repaint_after(SPIN_FRAME);
}

/// A spinner in the layout, in place of egui's (which redraws every frame).
pub fn spinner(ui: &mut egui::Ui) -> egui::Response {
    let size = 20.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if ui.is_rect_visible(r) {
        let color = ui.visuals().strong_text_color();
        paint_spinner(ui, r.center(), size / 2.0 - 2.0, 2.5, color);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f64 {
        let f = |v: u8| {
            let c = v as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// House Standard v1.3: every text colour on every surface, both themes
    /// (text ≥ 12.3:1, muted ≥ 6.7:1, small text included, accent and status ≥ 4.5:1), plus the
    /// ink or white on filled accent buttons.
    #[test]
    fn every_text_colour_is_readable_in_both_themes() {
        for (name, p) in [("dark", &DARK), ("light", &LIGHT)] {
            for (fg, fg_name, min) in [
                (p.text, "text", 12.3),
                (p.muted, "muted", 6.7),
                (p.accent, "accent", 4.5),
                (p.success, "success", 4.5),
                (p.warning, "warning", 4.5),
                (p.error, "error", 4.5),
            ] {
                for (bg, bg_name) in [
                    (p.bg, "bg"),
                    (p.side, "sidebar"),
                    (p.card, "card"),
                    (p.control, "control"),
                    (p.hover, "hover"),
                ] {
                    let c = contrast(fg, bg);
                    assert!(c >= min, "{name}: {fg_name} on {bg_name} is {c:.2}:1");
                }
            }
            let button = if name == "dark" { 7.2 } else { 5.1 };
            let c = contrast(p.on_accent, p.accent_btn);
            assert!(c >= button, "{name}: filled button text is {c:.2}:1");
            assert!(
                contrast(p.accent, p.accent_soft) >= 4.5,
                "{name}: selected nav item"
            );
        }
    }
}

#[cfg(test)]
mod glyph_tests {
    use super::*;

    /// Copy buttons need the window toolkit's clipboard support, which is a
    /// separate switch since egui 0.37 (without it, Copy silently does nothing).
    #[test]
    fn the_clipboard_is_switched_on() {
        let toml = include_str!("../Cargo.toml");
        let line = toml
            .lines()
            .find(|l| l.starts_with("eframe"))
            .expect("eframe in Cargo.toml");
        for feature in ["\"clipboard\"", "\"links\""] {
            assert!(line.contains(feature), "eframe needs {feature}: {line}");
        }
    }

    /// Every symbol the app writes can be drawn by its fonts (a missing one
    /// shows as an empty box).
    #[test]
    fn every_symbol_in_the_app_has_a_glyph() {
        let mut chars = std::collections::BTreeSet::new();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![src];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    // Only what the app draws: not comments, the tests at the
                    // end of each file, or the README tree (never on screen).
                    for line in std::fs::read_to_string(&p).unwrap().lines() {
                        if line.starts_with("#[cfg(test)]") {
                            break;
                        }
                        if line.trim_start().starts_with("//") {
                            continue;
                        }
                        chars.extend(line.chars().filter(|c| !c.is_ascii()));
                    }
                }
            }
        }
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        // Box lines for the README's file tree, and the "✕" a test runner
        // prints (only matched, never drawn).
        for c in "─│└├✕".chars() {
            chars.remove(&c);
        }
        let missing: Vec<char> = ctx.fonts_mut(|f| {
            chars
                .iter()
                .copied()
                .filter(|c| {
                    !f.has_glyph(&egui::FontId::proportional(14.0), *c)
                        || !f.has_glyph(&egui::FontId::monospace(14.0), *c)
                })
                .collect()
        });
        assert!(missing.is_empty(), "no glyph for: {missing:?}");
    }

    #[test]
    fn the_rings_arc_sits_on_its_track() {
        let c = egui::pos2(60.0, 60.0);
        let track = super::ring_points(c, 54.0, 1.0);
        for f in [0.0_f32, 0.1, 0.37, 0.5, 0.99, 1.0] {
            let arc = super::ring_points(c, 54.0, f);
            // Every point of the arc is one of the track's points.
            for (a, t) in arc.iter().zip(track.iter()) {
                assert!((*a - *t).length() < 1e-4, "{f}: {a:?} vs {t:?}");
            }
            for a in &arc {
                assert!(((*a - c).length() - 54.0).abs() < 1e-3);
            }
        }
        assert_eq!(track.first().map(|p| p.y), Some(6.0), "starts at the top");
    }
}
