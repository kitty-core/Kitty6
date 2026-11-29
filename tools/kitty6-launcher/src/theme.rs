//! Kitty6's look: a dark theme with one accent colour, and the few widgets
//! the pages are built from (cards, setting rows, switches, segmented
//! choices, the big button, the logo). Drawn with egui's painter; no images.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(12, 13, 17);
pub const SIDE: Color32 = Color32::from_rgb(17, 18, 24);
pub const CARD: Color32 = Color32::from_rgb(23, 25, 32);
pub const CARD_HI: Color32 = Color32::from_rgb(31, 34, 43);
pub const FIELD: Color32 = Color32::from_rgb(15, 16, 21);
pub const LINE: Color32 = Color32::from_rgb(40, 43, 54);
pub const TEXT: Color32 = Color32::from_rgb(228, 230, 237);
pub const DIM: Color32 = Color32::from_rgb(146, 151, 168);
pub const FAINT: Color32 = Color32::from_rgb(98, 103, 120);
pub const ACCENT: Color32 = Color32::from_rgb(255, 88, 138);
pub const ACCENT_HI: Color32 = Color32::from_rgb(255, 122, 162);
pub const ACCENT_LO: Color32 = Color32::from_rgb(120, 38, 68);
pub const OK: Color32 = Color32::from_rgb(86, 204, 146);
pub const WARN: Color32 = Color32::from_rgb(242, 184, 75);
pub const BAD: Color32 = Color32::from_rgb(240, 96, 96);

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(21.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(14.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.5, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();
        let sp = &mut s.spacing;
        sp.item_spacing = vec2(10.0, 8.0);
        sp.button_padding = vec2(14.0, 6.0);
        sp.interact_size = vec2(40.0, 30.0);
        sp.combo_width = 220.0;
        sp.slider_width = 220.0;
        sp.text_edit_width = 260.0;
        sp.window_margin = Margin::same(16);
        sp.menu_margin = Margin::same(8);
        sp.scroll.bar_width = 8.0;
        s.interaction.selectable_labels = false;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = st(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = FIELD;
        v.text_edit_bg_color = Some(FIELD);
        v.faint_bg_color = CARD_HI;
        v.code_bg_color = FIELD;
        v.hyperlink_color = ACCENT_HI;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.override_text_color = None;
        v.selection.bg_fill = with_alpha(ACCENT, 90);
        v.selection.stroke = st(1.0, ACCENT_HI);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.striped = false;
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: with_alpha(Color32::BLACK, 120) };
        v.window_shadow = v.popup_shadow;

        let r = CornerRadius::same(8);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = st(1.0, LINE);
        w.noninteractive.fg_stroke = st(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = st(1.0, LINE);
        w.inactive.fg_stroke = st(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = Color32::from_rgb(40, 44, 56);
        w.hovered.weak_bg_fill = Color32::from_rgb(40, 44, 56);
        w.hovered.bg_stroke = st(1.0, with_alpha(ACCENT, 140));
        w.hovered.fg_stroke = st(1.5, Color32::WHITE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = ACCENT_LO;
        w.active.weak_bg_fill = ACCENT_LO;
        w.active.bg_stroke = st(1.0, ACCENT);
        w.active.fg_stroke = st(1.5, Color32::WHITE);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open = w.active;
    });
}

/// A card: the pages' blocks.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(st(1.0, LINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A card's title and a line under it.
pub fn card_title(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).size(16.5).strong().color(TEXT));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(12.5).color(DIM));
    }
    ui.add_space(6.0);
}

/// A page's heading.
pub fn page_title(ui: &mut Ui, title: &str, sub: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(26.0).strong().color(TEXT));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).size(13.5).color(DIM));
    }
    ui.add_space(10.0);
}

/// A row: name and help on the left, the control on the right.
pub fn row<R>(ui: &mut Ui, name: &str, help: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui
        .horizontal(|ui| {
            let w = ui.available_width();
            let left = (w * 0.48).max(220.0);
            ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left);
                ui.label(RichText::new(name).color(TEXT));
                if !help.is_empty() {
                    ui.label(RichText::new(help).size(12.0).color(DIM));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), control).inner
        })
        .inner;
    ui.add_space(4.0);
    r
}

pub fn separator(ui: &mut Ui) {
    ui.add_space(2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, LINE);
    ui.add_space(6.0);
}

/// An on/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(44.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    if ui.is_rect_visible(rect) {
        let enabled = ui.is_enabled();
        let off_bg = if resp.hovered() { Color32::from_rgb(56, 60, 74) } else { Color32::from_rgb(46, 49, 61) };
        let mut bg = lerp(off_bg, ACCENT, t);
        if !enabled {
            bg = with_alpha(bg, 90);
        }
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(12), bg);
        let r = rect.height() / 2.0 - 3.0;
        let x = egui::lerp((rect.left() + r + 3.0)..=(rect.right() - r - 3.0), t);
        p.circle_filled(pos2(x, rect.center().y), r, if enabled { Color32::WHITE } else { DIM });
    }
    resp
}

/// A row of choices, one picked. Returns true when the pick changed.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new().fill(FIELD).corner_radius(CornerRadius::same(9)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, label) in options {
                let picked = *value == *v;
                let galley_w = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.5), TEXT).size().x;
                let (rect, resp) = ui.allocate_exact_size(vec2(galley_w + 24.0, 28.0), Sense::click());
                let fill = if picked {
                    ACCENT
                } else if resp.hovered() {
                    CARD_HI
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                let color = if picked { Color32::WHITE } else if resp.hovered() { TEXT } else { DIM };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.5), color);
                if resp.clicked() && !picked {
                    *value = v.clone();
                    changed = true;
                }
            }
        });
    });
    changed
}

/// The big accent button (`danger`: red, for Stop).
pub fn big_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool, danger: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let t = ui.ctx().animate_bool(resp.id.with("hover"), resp.hovered() && enabled);
    let (base, hi) = if danger { (Color32::from_rgb(200, 62, 72), Color32::from_rgb(226, 84, 94)) } else { (ACCENT, ACCENT_HI) };
    let fill = if enabled { lerp(base, hi, t) } else { Color32::from_rgb(52, 55, 68) };
    let p = ui.painter();
    if enabled {
        // A soft glow under it.
        for i in 1..=4 {
            let g = rect.expand(i as f32 * 2.5 * (0.6 + 0.4 * t));
            p.rect_filled(g, CornerRadius::same(14 + i * 2), with_alpha(base, (18 - i * 3) as u8));
        }
    }
    p.rect_filled(rect, CornerRadius::same(14), fill);
    // The play triangle or the stop square, then the word.
    let font = FontId::proportional(size.y * 0.36);
    let galley = p.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let icon = size.y * 0.30;
    let total = icon + 12.0 + galley.size().x;
    let x0 = rect.center().x - total / 2.0;
    let cy = rect.center().y;
    let col = if enabled { Color32::WHITE } else { DIM };
    if danger {
        p.rect_filled(Rect::from_min_size(pos2(x0, cy - icon / 2.0), vec2(icon, icon)), CornerRadius::same(3), col);
    } else {
        p.add(Shape::convex_polygon(
            vec![pos2(x0, cy - icon / 1.7), pos2(x0 + icon, cy), pos2(x0, cy + icon / 1.7)],
            col,
            Stroke::NONE,
        ));
    }
    p.galley(pos2(x0 + icon + 12.0, cy - galley.size().y / 2.0), galley, col);
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::NotAllowed })
}

/// A plain button in the card colour with an accent edge on hover.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).size(13.5)).min_size(vec2(0.0, 30.0)))
}

/// A button in the accent colour.
pub fn accent_button(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.5).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .min_size(vec2(0.0, 30.0)),
    )
}

/// A small rounded label.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let size = galley.size() + vec2(16.0, 8.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(255), with_alpha(color, 30));
    ui.painter().rect_stroke(rect, CornerRadius::same(255), st(1.0, with_alpha(color, 90)), StrokeKind::Inside);
    ui.painter().galley(rect.min + vec2(8.0, 4.0), galley, color);
    resp
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Ok,
    Warn,
    Bad,
    Busy,
    Info,
}

impl State {
    pub fn color(self) -> Color32 {
        match self {
            State::Ok => OK,
            State::Warn => WARN,
            State::Bad => BAD,
            State::Busy => ACCENT,
            State::Info => DIM,
        }
    }
}

/// A round status mark: a tick, a cross, an exclamation, a spinner or a dot.
pub fn status_mark(ui: &mut Ui, state: State, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let c = rect.center();
    let col = state.color();
    let p = ui.painter();
    p.circle_filled(c, size / 2.0, with_alpha(col, 38));
    p.circle_stroke(c, size / 2.0 - 0.5, st(1.0, with_alpha(col, 120)));
    let s = size * 0.22;
    let st = st(2.0, col);
    match state {
        State::Ok => {
            p.line_segment([c + vec2(-s, 0.0), c + vec2(-s * 0.3, s * 0.7)], st);
            p.line_segment([c + vec2(-s * 0.3, s * 0.7), c + vec2(s * 1.1, -s * 0.8)], st);
        }
        State::Bad => {
            p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], st);
            p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st);
        }
        State::Warn => {
            p.line_segment([c + vec2(0.0, -s * 1.1), c + vec2(0.0, s * 0.3)], st);
            p.circle_filled(c + vec2(0.0, s * 0.95), 1.4, col);
        }
        State::Busy => {
            let t = ui.input(|i| i.time) as f32;
            let r = size / 2.0 - 4.0;
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = t * 5.0 + i as f32 / 20.0 * std::f32::consts::PI * 1.4;
                    c + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            p.add(Shape::line(pts, st));
            ui.ctx().request_repaint();
        }
        State::Info => {
            p.circle_filled(c, 3.0, col);
        }
    }
    resp
}

/// Kitty6's mark: a cat's head, in the accent colour, `size` across.
pub fn logo(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let r = size * 0.36;
    let head = center + vec2(0.0, size * 0.08);
    let ear = |dx: f32| {
        vec![
            head + vec2(dx * r * 0.95, -r * 0.35),
            head + vec2(dx * r * 0.82, -r * 1.45),
            head + vec2(dx * r * 0.18, -r * 0.88),
        ]
    };
    painter.add(Shape::convex_polygon(ear(-1.0), color, Stroke::NONE));
    painter.add(Shape::convex_polygon(ear(1.0), color, Stroke::NONE));
    painter.circle_filled(head, r, color);
    let eye = BG;
    painter.circle_filled(head + vec2(-r * 0.38, -r * 0.05), r * 0.13, eye);
    painter.circle_filled(head + vec2(r * 0.38, -r * 0.05), r * 0.13, eye);
    painter.add(Shape::convex_polygon(
        vec![head + vec2(-r * 0.1, r * 0.22), head + vec2(r * 0.1, r * 0.22), head + vec2(0.0, r * 0.34)],
        eye,
        Stroke::NONE,
    ));
}

/// The window's icon: the same cat's head, 64 pixels square.
pub fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let f = n as f32;
    let (cx, cy, r) = (f / 2.0, f / 2.0 + f * 0.08, f * 0.36);
    let tri = |p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        let s = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1);
        let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
        !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
    };
    for y in 0..n {
        for x in 0..n {
            let mut cover = 0u32;
            // 4x4 samples a pixel for smooth edges.
            for sy in 0..4 {
                for sx in 0..4 {
                    let p = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                    let inside = (p.0 - cx).powi(2) + (p.1 - cy).powi(2) <= r * r
                        || [-1.0f32, 1.0].iter().any(|dx| {
                            tri(
                                p,
                                (cx + dx * r * 0.95, cy - r * 0.35),
                                (cx + dx * r * 0.82, cy - r * 1.45),
                                (cx + dx * r * 0.18, cy - r * 0.88),
                            )
                        });
                    let eye = [(-0.38f32, -0.05f32), (0.38, -0.05)]
                        .iter()
                        .any(|(ex, ey)| (p.0 - (cx + ex * r)).powi(2) + (p.1 - (cy + ey * r)).powi(2) <= (r * 0.13).powi(2));
                    if inside && !eye {
                        cover += 1;
                    }
                }
            }
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[ACCENT.r(), ACCENT.g(), ACCENT.b(), (cover * 255 / 16) as u8]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

/// A number tile for the live readout.
pub fn stat(ui: &mut Ui, label: &str, value: &str, sub: &str, width: f32) {
    egui::Frame::new()
        .fill(FIELD)
        .stroke(st(1.0, LINE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.label(RichText::new(label).size(11.5).color(FAINT).strong());
            ui.label(RichText::new(value).size(24.0).strong().color(TEXT));
            ui.label(RichText::new(sub).size(11.5).color(DIM));
        });
}

/// A thin progress bar in the accent colour (`None`: an endless one).
pub fn progress(ui: &mut Ui, fraction: Option<f32>, text: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), FIELD);
    match fraction {
        Some(f) => {
            let mut r = rect;
            r.set_width(rect.width() * f.clamp(0.0, 1.0));
            p.rect_filled(r, CornerRadius::same(4), ACCENT);
        }
        None => {
            let t = (ui.input(|i| i.time) as f32 * 0.6).fract();
            let seg = rect.width() * 0.25;
            let x = rect.left() - seg + (rect.width() + seg) * t;
            let r = Rect::from_min_max(pos2(x.max(rect.left()), rect.top()), pos2((x + seg).min(rect.right()), rect.bottom()));
            p.rect_filled(r, CornerRadius::same(4), ACCENT);
            ui.ctx().request_repaint();
        }
    }
    if !text.is_empty() {
        ui.label(RichText::new(text).size(12.0).color(DIM));
    }
}

/// A line of `w` points in `c`.
pub fn st(w: f32, c: Color32) -> Stroke {
    Stroke { width: w, color: c }
}
