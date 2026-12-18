//! Small drawn pieces (from Veyron): formatting, glyphs, the logo.

use eframe::egui::{self, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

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

/// Purge's mark (theme::LOGO_*) drawn as shapes into `r`.
pub fn logo(p: &Painter, r: Rect) {
    let k = r.width() / 256.0;
    let at = |q: [f32; 2]| pos2(r.left() + q[0] * k, r.top() + q[1] * k);
    let tile = Rect::from_min_max(at([16.0, 16.0]), at([240.0, 240.0]));
    p.rect_filled(tile, egui::CornerRadius::same((56.0 * k).round() as u8), theme::LOGO_TILE);
    let w = theme::LOGO_STROKE * k;
    let place = |q: [f32; 2]| at(theme::logo_pt(q));
    // The P as one rounded stroke: stem up, across, round the bowl, back to the stem.
    let center = place(theme::LOGO_BOWL_CENTER);
    let radius = theme::LOGO_BOWL_R * theme::LOGO_SCALE * k;
    let mut pts = vec![place(theme::LOGO_STEM[0]), place(theme::LOGO_STEM[1]), place(theme::LOGO_BOWL_TOP[1])];
    for i in 1..=16 {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 16.0;
        pts.push(center + vec2(a.cos(), a.sin()) * radius);
    }
    pts.push(place(theme::LOGO_BOWL_BOTTOM[0]));
    p.add(Shape::line(pts.clone(), Stroke::new(w, theme::INK)));
    for q in [pts[0], pts[1], *pts.last().unwrap_or(&pts[0])] {
        p.circle_filled(q, w / 2.0, theme::INK);
    }
    p.circle_filled(place(theme::LOGO_DOT), theme::LOGO_DOT_R * theme::LOGO_SCALE * k, theme::ACCENT);
}
