//! Kitty6's look, as one small system: a neutral dark palette with a single
//! accent, Inter in two weights on a fixed type scale, an 8-point spacing
//! grid, 1-point separators in place of cards, and one set of thin-stroke
//! icons drawn as vector shapes. The widgets the pages are made of live
//! here (buttons, rows that fold under their label when the window is
//! narrow, switches, segmented choices, status marks).

use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Galley, Id, Layout,
    Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, TextWrapMode, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetText, WidgetType, pos2, vec2,
};

// ---- palette ---------------------------------------------------------------------------------

/// The page.
pub const BG: Color32 = Color32::from_rgb(14, 15, 18);
/// The sidebar and the status bar.
pub const CHROME: Color32 = Color32::from_rgb(18, 19, 23);
/// Fields, tracks, secondary buttons.
pub const RAISED: Color32 = Color32::from_rgb(27, 29, 34);
pub const RAISED_HI: Color32 = Color32::from_rgb(35, 38, 44);
pub const RAISED_LO: Color32 = Color32::from_rgb(22, 23, 27);
/// Separators.
pub const LINE: Color32 = Color32::from_rgb(36, 38, 44);
/// Borders of controls.
pub const EDGE: Color32 = Color32::from_rgb(48, 51, 59);
pub const EDGE_HI: Color32 = Color32::from_rgb(70, 74, 84);
pub const TEXT: Color32 = Color32::from_rgb(236, 237, 240);
pub const TEXT_2: Color32 = Color32::from_rgb(160, 164, 174);
pub const TEXT_3: Color32 = Color32::from_rgb(108, 112, 122);
/// The one accent: the Play button, the picked page, switches that are on, focus.
pub const ACCENT: Color32 = Color32::from_rgb(255, 61, 110);
pub const ACCENT_HI: Color32 = Color32::from_rgb(255, 92, 134);
pub const ACCENT_LO: Color32 = Color32::from_rgb(222, 44, 92);
pub const OK: Color32 = Color32::from_rgb(64, 200, 140);
pub const WARN: Color32 = Color32::from_rgb(232, 176, 72);
pub const BAD: Color32 = Color32::from_rgb(236, 92, 92);

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

// ---- spacing and type ------------------------------------------------------------------------

/// The spacing grid: 4, 8, 12, 16, 24, 32, 48.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;
pub const S6: f32 = 32.0;
pub const S7: f32 = 48.0;

/// Control height.
pub const CONTROL_H: f32 = 32.0;

/// The type scale.
pub const T_CAPTION: f32 = 12.0;
pub const T_SMALL: f32 = 13.0;
pub const T_BODY: f32 = 14.0;
pub const T_SECTION: f32 = 15.0;
pub const T_TITLE: f32 = 22.0;
pub const T_HERO: f32 = 28.0;
pub const T_STAT: f32 = 22.0;

fn semibold_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

/// Text in the regular weight.
pub fn txt(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s).size(size).color(color)
}

/// Text in the semibold weight.
pub fn strong(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s).family(semibold_family()).size(size).color(color)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/Inter-Regular.ttf"))));
    fonts.font_data.insert("Inter SemiBold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/Inter-SemiBold.ttf"))));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(FontFamily::Proportional, std::iter::once("Inter".to_owned()).chain(fallback.iter().cloned()).collect());
    fonts.families.insert(semibold_family(), std::iter::once("Inter SemiBold".to_owned()).chain(fallback.iter().cloned()).collect());
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, semibold(T_TITLE)),
            (TextStyle::Body, regular(T_BODY)),
            (TextStyle::Button, regular(T_BODY)),
            (TextStyle::Small, regular(T_CAPTION)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();
        let sp = &mut s.spacing;
        sp.item_spacing = vec2(S2, S2);
        sp.button_padding = vec2(S3, 6.0);
        sp.interact_size = vec2(40.0, CONTROL_H);
        sp.combo_width = 200.0;
        sp.slider_width = 200.0;
        sp.text_edit_width = 240.0;
        sp.window_margin = Margin::same(16);
        sp.menu_margin = Margin::same(6);
        sp.icon_width = 14.0;
        sp.icon_width_inner = 8.0;
        sp.scroll = egui::style::ScrollStyle::thin();
        sp.scroll.bar_width = 6.0;
        sp.scroll.floating = true;
        sp.tooltip_width = 360.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = RAISED_LO;
        v.window_stroke = st(1.0, EDGE);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = RAISED_LO;
        v.text_edit_bg_color = Some(RAISED_LO);
        v.faint_bg_color = RAISED;
        v.code_bg_color = RAISED_LO;
        v.hyperlink_color = TEXT;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.override_text_color = None;
        v.selection.bg_fill = with_alpha(ACCENT, 70);
        v.selection.stroke = st(1.0, ACCENT);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.5 };
        v.striped = false;
        v.indent_has_left_vline = false;
        v.collapsing_header_frame = false;
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: with_alpha(Color32::BLACK, 110) };
        v.window_shadow = v.popup_shadow;
        v.disabled_alpha = 0.45;

        let r = CornerRadius::same(6);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG;
        w.noninteractive.weak_bg_fill = BG;
        w.noninteractive.bg_stroke = st(1.0, LINE);
        w.noninteractive.fg_stroke = st(1.0, TEXT_2);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = RAISED;
        w.inactive.weak_bg_fill = RAISED;
        w.inactive.bg_stroke = st(1.0, EDGE);
        w.inactive.fg_stroke = st(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = RAISED_HI;
        w.hovered.weak_bg_fill = RAISED_HI;
        w.hovered.bg_stroke = st(1.0, EDGE_HI);
        w.hovered.fg_stroke = st(1.0, TEXT);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = RAISED_LO;
        w.active.weak_bg_fill = RAISED_LO;
        w.active.bg_stroke = st(1.0, ACCENT);
        w.active.fg_stroke = st(1.0, TEXT);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open = w.active;
        w.open.bg_stroke = st(1.0, EDGE_HI);
    });
}

// ---- icons -----------------------------------------------------------------------------------

/// One icon set: 16-point squares, 1.5-point strokes, square ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Play,
    Stop,
    Sliders,
    Keyboard,
    Checklist,
    Terminal,
    Folder,
    File,
    External,
    Copy,
    Download,
    Refresh,
    Hammer,
    Plus,
    Close,
    Check,
    Alert,
}

pub const ICON_STROKE: f32 = 1.5;

/// Draws `icon` centred on `c`, `size` across (16 is the design size).
pub fn paint_icon(p: &egui::Painter, icon: Icon, c: Pos2, size: f32, col: Color32) {
    let k = size / 16.0;
    let at = |x: f32, y: f32| c + vec2(x * k, y * k);
    let sk = st(ICON_STROKE * k.max(1.0).min(1.25), col);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), sk));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| at(x, y)).collect(), sk));
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: u8| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), CornerRadius::same(r), sk, StrokeKind::Middle);
    };
    match icon {
        Icon::Play => closed(&[(-4.0, -6.0), (6.0, 0.0), (-4.0, 6.0)]),
        Icon::Stop => rect(-5.0, -5.0, 5.0, 5.0, 1),
        Icon::Sliders => {
            for (y, x) in [(-4.5f32, 2.5f32), (0.0, -2.5), (4.5, 1.0)] {
                line(&[(-7.0, y), (x - 2.0, y)]);
                line(&[(x + 2.0, y), (7.0, y)]);
                p.circle_stroke(at(x, y), 2.0 * k, sk);
            }
        }
        Icon::Keyboard => {
            rect(-7.5, -5.0, 7.5, 5.0, 2);
            for x in [-4.0f32, -1.33, 1.33, 4.0] {
                p.circle_filled(at(x, -1.5), 0.9 * k, col);
            }
            line(&[(-3.5, 2.0), (3.5, 2.0)]);
        }
        Icon::Checklist => {
            line(&[(-7.0, -4.0), (-5.5, -2.5), (-3.0, -5.5)]);
            line(&[(-7.0, 3.0), (-5.5, 4.5), (-3.0, 1.5)]);
            line(&[(0.0, -4.0), (7.0, -4.0)]);
            line(&[(0.0, 3.0), (7.0, 3.0)]);
        }
        Icon::Terminal => {
            rect(-7.5, -6.0, 7.5, 6.0, 2);
            line(&[(-4.5, -2.5), (-2.0, 0.0), (-4.5, 2.5)]);
            line(&[(0.0, 2.5), (4.0, 2.5)]);
        }
        Icon::Folder => closed(&[(-7.0, -5.0), (-2.5, -5.0), (-1.0, -3.0), (7.0, -3.0), (7.0, 5.5), (-7.0, 5.5)]),
        Icon::File => {
            closed(&[(-5.0, -7.0), (1.5, -7.0), (5.0, -3.5), (5.0, 7.0), (-5.0, 7.0)]);
            line(&[(1.5, -7.0), (1.5, -3.5), (5.0, -3.5)]);
        }
        Icon::External => {
            line(&[(1.0, -6.5), (6.5, -6.5), (6.5, -1.0)]);
            line(&[(6.5, -6.5), (-0.5, 0.5)]);
            line(&[(-2.0, -5.0), (-6.5, -5.0), (-6.5, 6.5), (5.0, 6.5), (5.0, 2.0)]);
        }
        Icon::Copy => {
            rect(-3.0, -3.0, 7.0, 7.0, 1);
            line(&[(-6.5, 3.5), (-6.5, -6.5), (3.5, -6.5)]);
        }
        Icon::Download => {
            line(&[(0.0, -7.0), (0.0, 3.0)]);
            line(&[(-4.0, -1.0), (0.0, 3.0), (4.0, -1.0)]);
            line(&[(-7.0, 4.0), (-7.0, 7.0), (7.0, 7.0), (7.0, 4.0)]);
        }
        Icon::Refresh => {
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = (-60.0 + i as f32 * 12.5).to_radians();
                    at(6.0 * a.cos(), 6.0 * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, sk));
            line(&[(2.0, -6.2), (3.2, -5.2)]);
            line(&[(3.2, -5.2), (3.6, -8.6)]);
            line(&[(3.2, -5.2), (6.4, -4.0)]);
        }
        Icon::Hammer => {
            line(&[(-6.0, 6.0), (1.0, -1.0)]);
            closed(&[(-1.5, -5.0), (2.5, -7.0), (7.0, -2.5), (5.0, 1.5)]);
        }
        Icon::Plus => {
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
            line(&[(0.0, -6.0), (0.0, 6.0)]);
        }
        Icon::Close => {
            line(&[(-4.5, -4.5), (4.5, 4.5)]);
            line(&[(-4.5, 4.5), (4.5, -4.5)]);
        }
        Icon::Check => line(&[(-5.5, 0.5), (-1.5, 4.5), (6.0, -4.0)]),
        Icon::Alert => {
            closed(&[(0.0, -7.0), (7.5, 6.0), (-7.5, 6.0)]);
            line(&[(0.0, -2.5), (0.0, 1.5)]);
            p.circle_filled(at(0.0, 3.7), 0.95 * k, col);
        }
    }
}

// ---- buttons ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The accent fill: Play, and the one main step of a page.
    Primary,
    /// A bordered neutral button.
    Secondary,
    /// No fill until pointed at: small actions inside a section.
    Ghost,
    /// Stop.
    Danger,
}

pub struct Btn<'a> {
    text: &'a str,
    kind: Kind,
    icon: Option<Icon>,
    height: f32,
    min_width: f32,
    enabled: bool,
    font: f32,
}

impl<'a> Btn<'a> {
    pub fn new(text: &'a str) -> Self {
        Btn { text, kind: Kind::Secondary, icon: None, height: CONTROL_H, min_width: 0.0, enabled: true, font: T_BODY }
    }
    pub fn primary(text: &'a str) -> Self {
        Btn { kind: Kind::Primary, ..Btn::new(text) }
    }
    pub fn ghost(text: &'a str) -> Self {
        Btn { kind: Kind::Ghost, ..Btn::new(text) }
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn large(mut self) -> Self {
        self.height = S7;
        self.font = 16.0;
        self.min_width = 160.0;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let enabled = self.enabled && ui.is_enabled();
        let font = if self.kind == Kind::Primary || self.height > CONTROL_H { semibold(self.font) } else { regular(self.font) };
        let galley = ui.painter().layout_no_wrap(self.text.to_owned(), font, TEXT);
        let pad = if self.height > CONTROL_H { S5 } else { S3 };
        let icon_w = if self.icon.is_some() { if self.height > CONTROL_H { 16.0 + S2 + 2.0 } else { 14.0 + 6.0 } } else { 0.0 };
        let text_w = if self.text.is_empty() { 0.0 } else { galley.size().x };
        let icon_only = self.text.is_empty();
        let w = if icon_only { self.height } else { (pad * 2.0 + icon_w + text_w).max(self.min_width) };
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(vec2(w, self.height), sense);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.text));
        if ui.is_rect_visible(rect) {
            let hovered = enabled && resp.hovered();
            let pressed = enabled && resp.is_pointer_button_down_on();
            let (fill, stroke, fg) = match self.kind {
                Kind::Primary => {
                    if !enabled {
                        (RAISED, Stroke::NONE, TEXT_3)
                    } else if pressed {
                        (ACCENT_LO, Stroke::NONE, Color32::WHITE)
                    } else if hovered {
                        (ACCENT_HI, Stroke::NONE, Color32::WHITE)
                    } else {
                        (ACCENT, Stroke::NONE, Color32::WHITE)
                    }
                }
                Kind::Secondary => {
                    if !enabled {
                        (Color32::TRANSPARENT, st(1.0, LINE), TEXT_3)
                    } else if pressed {
                        (RAISED_LO, st(1.0, EDGE_HI), TEXT)
                    } else if hovered {
                        (RAISED_HI, st(1.0, EDGE_HI), TEXT)
                    } else {
                        (RAISED, st(1.0, EDGE), TEXT)
                    }
                }
                Kind::Ghost => {
                    if !enabled {
                        (Color32::TRANSPARENT, Stroke::NONE, TEXT_3)
                    } else if pressed {
                        (RAISED_LO, Stroke::NONE, TEXT)
                    } else if hovered {
                        (RAISED, Stroke::NONE, TEXT)
                    } else {
                        (Color32::TRANSPARENT, Stroke::NONE, TEXT_2)
                    }
                }
                Kind::Danger => {
                    if !enabled {
                        (RAISED, Stroke::NONE, TEXT_3)
                    } else if pressed {
                        (with_alpha(BAD, 40), st(1.0, BAD), Color32::WHITE)
                    } else if hovered {
                        (with_alpha(BAD, 64), st(1.0, BAD), Color32::WHITE)
                    } else {
                        (with_alpha(BAD, 40), st(1.0, with_alpha(BAD, 200)), Color32::WHITE)
                    }
                }
            };
            let radius = CornerRadius::same(if self.height > CONTROL_H { 8 } else { 6 });
            let p = ui.painter();
            p.rect(rect, radius, fill, stroke, StrokeKind::Inside);
            focus_ring(ui, &resp, rect, radius);
            let cy = rect.center().y;
            let content_w = icon_w + text_w;
            let mut x = if icon_only { rect.center().x } else { rect.center().x - content_w / 2.0 };
            if let Some(i) = self.icon {
                let s = if self.height > CONTROL_H { 16.0 } else { 14.0 };
                if icon_only {
                    paint_icon(p, i, pos2(x, cy), s, fg);
                } else {
                    paint_icon(p, i, pos2(x + s / 2.0, cy), s, fg);
                    x += icon_w;
                }
                if matches!(i, Icon::Play) && self.kind == Kind::Primary {
                    // The Play triangle filled, as on any player.
                    let k = s / 16.0;
                    let c = pos2(x - icon_w + s / 2.0, cy);
                    p.add(Shape::convex_polygon(
                        vec![c + vec2(-4.0 * k, -6.0 * k), c + vec2(6.0 * k, 0.0), c + vec2(-4.0 * k, 6.0 * k)],
                        fg,
                        Stroke::NONE,
                    ));
                }
            }
            if !icon_only {
                p.galley(pos2(x, cy - galley.size().y / 2.0), galley, fg);
            }
        }
        let cursor = if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default };
        resp.on_hover_cursor(cursor)
    }
}

/// The keyboard focus ring: 2 points of accent just outside the control.
pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, radius: CornerRadius) {
    if resp.has_focus() && ui.memory(|m| m.focused().is_some()) && ui.input(|i| !i.pointer.any_down()) {
        let r = CornerRadius { nw: radius.nw + 2, ne: radius.ne + 2, sw: radius.sw + 2, se: radius.se + 2 };
        ui.painter().rect_stroke(rect.expand(2.0), r, st(2.0, with_alpha(ACCENT, 200)), StrokeKind::Outside);
    }
}

/// A plain button, the common case.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    Btn::new(text).show(ui)
}

/// A text link: underlined on hover.
pub fn link(ui: &mut Ui, text: &str) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), regular(T_SMALL), TEXT_2);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::click());
    let hovered = resp.hovered();
    let col = if hovered { TEXT } else { TEXT_2 };
    let p = ui.painter();
    p.galley(rect.min, galley, col);
    let y = rect.bottom() - 0.5;
    p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], st(1.0, if hovered { TEXT_2 } else { EDGE }));
    focus_ring(ui, &resp, rect.expand(2.0), CornerRadius::same(3));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---- switches and choices -------------------------------------------------------------------

/// An on/off switch.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, *on, ""));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered() && enabled;
        let off = if hovered { RAISED_HI } else { RAISED };
        let track = lerp(off, if hovered { ACCENT_HI } else { ACCENT }, t);
        let edge = lerp(if hovered { EDGE_HI } else { EDGE }, track, t);
        let p = ui.painter();
        let radius = CornerRadius::same(10);
        p.rect(rect, radius, track, st(1.0, edge), StrokeKind::Inside);
        let r = 7.0;
        let x = egui::lerp((rect.left() + 3.0 + r)..=(rect.right() - 3.0 - r), t);
        p.circle_filled(pos2(x, rect.center().y), r, lerp(TEXT_2, Color32::WHITE, t));
        focus_ring(ui, &resp, rect, radius);
    }
    resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
}

/// A row of choices, one picked. Returns true when the pick changed.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    let enabled = ui.is_enabled();
    let font = regular(T_SMALL);
    let pad = S3;
    let h = CONTROL_H;
    let widths: Vec<f32> = options.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x + pad * 2.0).collect();
    let total = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, CornerRadius::same(6), RAISED_LO, st(1.0, EDGE), StrokeKind::Inside);
    let mut x = rect.left() + 2.0;
    for ((v, label), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(w, h - 4.0));
        x += w;
        let id = ui.id().with(("seg", label));
        let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
        let picked = *value == *v;
        resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, enabled, picked, *label));
        let hovered = resp.hovered() && enabled;
        if picked {
            p.rect(r, CornerRadius::same(4), RAISED_HI, st(1.0, EDGE_HI), StrokeKind::Inside);
        } else if hovered {
            p.rect_filled(r, CornerRadius::same(4), RAISED);
        }
        let col = if picked {
            TEXT
        } else if hovered {
            TEXT
        } else {
            TEXT_2
        };
        let font = if picked { semibold(T_SMALL) } else { font.clone() };
        p.text(r.center(), Align2::CENTER_CENTER, label, font, col);
        focus_ring(ui, &resp, r, CornerRadius::same(4));
        if resp.on_hover_cursor(if enabled { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }).clicked() && !picked {
            *value = v.clone();
            changed = true;
        }
    }
    changed
}

// ---- status ----------------------------------------------------------------------------------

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
            State::Info => TEXT_3,
        }
    }
}

/// A status mark, `size` across: a tick, an alert, a cross, a spinner or a ring.
pub fn status_mark(ui: &mut Ui, state: State, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_status(ui, state, rect.center(), size);
    resp
}

pub fn paint_status(ui: &Ui, state: State, c: Pos2, size: f32) {
    let col = state.color();
    let p = ui.painter();
    let k = size / 16.0;
    let sk = st(ICON_STROKE, col);
    match state {
        State::Ok => {
            p.circle_stroke(c, 7.0 * k, sk);
            p.add(Shape::line(vec![c + vec2(-3.2, 0.2) * k, c + vec2(-0.8, 2.6) * k, c + vec2(3.4, -2.2) * k], sk));
        }
        State::Bad => {
            p.circle_stroke(c, 7.0 * k, sk);
            p.line_segment([c + vec2(-2.5, -2.5) * k, c + vec2(2.5, 2.5) * k], sk);
            p.line_segment([c + vec2(-2.5, 2.5) * k, c + vec2(2.5, -2.5) * k], sk);
        }
        State::Warn => paint_icon(p, Icon::Alert, c, size, col),
        State::Busy => {
            p.circle_stroke(c, 7.0 * k, st(ICON_STROKE, with_alpha(col, 50)));
            let t = ui.input(|i| i.time) as f32;
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = t * 6.0 + i as f32 / 16.0 * std::f32::consts::PI * 0.6;
                    c + vec2(a.cos(), a.sin()) * 7.0 * k
                })
                .collect();
            p.add(Shape::line(pts, sk));
            ui.ctx().request_repaint();
        }
        State::Info => {
            p.circle_stroke(c, 7.0 * k, st(ICON_STROKE, TEXT_3));
            p.circle_filled(c, 2.0 * k, TEXT_3);
        }
    }
}

/// A small coloured dot (the status bar, the sidebar's badges).
pub fn dot(p: &egui::Painter, c: Pos2, col: Color32) {
    p.circle_filled(c, 3.5, col);
}

// ---- page structure --------------------------------------------------------------------------

/// A page's heading and one short line under it.
pub fn page_title(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(strong(title, T_TITLE, TEXT));
    if !sub.is_empty() {
        ui.add_space(-2.0);
        ui.label(txt(sub, T_SMALL, TEXT_3));
    }
    ui.add_space(S5);
}

/// A section's heading. Its rows follow, each with a line above.
pub fn section(ui: &mut Ui, title: &str) {
    ui.label(strong(title, T_SECTION, TEXT));
    ui.add_space(S1);
}

/// Space between sections.
pub fn section_gap(ui: &mut Ui) {
    ui.add_space(S6);
}

/// A 1-point line across the available width.
pub fn hline(ui: &mut Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, LINE);
}

/// A name and a line of help, wrapped to the width given.
fn label_block(ui: &mut Ui, mark: Option<State>, name: &str, help: &str) {
    let indent = if mark.is_some() { 16.0 + S3 } else { 0.0 };
    let top = ui.cursor().min;
    if let Some(s) = mark {
        paint_status(ui, s, top + vec2(8.0, 10.0), 16.0);
    }
    ui.horizontal(|ui| {
        ui.add_space(indent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(txt(name, T_BODY, TEXT)).wrap());
            if !help.is_empty() {
                ui.add(egui::Label::new(txt(help, T_SMALL, TEXT_3)).wrap());
            }
        });
    });
}

/// The narrowest a row's text may get before its control moves under it.
const ROW_TEXT_MIN: f32 = 240.0;

/// A setting: the name and help on the left, the control on the right; when
/// the window is too narrow for both, the control goes under the text.
/// A line above it separates it from what comes before.
pub fn row<R>(ui: &mut Ui, name: &str, help: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    row_with(ui, None, name, help, control)
}

/// `row` with a status mark in front (Setup's checklist).
pub fn row_with<R>(ui: &mut Ui, mark: Option<State>, name: &str, help: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    hline(ui);
    ui.add_space(S3);
    let id = ui.id().with(("row", name));
    let w = ui.available_width();
    let measured: Option<Vec2> = ui.data(|d| d.get_temp(id));
    let cs = measured.unwrap_or(vec2(120.0, CONTROL_H));
    let stacked = cs.x > 0.5 && w - cs.x - S5 < ROW_TEXT_MIN;
    let top = ui.cursor().min;
    let (result, used, ctrl) = if stacked {
        let mut text = ui.new_child(UiBuilder::new().id_salt(("rowtext", name)).max_rect(Rect::from_min_size(top, vec2(w, 4000.0))).layout(Layout::top_down(Align::Min)));
        label_block(&mut text, mark, name, help);
        let tr = text.min_rect();
        let indent = if mark.is_some() { 16.0 + S3 } else { 0.0 };
        let cmin = pos2(top.x + indent, tr.bottom() + S2);
        let mut c = ui.new_child(
            UiBuilder::new().id_salt(("rowctl", name)).max_rect(Rect::from_min_size(cmin, vec2(w - indent, 4000.0))).layout(Layout::left_to_right(Align::Center).with_main_wrap(true)),
        );
        let r = control(&mut c);
        let cr = c.min_rect();
        let used = if cr.width() > 0.5 { tr.union(cr) } else { tr };
        (r, used, cr.size())
    } else {
        let text_w = w - cs.x - if cs.x > 0.5 { S5 } else { 0.0 };
        let mut text = ui.new_child(UiBuilder::new().id_salt(("rowtext", name)).max_rect(Rect::from_min_size(top, vec2(text_w, 4000.0))).layout(Layout::top_down(Align::Min)));
        label_block(&mut text, mark, name, help);
        let tr = text.min_rect();
        let h = tr.height().max(cs.y);
        let cmin = pos2(top.x + w - cs.x, top.y + ((h - cs.y) / 2.0).max(0.0));
        let mut c = ui.new_child(
            UiBuilder::new().id_salt(("rowctl", name)).max_rect(Rect::from_min_size(cmin, vec2(cs.x.max(w * 0.6), cs.y.max(CONTROL_H)))).layout(Layout::left_to_right(Align::Center)),
        );
        let r = control(&mut c);
        let cr = c.min_rect();
        let used = if cr.width() > 0.5 { tr.union(cr) } else { tr };
        (r, used, cr.size())
    };
    let ctrl = if ctrl.x < 0.5 { Vec2::ZERO } else { ctrl };
    if measured.is_none_or(|m| (m - ctrl).length() > 0.5) {
        ui.data_mut(|d| d.insert_temp(id, ctrl));
        ui.ctx().request_discard("row size");
    }
    ui.advance_cursor_after_rect(used);
    ui.add_space(S3 - ui.spacing().item_spacing.y);
    result
}

/// A short note under a row or a section: a mark and a wrapped line.
pub fn note(ui: &mut Ui, state: State, text: &str) {
    ui.horizontal(|ui| {
        status_mark(ui, state, 16.0);
        let col = match state {
            State::Warn => WARN,
            State::Bad => BAD,
            State::Ok => TEXT_2,
            _ => TEXT_3,
        };
        ui.add(egui::Label::new(txt(text, T_SMALL, col)).wrap());
    });
}

// ---- readouts --------------------------------------------------------------------------------

/// The live numbers: big values in columns split by thin lines. `items`:
/// (label, value, under it).
pub fn stats(ui: &mut Ui, items: &[(&str, String, String)]) {
    let w = ui.available_width();
    let cols = ((w / 132.0).floor() as usize).clamp(2, items.len().max(1));
    let col_w = w / cols as f32;
    let row_h = 72.0;
    let rows = items.len().div_ceil(cols);
    let (rect, _) = ui.allocate_exact_size(vec2(w, row_h * rows as f32), Sense::hover());
    let p = ui.painter();
    for (i, (label, value, sub)) in items.iter().enumerate() {
        let (r, c) = (i / cols, i % cols);
        let x0 = rect.left() + c as f32 * col_w;
        let y0 = rect.top() + r as f32 * row_h;
        if c > 0 {
            p.line_segment([pos2(x0, y0 + 6.0), pos2(x0, y0 + row_h - 10.0)], st(1.0, LINE));
        }
        let x = x0 + if c > 0 { S4 } else { 0.0 };
        let maxw = col_w - S4 - 4.0;
        let put = |text: &str, font: FontId, col: Color32, y: f32| {
            let g = p.layout(text.to_owned(), font, col, maxw);
            let g = elide_galley(p, g, text, maxw);
            p.galley(pos2(x, y), g, col);
        };
        put(label, regular(T_CAPTION), TEXT_3, y0 + 4.0);
        put(value, semibold(T_STAT), TEXT, y0 + 20.0);
        put(sub, regular(T_CAPTION), TEXT_3, y0 + 48.0);
    }
}

fn elide_galley(p: &egui::Painter, g: Arc<Galley>, text: &str, maxw: f32) -> Arc<Galley> {
    if g.rows.len() <= 1 {
        return g;
    }
    let font = g.job.sections.first().map(|s| s.format.font_id.clone()).unwrap_or_default();
    let col = g.job.sections.first().map(|s| s.format.color).unwrap_or(TEXT);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, col);
    job.wrap = egui::text::TextWrapping { max_width: maxw, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// A thin progress bar (`None`: one that does not know how far it is).
pub fn progress(ui: &mut Ui, fraction: Option<f32>, text: &str) {
    if !text.is_empty() {
        ui.add(egui::Label::new(txt(text, T_SMALL, TEXT_2)).wrap());
    }
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(2), RAISED_HI);
    match fraction {
        Some(f) => {
            let mut r = rect;
            r.set_width(rect.width() * f.clamp(0.0, 1.0));
            p.rect_filled(r, CornerRadius::same(2), ACCENT);
        }
        None => {
            let t = (ui.input(|i| i.time) as f32 * 0.7).fract();
            let seg = rect.width() * 0.3;
            let x = rect.left() - seg + (rect.width() + seg) * t;
            let r = Rect::from_min_max(pos2(x.max(rect.left()), rect.top()), pos2((x + seg).min(rect.right()), rect.bottom()));
            p.rect_filled(r, CornerRadius::same(2), ACCENT);
            ui.ctx().request_repaint();
        }
    }
}

/// A box of log lines in the monospace face.
pub fn code_frame() -> egui::Frame {
    egui::Frame::new().fill(RAISED_LO).stroke(st(1.0, LINE)).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(12, 8))
}

/// A key on a binding: a small bordered label, crossed out on hover (it removes it).
pub fn key_chip(ui: &mut Ui, text: &str) -> Response {
    let font = semibold(T_CAPTION);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, TEXT);
    let size = vec2(galley.size().x + S2 * 2.0 + 14.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {text}")));
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(4),
        if hovered { RAISED_HI } else { RAISED },
        st(1.0, if hovered { EDGE_HI } else { EDGE }),
        StrokeKind::Inside,
    );
    p.galley(pos2(rect.left() + S2, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    paint_icon(p, Icon::Close, pos2(rect.right() - S2 - 4.0, rect.center().y), 10.0, if hovered { TEXT } else { TEXT_3 });
    focus_ring(ui, &resp, rect, CornerRadius::same(4));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A label that is cut with "…" to fit `max_w` (paths, file names).
pub fn elided(ui: &mut Ui, text: &str, size: f32, color: Color32, max_w: f32) -> Response {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), regular(size), color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(20.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
    resp
}

/// A collapsible block with a chevron, quieter than egui's own header.
pub fn disclosure(ui: &mut Ui, id: Id, title: &str, add: impl FnOnce(&mut Ui)) {
    let open_id = id.with("open");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let galley = ui.painter().layout_no_wrap(title.to_owned(), regular(T_SMALL), TEXT_2);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 20.0, 24.0), Sense::click());
    let hovered = resp.hovered();
    let col = if hovered { TEXT } else { TEXT_2 };
    let p = ui.painter();
    let c = pos2(rect.left() + 5.0, rect.center().y);
    let pts = if open {
        vec![c + vec2(-3.5, -1.8), c + vec2(0.0, 1.8), c + vec2(3.5, -1.8)]
    } else {
        vec![c + vec2(-1.8, -3.5), c + vec2(1.8, 0.0), c + vec2(-1.8, 3.5)]
    };
    p.add(Shape::line(pts, st(ICON_STROKE, col)));
    p.galley(pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0), galley, col);
    focus_ring(ui, &resp, rect, CornerRadius::same(4));
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(open_id, open));
    }
    if open {
        add(ui);
    }
}

/// Short items in a line, " · " between them, wrapped between items (never
/// inside one, and no dot at a line's end).
pub fn inline_list(ui: &mut Ui, items: &[String], size: f32, color: Color32) {
    let w = ui.available_width();
    let font = regular(size);
    let p = ui.painter().clone();
    let sep = p.layout_no_wrap("  ·  ".to_owned(), font.clone(), TEXT_3);
    let galleys: Vec<Arc<Galley>> = items.iter().map(|s| p.layout_no_wrap(s.clone(), font.clone(), color)).collect();
    let line_h = galleys.first().map_or(size * 1.3, |g| g.size().y) + S1;
    // Lay out first, then draw.
    let mut places = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    for (i, g) in galleys.iter().enumerate() {
        let gw = g.size().x.min(w);
        if i > 0 && x + sep.size().x + gw > w {
            x = 0.0;
            y += line_h;
        } else if i > 0 {
            places.push((pos2(x, y), None));
            x += sep.size().x;
        }
        places.push((pos2(x, y), Some(i)));
        x += gw;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(w, y + line_h - S1), Sense::hover());
    for (at, item) in places {
        match item {
            Some(i) => p.galley(rect.min + at.to_vec2(), galleys[i].clone(), color),
            None => p.galley(rect.min + at.to_vec2(), sep.clone(), TEXT_3),
        }
    }
}

/// Text that wraps, for building rows by hand.
pub fn wrapped(ui: &mut Ui, text: impl Into<WidgetText>) -> Response {
    ui.add(egui::Label::new(text).wrap_mode(TextWrapMode::Wrap))
}

/// A line of `w` points in `c`.
pub fn st(w: f32, c: Color32) -> Stroke {
    Stroke { width: w, color: c }
}
