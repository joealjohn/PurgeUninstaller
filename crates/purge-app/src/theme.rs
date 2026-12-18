#![allow(dead_code)] // the palette is shared with Veyron; not every token is used yet
//! Veyron's dark palette and sizes (Windows 11 Fluent dark tokens), shared so
//! Purge and Veyron look like one family: a #202020 window, translucent white
//! layers and strokes, one accent.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};

// ---- surfaces (white overlays on the window colour) ----
pub const WINDOW: Color32 = Color32::from_rgb(0x20, 0x20, 0x20);
pub const LAYER: Color32 = Color32::from_rgba_premultiplied(9, 9, 9, 9); // 3.5 %
pub const LAYER_STRONG: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15); // 6 %
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(11, 11, 11, 11); // 4.5 %
pub const HOVER_STRONG: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20); // 8 %
pub const STROKE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18); // 7 %
pub const STROKE_STRONG: Color32 = Color32::from_rgba_premultiplied(31, 31, 31, 31); // 12 %
pub const CONTROL: Color32 = Color32::from_rgba_premultiplied(15, 15, 15, 15);
pub const GLYPH: Color32 = Color32::from_rgba_premultiplied(107, 107, 107, 107); // 42 %

// ---- text ----
pub const INK: Color32 = Color32::from_rgb(0xf1, 0xf2, 0xf6);
pub const INK2: Color32 = Color32::from_rgb(0xa9, 0xad, 0xbb);
pub const INK3: Color32 = Color32::from_rgb(0x6f, 0x73, 0x84);

pub const ACCENT: Color32 = Color32::from_rgb(0x4c, 0xc2, 0xff);
pub const DANGER: Color32 = Color32::from_rgb(0xff, 0x6a, 0x5c);
pub const CLOSE_HOVER: Color32 = Color32::from_rgb(0xc4, 0x2b, 0x1c);

// ---- resources ----
pub const CPU: Color32 = Color32::from_rgb(0x46, 0xcf, 0xf4);
pub const MEM: Color32 = Color32::from_rgb(0x9b, 0x8c, 0xff);
pub const IO: Color32 = Color32::from_rgb(0xf4, 0xb4, 0x46);
pub const NET: Color32 = Color32::from_rgb(0x4f, 0xd1, 0x8b);
pub const GPU: Color32 = Color32::from_rgb(0xff, 0x7a, 0xa8);

// ---- process list sections ----
pub const GROUP_APPS: Color32 = Color32::from_rgb(0x4c, 0xc2, 0xff);
pub const GROUP_BACKGROUND: Color32 = Color32::from_rgb(0xf2, 0x8c, 0xb8);
pub const GROUP_WINDOWS: Color32 = Color32::from_rgb(0x9a, 0xab, 0xbf);

// ---- sizes ----
pub const TOOLBAR_H: f32 = 48.0;
pub const SEARCH_W: f32 = 480.0;
pub const VITALS_H: f32 = 128.0;
pub const FIGURE: f32 = 34.0;
pub const DETAILS_W: f32 = 348.0;
pub const ROW_H: f32 = 36.0;
pub const ICON: f32 = 20.0;
pub const CHART_STROKE: f32 = 1.5;
pub const RADIUS: CornerRadius = CornerRadius::same(8);

/// Bold-ish family for titles and numbers.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

/// `rgba(c, a)`: a colour at the given opacity (0..1).
pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

// ---- heat map: how busy a cell is, as a fill opacity (max 0.34) ----
const HEAT: Color32 = Color32::from_rgb(244, 170, 60);
const HEAT_MAX: f32 = 0.34;

fn heat_fill(t: f32) -> Color32 {
    if t <= 0.0 {
        return Color32::TRANSPARENT;
    }
    // Anything past the minimum shows at least faintly.
    alpha(HEAT, HEAT_MAX * (0.25 + 0.75 * t.min(1.0)))
}
/// Disk size: from 200 MB up to fully shaded at 4 GB.
pub fn heat_size(bytes: u64) -> Color32 {
    const MIN: f32 = 200.0 * 1048576.0;
    const FULL: f32 = 4096.0 * 1048576.0;
    let b = bytes as f32;
    heat_fill(if b < MIN { 0.0 } else { (b - MIN) / (FULL - MIN) })
}

fn load_font(fonts: &mut FontDefinitions, name: &str, file: &str) -> bool {
    match std::fs::read(format!(r"C:\Windows\Fonts\{file}")) {
        Ok(bytes) => {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            true
        }
        Err(_) => false,
    }
}

pub fn apply(ctx: &egui::Context) {
    // Segoe UI Variable like Windows 11 itself; YaHei covers CJK names,
    // Segoe UI Symbol the arrows and marks. egui's own fonts stay as a last fallback.
    let mut fonts = FontDefinitions::default();
    let mut sans = Vec::new();
    if load_font(&mut fonts, "segoe-var", "SegUIVar.ttf") {
        sans.push("segoe-var".to_string());
    } else if load_font(&mut fonts, "segoe", "segoeui.ttf") {
        sans.push("segoe".to_string());
    }
    // YaHei (CJK, ~20 MB) is left out to keep memory low.
    for (name, file) in [("symbol", "seguisym.ttf")] {
        if load_font(&mut fonts, name, file) {
            sans.push(name.into());
        }
    }
    let mut strong_fam = Vec::new();
    if load_font(&mut fonts, "segoe-sb", "seguisb.ttf") {
        strong_fam.push("segoe-sb".to_string());
    }
    strong_fam.extend(sans.iter().cloned());
    let base: Vec<String> = fonts.families[&FontFamily::Proportional].clone();
    let prop = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    *prop = sans.iter().cloned().chain(base.iter().cloned()).collect();
    strong_fam.extend(base);
    fonts.families.insert(FontFamily::Name("strong".into()), strong_fam);
    if load_font(&mut fonts, "cascadia", "CascadiaMono.ttf") {
        fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "cascadia".into());
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = WINDOW;
    v.window_fill = Color32::from_rgb(0x2c, 0x2d, 0x34);
    v.window_stroke = Stroke::new(1.0, STROKE_STRONG);
    v.extreme_bg_color = Color32::from_rgb(0x1c, 0x1c, 0x1c);
    v.override_text_color = Some(INK);
    v.selection.bg_fill = alpha(ACCENT, 0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    let r = CornerRadius::same(4);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK2);
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.inactive.weak_bg_fill = CONTROL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, STROKE);
    v.widgets.hovered.bg_fill = HOVER_STRONG;
    v.widgets.hovered.weak_bg_fill = HOVER_STRONG;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, STROKE_STRONG);
    v.widgets.active.bg_fill = LAYER;
    v.widgets.active.weak_bg_fill = LAYER;
    ctx.set_visuals(v);

    ctx.global_style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, text(11.0)),
            (TextStyle::Body, text(13.0)),
            (TextStyle::Button, text(13.0)),
            (TextStyle::Heading, strong(20.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.interaction.tooltip_delay = 0.4;
    });
}

/// Purge's mark (logo concept A, "Full stop") on the 256 grid: a P followed
/// by a full stop — the program is gone, nothing comes after it. The P is
/// light and the dot takes the accent, as Veyron's mark splits its two arms.
/// Drawn from the concept's 256-unit geometry, scaled into the dark tile.
pub const LOGO_TILE: Color32 = Color32::from_rgb(0x16, 0x1a, 0x21);
/// How much of the tile the mark spans, around the tile's centre.
pub const LOGO_SCALE: f32 = 0.74;
const LOGO_STROKE_RAW: f32 = 32.0;
pub const LOGO_STROKE: f32 = LOGO_STROKE_RAW * LOGO_SCALE;

/// A point of the concept geometry, placed in the tile (both on the 256 grid).
pub fn logo_pt(p: [f32; 2]) -> [f32; 2] {
    [128.0 + (p[0] - 129.0) * LOGO_SCALE, 128.0 + (p[1] - 128.0) * LOGO_SCALE]
}
/// Stem bottom, stem top, bowl's right-hand centre, bowl bottom.
pub const LOGO_STEM: [[f32; 2]; 2] = [[78.0, 204.0], [78.0, 52.0]];
pub const LOGO_BOWL_TOP: [[f32; 2]; 2] = [[78.0, 52.0], [128.0, 52.0]];
pub const LOGO_BOWL_BOTTOM: [[f32; 2]; 2] = [[78.0, 140.0], [128.0, 140.0]];
pub const LOGO_BOWL_CENTER: [f32; 2] = [128.0, 96.0];
pub const LOGO_BOWL_R: f32 = 44.0;
pub const LOGO_DOT: [f32; 2] = [176.0, 196.0];
pub const LOGO_DOT_R: f32 = 20.0;

/// The mark as straight RGBA pixels, anti-aliased from distance fields, for
/// the window and taskbar icon.
pub fn logo_rgba(size: u32) -> Vec<u8> {
    let s = 256.0 / size as f32;
    let seg = |p: [f32; 2], a: [f32; 2], b: [f32; 2]| -> f32 {
        let (abx, aby, apx, apy) = (b[0] - a[0], b[1] - a[1], p[0] - a[0], p[1] - a[1]);
        let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
        ((apx - abx * t).powi(2) + (apy - aby * t).powi(2)).sqrt()
    };
    let (stem, top, bottom) = (LOGO_STEM.map(logo_pt), LOGO_BOWL_TOP.map(logo_pt), LOGO_BOWL_BOTTOM.map(logo_pt));
    let (c, r) = (logo_pt(LOGO_BOWL_CENTER), LOGO_BOWL_R * LOGO_SCALE);
    let (dot, dot_r) = (logo_pt(LOGO_DOT), LOGO_DOT_R * LOGO_SCALE);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let p = [(x as f32 + 0.5) * s, (y as f32 + 0.5) * s];
            let (qx, qy) = ((p[0] - 128.0).abs() - 56.0, (p[1] - 128.0).abs() - 56.0);
            let tile_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 56.0;
            // The bowl's right half: distance to the arc where it exists, else to its ends.
            let arc = if p[0] >= c[0] {
                (((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt() - r).abs()
            } else {
                f32::INFINITY
            };
            let p_d = seg(p, stem[0], stem[1]).min(seg(p, top[0], top[1])).min(seg(p, bottom[0], bottom[1])).min(arc) - LOGO_STROKE / 2.0;
            let dot_d = ((p[0] - dot[0]).powi(2) + (p[1] - dot[1]).powi(2)).sqrt() - dot_r;
            let cover = |d: f32| (0.5 - d / s).clamp(0.0, 1.0);
            let mut px = [LOGO_TILE.r() as f32, LOGO_TILE.g() as f32, LOGO_TILE.b() as f32];
            for (k, col) in [(cover(p_d), INK), (cover(dot_d), ACCENT)] {
                for (ch, v) in px.iter_mut().zip([col.r(), col.g(), col.b()]) {
                    *ch += (v as f32 - *ch) * k;
                }
            }
            out.extend([px[0].round() as u8, px[1].round() as u8, px[2].round() as u8, (cover(tile_d) * 255.0).round() as u8]);
        }
    }
    out
}
