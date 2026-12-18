//! Small drawn pieces (from Veyron): formatting and glyphs.

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

use crate::theme;

pub fn fmt_bytes(b: u64) -> String {
    const K: f64 = 1024.0;
    let b = b as f64;
    if b >= K * K * K {
        format!("{:.2} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.0} MB", b / (K * K))
    } else if b >= K {
        format!("{:.0} KB", b / K)
    } else if b > 0.0 {
        format!("{b:.0} B")
    } else {
        "—".into()
    }
}

pub fn fmt_date(d: Option<(u16, u8, u8)>) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match d {
        Some((y, m, day)) => format!("{day} {} {y}", M[(m.clamp(1, 12) - 1) as usize]),
        None => "—".into(),
    }
}

pub fn chevron(p: &Painter, c: Pos2, open: bool, color: Color32) {
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    p.add(Shape::line(pts, Stroke::new(1.3, color)));
}

pub fn sort_arrow(p: &Painter, c: Pos2, desc: bool, color: Color32) {
    let (a, b) = if desc { (-2.0, 2.0) } else { (2.0, -2.0) };
    p.add(Shape::line(vec![c + vec2(-3.5, a), c + vec2(0.0, b), c + vec2(3.5, a)], Stroke::new(1.2, color)));
}

pub fn magnifier(p: &Painter, c: Pos2, color: Color32) {
    p.circle_stroke(c + vec2(-1.5, -1.5), 5.0, Stroke::new(1.3, color));
    p.line_segment([c + vec2(2.2, 2.2), c + vec2(6.0, 6.0)], Stroke::new(1.5, color));
}

/// Stand-in for a program without an icon: a small window.
pub fn generic_exe(p: &Painter, r: Rect) {
    let r = r.shrink(2.0);
    p.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.2, theme::GLYPH), StrokeKind::Inside);
    p.line_segment([pos2(r.left(), r.top() + 4.0), pos2(r.right(), r.top() + 4.0)], Stroke::new(1.2, theme::GLYPH));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub fn glyph(p: &Painter, c: Pos2, g: Glyph, color: Color32) {
    let s = Stroke::new(1.2, color);
    match g {
        Glyph::Minimize => {
            p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
        }
        Glyph::Maximize => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::splat(10.0)), CornerRadius::same(1), s, StrokeKind::Inside);
        }
        Glyph::Restore => {
            p.rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), Vec2::splat(8.0)), CornerRadius::same(1), s, StrokeKind::Inside);
            p.add(Shape::line(vec![c + vec2(-2.0, -3.0), c + vec2(-2.0, -5.0), c + vec2(5.0, -5.0), c + vec2(5.0, 2.0), c + vec2(3.0, 2.0)], s));
        }
        Glyph::Close => {
            p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
            p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], s);
        }
    }
}

/// Rounded pill with a count, as shown next to group names.
pub fn badge(p: &Painter, left: Pos2, n: usize) -> f32 {
    let galley = p.layout_no_wrap(n.to_string(), theme::text(11.0), theme::INK2);
    let w = galley.size().x + 12.0;
    let r = Rect::from_min_size(pos2(left.x, left.y - 9.0), vec2(w.max(20.0), 18.0));
    p.rect_filled(r, CornerRadius::same(9), theme::HOVER_STRONG);
    p.galley(pos2(r.center().x - galley.size().x / 2.0, r.center().y - galley.size().y / 2.0), galley, theme::INK2);
    r.right()
}


/// A checkbox drawn into `r` (about 16 px): on, off, or partly on.
pub fn checkbox(p: &Painter, c: Pos2, on: bool, partial: bool, hovered: bool) {
    let r = Rect::from_center_size(c, vec2(16.0, 16.0));
    if on || partial {
        p.rect_filled(r, CornerRadius::same(4), if hovered { Color32::from_rgb(0x6c, 0xcd, 0xff) } else { theme::ACCENT });
        let ink = Color32::from_rgb(0x0b, 0x1a, 0x24);
        if on {
            p.add(Shape::line(vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0), c + vec2(4.5, -3.5)], Stroke::new(1.8, ink)));
        } else {
            p.line_segment([c + vec2(-4.0, 0.0), c + vec2(4.0, 0.0)], Stroke::new(1.8, ink));
        }
    } else {
        p.rect_filled(r, CornerRadius::same(4), if hovered { theme::HOVER_STRONG } else { theme::CONTROL });
        p.rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, theme::alpha(theme::INK2, 0.6)), StrokeKind::Inside);
    }
}

/// A Fluent toggle switch centred at `c` (40 x 20).
pub fn switch(p: &Painter, c: Pos2, on: bool, hovered: bool, enabled: bool) {
    let r = Rect::from_center_size(c, vec2(40.0, 20.0));
    let knob_x = if on { r.right() - 10.0 } else { r.left() + 10.0 };
    if on {
        let fill = if !enabled { theme::INK3 } else if hovered { Color32::from_rgb(0x6c, 0xcd, 0xff) } else { theme::ACCENT };
        p.rect_filled(r, CornerRadius::same(10), fill);
        p.circle_filled(pos2(knob_x, c.y), if hovered { 7.0 } else { 6.0 }, Color32::from_rgb(0x0b, 0x1a, 0x24));
    } else {
        p.rect_filled(r, CornerRadius::same(10), if hovered { theme::HOVER_STRONG } else { theme::CONTROL });
        p.rect_stroke(r, CornerRadius::same(10), Stroke::new(1.0, theme::alpha(theme::INK2, if enabled { 0.7 } else { 0.35 })), StrokeKind::Inside);
        p.circle_filled(pos2(knob_x, c.y), if hovered { 6.0 } else { 5.0 }, if enabled { theme::INK2 } else { theme::INK3 });
    }
}

/// A rating or state tag: coloured text on a faint fill.
pub fn tag(p: &Painter, right_or_left: Pos2, text: &str, color: Color32, align_right: bool) -> Rect {
    let galley = p.layout_no_wrap(text.to_owned(), theme::text(11.5), color);
    let w = galley.size().x + 14.0;
    let left = if align_right { right_or_left.x - w } else { right_or_left.x };
    let r = Rect::from_min_size(pos2(left, right_or_left.y - 10.0), vec2(w, 20.0));
    p.rect_filled(r, CornerRadius::same(10), theme::alpha(color, 0.14));
    p.galley(pos2(r.center().x - galley.size().x / 2.0, r.center().y - galley.size().y / 2.0), galley, color);
    r
}

/// One line of text cut with an ellipsis to fit `width`.
pub fn truncate(p: &Painter, text: &str, size: f32, color: Color32, width: f32) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(text.to_owned(), crate::theme::text(size), color);
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    p.layout_job(job)
}

/// "1 game", "3 games".
pub fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {}", noun.strip_suffix('s').unwrap_or(noun)) } else { format!("{n} {noun}") }
}
