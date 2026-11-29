//! The overlay's window: tabs, categories, the rows, the search field, the
//! help of the picked row, the status line, key hints and the notices
//! (toasts). Every row is moved to and run the same way with the keyboard,
//! a pad or the mouse; every act says what it did, or why it did nothing.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATES, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::input::{In, Pad, PadMove};
use crate::paint::Painter;
use crate::rows::{Act, Avail, Outcome, Row, Value};
use crate::settings::Settings;
use crate::shvi::Status;
use crate::trainer::{Cat, Trainer};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Trainer,
    Settings,
}

// The look: dark glass, one accent.
const BG: Color32 = Color32::from_rgba_premultiplied(14, 15, 20, 240);
const PANEL: Color32 = Color32::from_rgba_premultiplied(24, 26, 34, 255);
const LINE: Color32 = Color32::from_rgb(46, 49, 62);
const TEXT: Color32 = Color32::from_rgb(232, 234, 240);
const DIM: Color32 = Color32::from_rgb(150, 155, 170);
const FAINT: Color32 = Color32::from_rgb(95, 100, 115);
const ACCENT: Color32 = Color32::from_rgb(255, 102, 170);
const ACCENT_BG: Color32 = Color32::from_rgba_premultiplied(64, 26, 46, 255);
const GOOD: Color32 = Color32::from_rgb(80, 210, 130);
const WARN: Color32 = Color32::from_rgb(245, 180, 70);
const BAD: Color32 = Color32::from_rgb(240, 85, 85);

const ROW_H: f32 = 30.0;

struct Toast {
    text: String,
    ok: bool,
    at: Instant,
}

pub(crate) struct Overlay {
    ctx: egui::Context,
    painter: Option<Painter>,
    painter_failed: bool,
    open: bool,
    tab: Tab,
    cat: usize,
    /// The picked row per tab, and per category in the trainer.
    sel: [usize; 2],
    scroll: [f32; 2],
    keep_in_view: bool,
    search: String,
    editing: Option<(String, String)>,
    trainer: Option<Trainer>,
    settings: Option<Settings>,
    toasts: Vec<Toast>,
    status: Option<(Outcome, Instant)>,
    pad: Pad,
    mouse: Option<Pos2>,
    mouse_moved: bool,
    events: Vec<egui::Event>,
    shift: bool,
    ctrl: bool,
    start: Instant,
    presents: (Instant, u32, f32),
    ppp: f32,
    size: (u32, u32),
    fonts_set: bool,
}

impl Overlay {
    pub(crate) fn new() -> Overlay {
        crate::shvi::start();
        Overlay {
            ctx: egui::Context::default(),
            painter: None,
            painter_failed: false,
            open: false,
            tab: Tab::Trainer,
            cat: 1,
            sel: [0, 0],
            scroll: [0.0, 0.0],
            keep_in_view: true,
            search: String::new(),
            editing: None,
            trainer: None,
            settings: None,
            toasts: Vec::new(),
            status: None,
            pad: Pad::default(),
            mouse: None,
            mouse_moved: false,
            events: Vec::new(),
            shift: false,
            ctrl: false,
            start: Instant::now(),
            presents: (Instant::now(), 0, 0.0),
            ppp: 1.0,
            size: (1920, 1080),
            fonts_set: false,
        }
    }

    fn trainer(&mut self) -> &mut Trainer {
        self.trainer.get_or_insert_with(Trainer::new)
    }

    fn settings(&mut self) -> &mut Settings {
        self.settings.get_or_insert_with(Settings::new)
    }

    fn say(&mut self, out: Outcome) {
        let (text, ok) = match &out {
            Ok(t) => (t.clone(), true),
            Err(t) => (t.clone(), false),
        };
        tracing::info!(ok, text, "overlay");
        self.toasts.push(Toast { text, ok, at: Instant::now() });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
        self.status = Some((out, Instant::now()));
    }

    fn set_open(&mut self, open: bool, tab: Tab) {
        if open {
            self.tab = tab;
            self.keep_in_view = true;
            if self.trainer.is_none() {
                self.trainer = Some(Trainer::new());
            }
            if self.settings.is_none() {
                self.settings = Some(Settings::new());
            }
        } else {
            self.editing = None;
            if let Some(s) = self.settings.as_mut() {
                s.capture = None;
            }
            if let Some(t) = self.trainer.as_mut() {
                t.save_if_due(true);
            }
        }
        self.open = open;
        crate::SETTINGS_MENU_OPEN.store(open, Ordering::Relaxed);
        tracing::info!(open, tab = ?tab, "overlay");
    }

    fn toggle(&mut self, tab: Tab) {
        if self.open && self.tab == tab {
            self.set_open(false, tab);
        } else {
            self.set_open(true, tab);
        }
    }

    /// The rows the window lists now.
    fn rows(&mut self) -> Vec<Row> {
        match self.tab {
            Tab::Trainer => {
                let (cat, search) = (Cat::ALL[self.cat], self.search.clone());
                self.trainer().rows(cat, &search)
            }
            Tab::Settings => self.settings().rows(),
        }
    }

    fn tab_i(&self) -> usize {
        usize::from(self.tab == Tab::Settings)
    }

    fn act(&mut self, rows: &[Row], i: usize, act: Act) {
        let Some(row) = rows.get(i) else { return };
        let id = row.id.clone();
        // An edit row starts its edit; text ends it.
        if act == Act::Activate && matches!(row.value, Value::Edit(_)) && self.editing.is_none() {
            if let Avail::Off(why) = &row.avail {
                self.say(Err(why.clone()));
                return;
            }
            let text = match &row.value {
                Value::Edit(t) => t.clone(),
                _ => String::new(),
            };
            self.editing = Some((id, text));
            return;
        }
        if let Value::Info(_) = row.value
            && self.tab == Tab::Trainer
        {
            return;
        }
        let out = match self.tab {
            Tab::Trainer => self.trainer().act(&id, act),
            Tab::Settings => Some(self.settings().act(&id, act)),
        };
        if let Some(out) = out {
            self.say(out);
        }
    }

    fn fav(&mut self, rows: &[Row], i: usize) {
        let Some(row) = rows.get(i) else { return };
        if row.fav.is_none() {
            self.say(Err("only trainer features can be favourites".into()));
            return;
        }
        let id = row.id.clone();
        if let Some(out) = self.trainer().toggle_fav(&id) {
            self.say(out);
        }
    }

    fn move_sel(&mut self, rows: usize, by: i32) {
        let t = self.tab_i();
        if rows == 0 {
            self.sel[t] = 0;
            return;
        }
        self.sel[t] = (self.sel[t] as i32 + by).clamp(0, rows as i32 - 1) as usize;
        self.keep_in_view = true;
    }

    fn next_cat(&mut self, by: i32) {
        if self.tab == Tab::Trainer {
            self.search.clear();
            self.cat = (self.cat as i32 + by).rem_euclid(Cat::ALL.len() as i32) as usize;
            self.sel[0] = 0;
            self.scroll[0] = 0.0;
        } else {
            // Settings: to the next section's first row.
            let rows = self.rows();
            let cur = rows.get(self.sel[1]).map(|r| r.group);
            let groups: Vec<&str> = rows.iter().map(|r| r.group).fold(Vec::new(), |mut v, g| {
                if v.last() != Some(&g) {
                    v.push(g);
                }
                v
            });
            let gi = cur.and_then(|c| groups.iter().position(|g| *g == c)).unwrap_or(0) as i32;
            let next = groups[(gi + by).rem_euclid(groups.len() as i32) as usize];
            self.sel[1] = rows.iter().position(|r| r.group == next).unwrap_or(0);
        }
        self.keep_in_view = true;
    }

    /// Keys, text and pad moves.
    fn handle_input(&mut self) {
        let events = crate::input::take();
        let (cw, ch) = crate::input::client_size().unwrap_or((self.size.0 as f32, self.size.1 as f32));
        let to_points = |x: f32, y: f32, ppp: f32, size: (u32, u32)| pos2(x * size.0 as f32 / cw / ppp, y * size.1 as f32 / ch / ppp);
        let modifiers = egui::Modifiers { shift: self.shift, ctrl: self.ctrl, ..Default::default() };
        let mut rows: Option<Vec<Row>> = None;
        for e in events {
            match e {
                In::Key { vk, down, repeat } => {
                    match vk {
                        0x10 | 0xA0 | 0xA1 => self.shift = down,
                        0x11 | 0xA2 | 0xA3 => self.ctrl = down,
                        _ => {}
                    }
                    if !down {
                        continue;
                    }
                    if !repeat && vk == 0x70 {
                        self.toggle(Tab::Settings);
                        continue;
                    }
                    if !repeat && vk == 0x73 {
                        if crate::paused() && !self.open {
                            crate::set_paused(false);
                            self.say(Ok("Running".into()));
                        }
                        self.toggle(Tab::Trainer);
                        continue;
                    }
                    if !repeat && vk == 0x13 {
                        let on = !crate::paused();
                        crate::set_paused(on);
                        self.say(Ok(if on { "Frozen (Pause/Break again resumes)".into() } else { "Running".into() }));
                        continue;
                    }
                    if !self.open {
                        continue;
                    }
                    // A key binding waiting for its key takes any key.
                    if self.settings.as_ref().is_some_and(|s| s.capture.is_some()) && !repeat {
                        if let Some(out) = self.settings().heard(vk) {
                            self.say(out);
                        }
                        continue;
                    }
                    let list = rows.get_or_insert_with(|| self.rows());
                    let list = list.clone();
                    let n = list.len();
                    let sel = self.sel[self.tab_i()];
                    if let Some((id, text)) = self.editing.clone() {
                        match vk {
                            0x0D => {
                                self.editing = None;
                                if let Some(i) = list.iter().position(|r| r.id == id) {
                                    self.act(&list, i, Act::Text(text));
                                }
                            }
                            0x1B => self.editing = None,
                            0x08 => {
                                if let Some((_, t)) = self.editing.as_mut() {
                                    t.pop();
                                }
                            }
                            _ => {}
                        }
                        continue;
                    }
                    match vk {
                        0x1B => {
                            if !self.search.is_empty() {
                                self.search.clear();
                                self.sel[0] = 0;
                            } else {
                                self.set_open(false, self.tab);
                            }
                        }
                        0x26 => self.move_sel(n, -1),
                        0x28 => self.move_sel(n, 1),
                        0x21 => self.move_sel(n, -10),
                        0x22 => self.move_sel(n, 10),
                        0x24 => self.move_sel(n, -10000),
                        0x23 => self.move_sel(n, 10000),
                        0x25 => self.act(&list, sel, Act::Step(-1, self.shift)),
                        0x27 => self.act(&list, sel, Act::Step(1, self.shift)),
                        0x0D => self.act(&list, sel, Act::Activate),
                        0x20 if self.search.is_empty() => self.act(&list, sel, Act::Activate),
                        0x09 => self.next_cat(if self.shift { -1 } else { 1 }),
                        0x2E => self.act(&list, sel, Act::Delete),
                        0x2D => self.fav(&list, sel),
                        0x44 if self.ctrl => self.fav(&list, sel),
                        0x08 => {
                            self.search.pop();
                            self.sel[0] = 0;
                        }
                        // A letter or digit from a test drive (no typed text then).
                        0x30..=0x39 | 0x41..=0x5A if repeat && false => {}
                        _ => {}
                    }
                    rows = None;
                }
                In::Char(c) if self.open => {
                    if self.settings.as_ref().is_some_and(|s| s.capture.is_some()) {
                        continue;
                    }
                    if let Some((_, t)) = self.editing.as_mut() {
                        if t.len() < 64 {
                            t.push(c);
                        }
                    } else if c == '*' {
                        let list = self.rows();
                        self.fav(&list, self.sel[self.tab_i()]);
                    } else if c == ' ' && self.search.is_empty() {
                    } else if self.tab == Tab::Trainer && self.search.len() < 40 {
                        self.search.push(c);
                        self.sel[0] = 0;
                        self.scroll[0] = 0.0;
                    }
                    rows = None;
                }
                In::Char(_) => {}
                In::Move(x, y) => {
                    let p = to_points(x, y, self.ppp, self.size);
                    self.mouse_moved = self.mouse.is_none_or(|m| (m - p).length() > 0.5);
                    self.mouse = Some(p);
                    self.events.push(egui::Event::PointerMoved(p));
                }
                In::Button { b, down, x, y } => {
                    if down
                        && self.settings.as_ref().is_some_and(|s| s.capture.is_some())
                        && let Some(out) = self.settings().heard([0x01, 0x02, 0x04][usize::from(b.min(2))])
                    {
                        self.say(out);
                        continue;
                    }
                    let p = to_points(x, y, self.ppp, self.size);
                    self.mouse = Some(p);
                    let button = [egui::PointerButton::Primary, egui::PointerButton::Secondary, egui::PointerButton::Middle][usize::from(b.min(2))];
                    self.events.push(egui::Event::PointerMoved(p));
                    self.events.push(egui::Event::PointerButton { pos: p, button, pressed: down, modifiers });
                }
                In::ClickAt(x, y) => {
                    let p = pos2(x / self.ppp, y / self.ppp);
                    self.mouse = Some(p);
                    self.mouse_moved = true;
                    self.events.push(egui::Event::PointerMoved(p));
                    self.events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers });
                    self.events.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers });
                }
                In::Wheel(d) => {
                    if self.open {
                        let t = self.tab_i();
                        self.scroll[t] = (self.scroll[t] - d * ROW_H * 3.0).max(0.0);
                    }
                }
                In::Gone => {
                    self.mouse = None;
                    self.events.push(egui::Event::PointerGone);
                }
            }
        }
        for m in self.pad.poll(self.open) {
            if m == PadMove::Toggle {
                let tab = self.tab;
                self.toggle(tab);
                continue;
            }
            if self.settings.as_ref().is_some_and(|s| s.capture.is_some()) {
                if m == PadMove::Back
                    && let Some(out) = self.settings().heard(0x1B)
                {
                    self.say(out);
                }
                continue;
            }
            let list = self.rows();
            let (n, sel) = (list.len(), self.sel[self.tab_i()]);
            match m {
                PadMove::Up => self.move_sel(n, -1),
                PadMove::Down => self.move_sel(n, 1),
                PadMove::Left => self.act(&list, sel, Act::Step(-1, false)),
                PadMove::Right => self.act(&list, sel, Act::Step(1, false)),
                PadMove::Activate => self.act(&list, sel, Act::Activate),
                PadMove::Back => {
                    if self.editing.is_some() {
                        self.editing = None;
                    } else if !self.search.is_empty() {
                        self.search.clear();
                    } else {
                        self.set_open(false, self.tab);
                    }
                }
                PadMove::PrevCat => self.next_cat(-1),
                PadMove::NextCat => self.next_cat(1),
                PadMove::Fav => self.fav(&list, sel),
                PadMove::Toggle => {}
            }
        }
    }

    pub(crate) fn frame(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        size: (u32, u32),
        format: DXGI_FORMAT,
        state: D3D12_RESOURCE_STATES,
    ) -> bool {
        // Presents a second, for the header.
        self.presents.1 += 1;
        let since = self.presents.0.elapsed().as_secs_f32();
        if since >= 1.0 {
            self.presents = (Instant::now(), 0, self.presents.1 as f32 / since);
        }
        self.size = size;
        let scale = if self.trainer.is_some() { crate::trainer::ui_scale() } else { 1.0 };
        self.ppp = (size.1 as f32 / 1080.0 * 1.2 * scale).max(0.6);
        self.handle_input();
        for out in crate::game::take_results() {
            self.say(out);
        }
        if let Some(out) = self.settings.as_mut().and_then(Settings::restart_if_due) {
            self.say(out);
        }
        if let Some(t) = self.trainer.as_mut() {
            t.save_if_due(false);
        }
        self.toasts.retain(|t| t.at.elapsed() < Duration::from_millis(3500));
        let toasts_closed = self.trainer.is_none() || crate::trainer::ui_on("ui.toasts", true);
        let restarting = self.settings.as_ref().is_some_and(|s| s.restart_at.is_some());
        let visible = self.open || crate::paused() || restarting || (!self.toasts.is_empty() && toasts_closed);
        if !visible {
            self.events.clear();
            return false;
        }
        if self.painter.is_none() && !self.painter_failed {
            match Painter::new(device) {
                Ok(p) => self.painter = Some(p),
                Err(e) => {
                    self.painter_failed = true;
                    tracing::error!(error = %e, "overlay: no painter; the overlay is not drawn");
                }
            }
        }
        if self.painter.is_none() {
            return false;
        }
        if !self.fonts_set {
            self.fonts_set = true;
            fonts(&self.ctx);
        }
        let screen = vec2(size.0 as f32 / self.ppp, size.1 as f32 / self.ppp);
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            time: Some(self.start.elapsed().as_secs_f64()),
            focused: true,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        raw.modifiers = egui::Modifiers { shift: self.shift, ctrl: self.ctrl, ..Default::default() };
        if let Some(v) = raw.viewports.get_mut(&raw.viewport_id) {
            v.native_pixels_per_point = Some(self.ppp);
        }
        let ctx = self.ctx.clone();
        let out = ctx.run(raw, |ctx| self.ui(ctx, screen, toasts_closed));
        self.mouse_moved = false;
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let painter = self.painter.as_mut().expect("checked");
        match painter.paint(list, back, state, size, format, out.pixels_per_point, &prims, &out.textures_delta) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "overlay: not drawn this frame");
                false
            }
        }
    }

    fn ui(&mut self, ctx: &egui::Context, screen: Vec2, toasts_closed: bool) {
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::new("k6-overlay"));
        let p = ctx.layer_painter(layer);
        if self.open {
            self.window(ctx, &p, screen);
        }
        if !self.open || toasts_closed {
            self.draw_toasts(&p, screen);
        }
        if crate::paused() {
            let left = crate::pause_left().map_or(0, |d| d.as_secs());
            let text = format!("FROZEN  {left} s   Pause/Break or F4 resumes");
            pill(&p, pos2(screen.x / 2.0, 18.0), &text, WARN, Align2::CENTER_TOP, 15.0);
        }
        if self.settings.as_ref().is_some_and(|s| s.restart_at.is_some()) {
            let r = Rect::from_center_size(pos2(screen.x / 2.0, screen.y / 2.0), vec2(460.0, 90.0));
            p.rect_filled(r, CornerRadius::same(12), BG);
            p.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
            p.text(r.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, "Saved. Restarting the game...", bold(20.0), TEXT);
            p.text(r.center() + vec2(0.0, 16.0), Align2::CENTER_CENTER, "A new window starts it with the same options.", FontId::proportional(14.0), DIM);
        }
    }

    fn draw_toasts(&self, p: &egui::Painter, screen: Vec2) {
        let mut y = 16.0;
        for t in self.toasts.iter().rev() {
            let age = t.at.elapsed().as_secs_f32();
            let alpha = ((3.5 - age) / 0.4).clamp(0.0, 1.0);
            let font = FontId::proportional(15.0);
            let galley = p.layout(t.text.clone(), font, TEXT.gamma_multiply(alpha), 380.0);
            let size = galley.size() + vec2(44.0, 16.0);
            let r = Rect::from_min_size(pos2(screen.x - 16.0 - size.x, y), size);
            p.rect_filled(r, CornerRadius::same(8), BG.gamma_multiply(alpha));
            let c = if t.ok { GOOD } else { BAD };
            p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, c.gamma_multiply(alpha));
            p.text(r.min + vec2(18.0, r.height() / 2.0), Align2::CENTER_CENTER, if t.ok { "✔" } else { "✖" }, symbol(13.0), c.gamma_multiply(alpha));
            p.galley(r.min + vec2(32.0, 8.0), galley, TEXT);
            y += size.y + 8.0;
        }
    }

    fn window(&mut self, ctx: &egui::Context, p: &egui::Painter, screen: Vec2) {
        let w = (screen.x - 32.0).min(820.0);
        let h = (screen.y - 32.0).min(screen.y * 0.88).min(860.0);
        let outer = Rect::from_center_size(pos2(screen.x / 2.0, screen.y / 2.0), vec2(w, h));
        // The panel goes on the background layer, always under the window's contents: on the
        // overlay's own foreground layer egui could paint it over them, dimming everything.
        let _ = p;
        let bg = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, Id::new("k6-window-bg")));
        bg.rect_filled(outer.expand(1.0), CornerRadius::same(14), Color32::from_black_alpha(90));
        bg.rect_filled(outer, CornerRadius::same(12), BG);
        bg.rect_stroke(outer, CornerRadius::same(12), Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        let area = egui::Area::new(Id::new("k6-window")).fixed_pos(outer.min).order(egui::Order::Foreground).interactable(true);
        let mut header_click: Option<Tab> = None;
        let mut cat_click: Option<usize> = None;
        area.show(ctx, |ui| {
            ui.set_min_size(outer.size());
            let p = ui.painter().clone();
            // ---- header: name, tabs, status chips
            let head = Rect::from_min_size(outer.min, vec2(w, 52.0));
            p.text(head.min + vec2(20.0, 26.0), Align2::LEFT_CENTER, "KITTY6", bold(20.0), ACCENT);
            let mut x = head.min.x + 120.0;
            for (tab, label, key) in [(Tab::Trainer, "Trainer", "F4"), (Tab::Settings, "Settings", "F1")] {
                let r = Rect::from_min_size(pos2(x, head.min.y + 10.0), vec2(132.0, 32.0));
                let resp = ui.interact(r, Id::new(("tab", label)), Sense::click());
                let on = self.tab == tab;
                p.rect_filled(r, CornerRadius::same(8), if on { ACCENT_BG } else if resp.hovered() { PANEL } else { Color32::TRANSPARENT });
                p.text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, label, bold(16.0), if on { TEXT } else { DIM });
                keycap(&p, r.right_center() - vec2(14.0, 0.0), key, Align2::RIGHT_CENTER);
                if resp.clicked() {
                    header_click = Some(tab);
                }
                x += 140.0;
            }
            let (txt, col) = match crate::shvi::status() {
                Status::Ready => ("ScriptHook VI ready".to_owned(), GOOD),
                Status::NotLoaded => ("ScriptHook VI not loaded".to_owned(), FAINT),
                Status::Blocked => ("ScriptHook VI stopped".to_owned(), BAD),
                Status::TooOld => ("ScriptHook VI too old".to_owned(), BAD),
                Status::Starting | Status::Waiting => ("ScriptHook VI waiting".to_owned(), WARN),
            };
            let chip = pill(&p, pos2(head.max.x - 16.0, head.center().y), &format!("{:.0} fps", self.presents.2), DIM, Align2::RIGHT_CENTER, 13.0);
            pill(&p, pos2(chip.min.x - 8.0, head.center().y), &txt, col, Align2::RIGHT_CENTER, 13.0);
            p.hline(head.x_range(), head.max.y, Stroke::new(1.0_f32, LINE));

            // ---- the trainer's search field and game read-out
            let mut top = head.max.y + 10.0;
            if self.tab == Tab::Trainer {
                let sr = Rect::from_min_size(pos2(outer.min.x + 16.0, top), vec2(w * 0.42, 32.0));
                p.rect_filled(sr, CornerRadius::same(8), PANEL);
                p.rect_stroke(sr, CornerRadius::same(8), Stroke::new(1.0_f32, if self.search.is_empty() { LINE } else { ACCENT }), StrokeKind::Inside);
                let c = sr.left_center() + vec2(16.0, -1.0);
                p.circle_stroke(c, 5.5, Stroke::new(1.6_f32, DIM));
                p.line_segment([c + vec2(4.0, 4.0), c + vec2(8.5, 8.5)], Stroke::new(1.6_f32, DIM));
                if self.search.is_empty() {
                    p.text(sr.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, "Type to search every feature", FontId::proportional(14.0), FAINT);
                } else {
                    let g = p.text(sr.left_center() + vec2(32.0, 0.0), Align2::LEFT_CENTER, &self.search, FontId::proportional(15.0), TEXT);
                    let blink = (self.start.elapsed().as_millis() / 500) % 2 == 0;
                    if blink {
                        p.vline(g.max.x + 2.0, (sr.min.y + 8.0)..=(sr.max.y - 8.0), Stroke::new(1.5_f32, ACCENT));
                    }
                }
                let read = crate::game::readout();
                let line = if read.ped {
                    format!(
                        "HP {}/{}   Wanted {}   {:02}:{:02}   {:.0}, {:.0}, {:.0}{}",
                        read.health.0,
                        read.health.1,
                        read.wanted,
                        read.clock.0,
                        read.clock.1,
                        read.pos[0],
                        read.pos[1],
                        read.pos[2],
                        if read.in_vehicle { format!("   {:.0} km/h", read.speed * 3.6) } else { String::new() }
                    )
                } else {
                    crate::shvi::why_not().map_or_else(|| "No player yet".to_owned(), |w| short(&w))
                };
                p.text(pos2(sr.max.x + 14.0, sr.center().y), Align2::LEFT_CENTER, line, FontId::proportional(13.5), if read.ped { DIM } else { WARN });
                top = sr.max.y + 10.0;
            }

            // ---- body: categories (trainer) or sections, and the rows
            let foot_h = 26.0 + 30.0 + 62.0;
            let body = Rect::from_min_max(pos2(outer.min.x + 12.0, top), pos2(outer.max.x - 12.0, outer.max.y - foot_h));
            let side_w = 150.0;
            let rows = self.rows();
            let t = self.tab_i();
            if self.sel[t] >= rows.len() {
                self.sel[t] = rows.len().saturating_sub(1);
            }
            let side = Rect::from_min_size(body.min, vec2(side_w, body.height()));
            match self.tab {
                Tab::Trainer => {
                    let favs = crate::trainer::with_store(|s| s.favs.len());
                    for (i, cat) in Cat::ALL.iter().enumerate() {
                        let r = Rect::from_min_size(side.min + vec2(0.0, i as f32 * 32.0), vec2(side_w - 8.0, 30.0));
                        let resp = ui.interact(r, Id::new(("cat", i)), Sense::click());
                        let on = self.cat == i && self.search.is_empty();
                        p.rect_filled(r, CornerRadius::same(7), if on { ACCENT_BG } else if resp.hovered() { PANEL } else { Color32::TRANSPARENT });
                        if on {
                            p.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(3.0, 18.0)), CornerRadius::same(2), ACCENT);
                        }
                        let name = if *cat == Cat::Fav { format!("★ {} ({favs})", cat.name()) } else { cat.name().to_owned() };
                        p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(15.0), if on { TEXT } else { DIM });
                        if resp.clicked() {
                            cat_click = Some(i);
                        }
                    }
                    if !self.search.is_empty() {
                        let r = Rect::from_min_size(side.min + vec2(0.0, Cat::ALL.len() as f32 * 32.0 + 8.0), vec2(side_w - 8.0, 30.0));
                        p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, format!("{} found", rows.len()), FontId::proportional(13.0), ACCENT);
                    }
                }
                Tab::Settings => {
                    let cur = rows.get(self.sel[1]).map(|r| r.group);
                    let mut groups: Vec<(&str, usize)> = Vec::new();
                    for (i, r) in rows.iter().enumerate() {
                        if groups.last().is_none_or(|g| g.0 != r.group) {
                            groups.push((r.group, i));
                        }
                    }
                    for (gi, (g, first)) in groups.iter().enumerate() {
                        let r = Rect::from_min_size(side.min + vec2(0.0, gi as f32 * 32.0), vec2(side_w - 8.0, 30.0));
                        let resp = ui.interact(r, Id::new(("sec", gi)), Sense::click());
                        let on = cur == Some(*g);
                        p.rect_filled(r, CornerRadius::same(7), if on { ACCENT_BG } else if resp.hovered() { PANEL } else { Color32::TRANSPARENT });
                        p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, *g, FontId::proportional(15.0), if on { TEXT } else { DIM });
                        if resp.clicked() {
                            self.sel[1] = *first;
                            self.keep_in_view = true;
                        }
                    }
                }
            }
            let list = Rect::from_min_max(pos2(side.max.x + 4.0, body.min.y), body.max);
            p.rect_filled(list, CornerRadius::same(10), PANEL);
            self.list(ui, &rows, list.shrink2(vec2(6.0, 6.0)));

            // ---- footer: help of the picked row, status line, key hints
            let help = Rect::from_min_size(pos2(outer.min.x + 16.0, outer.max.y - foot_h + 8.0), vec2(w - 32.0, 54.0));
            if let Some(row) = rows.get(self.sel[t]) {
                let (note, col) = match &row.avail {
                    Avail::Ready => (String::new(), DIM),
                    Avail::Experimental(why) => (format!("Experimental: {why}."), WARN),
                    Avail::Off(why) => (format!("Not available: {why}."), BAD),
                };
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = help.width();
                job.append(&row.help, 0.0, egui::TextFormat { font_id: FontId::proportional(14.0), color: TEXT, ..Default::default() });
                if row.restart {
                    job.append("  Applies at the next start.", 0.0, egui::TextFormat { font_id: FontId::proportional(14.0), color: WARN, ..Default::default() });
                }
                if !note.is_empty() {
                    job.append(&format!("  {note}"), 0.0, egui::TextFormat { font_id: FontId::proportional(14.0), color: col, ..Default::default() });
                }
                let g = p.layout_job(job);
                p.galley(help.min, g, TEXT);
            }
            let status = Rect::from_min_size(pos2(outer.min.x + 16.0, help.max.y + 2.0), vec2(w - 32.0, 26.0));
            p.hline(status.x_range(), status.min.y, Stroke::new(1.0_f32, LINE));
            match &self.status {
                Some((out, at)) if at.elapsed() < Duration::from_secs(12) => {
                    let (sym, text, col) = match out {
                        Ok(t) => ("✔", t.as_str(), GOOD),
                        Err(t) => ("✖", t.as_str(), BAD),
                    };
                    p.text(status.left_center() + vec2(2.0, 1.0), Align2::LEFT_CENTER, sym, symbol(13.0), col);
                    p.text(status.left_center() + vec2(22.0, 1.0), Align2::LEFT_CENTER, text, FontId::proportional(14.0), col);
                }
                _ => {
                    p.text(status.left_center() + vec2(2.0, 1.0), Align2::LEFT_CENTER, "Ready. Every change shows here and at the top right.", FontId::proportional(14.0), FAINT);
                }
            }
            if self.trainer.is_none() || crate::trainer::ui_on("ui.hints", true) {
                let hints = Rect::from_min_size(pos2(outer.min.x, outer.max.y - 28.0), vec2(w, 28.0));
                p.rect_filled(hints, CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 }, Color32::from_rgba_premultiplied(8, 9, 12, 255));
                let keys: &[(&str, &str)] = if self.editing.is_some() {
                    &[("Type", "text"), ("Enter", "go"), ("Esc", "cancel")]
                } else if self.settings.as_ref().is_some_and(|s| s.capture.is_some()) {
                    &[("Any key", "bind it"), ("Esc", "cancel")]
                } else if self.tab == Tab::Trainer {
                    &[("↑↓", "pick"), ("←→", "change"), ("Enter", "run"), ("*", "favourite"), ("Type", "search"), ("Tab", "category"), ("Esc", "close"), ("Pad", "D-pad A B LB RB X")]
                } else {
                    &[("↑↓", "pick"), ("←→", "change"), ("Enter", "run / bind"), ("Del", "default key"), ("Tab", "section"), ("Esc", "close"), ("Pad", "D-pad A B LB RB")]
                };
                let mut x = hints.min.x + 16.0;
                for (k, what) in keys {
                    let r = keycap(&p, pos2(x, hints.center().y), k, Align2::LEFT_CENTER);
                    let g = p.text(pos2(r.max.x + 5.0, hints.center().y), Align2::LEFT_CENTER, *what, FontId::proportional(12.5), DIM);
                    x = g.max.x + 14.0;
                }
            }
        });
        if let Some(tab) = header_click {
            self.tab = tab;
            self.keep_in_view = true;
        }
        if let Some(i) = cat_click {
            self.search.clear();
            self.cat = i;
            self.sel[0] = 0;
            self.scroll[0] = 0.0;
        }
    }

    /// The rows, scrolled so the picked one shows; the mouse picks and runs.
    fn list(&mut self, ui: &mut egui::Ui, rows: &[Row], area: Rect) {
        let t = self.tab_i();
        let p = ui.painter().with_clip_rect(area);
        // Group headers in the settings and in a search.
        let grouped = self.tab == Tab::Settings || !self.search.is_empty();
        let mut ys = Vec::with_capacity(rows.len());
        let mut y = 0.0;
        for (i, r) in rows.iter().enumerate() {
            if grouped && (i == 0 || rows[i - 1].group != r.group) {
                y += if i == 0 { 22.0 } else { 30.0 };
            }
            ys.push(y);
            y += ROW_H;
        }
        let total = y;
        let view = area.height();
        if self.keep_in_view
            && let Some(&sy) = ys.get(self.sel[t])
        {
            let header = if grouped { 26.0 } else { 0.0 };
            if sy - header < self.scroll[t] {
                self.scroll[t] = (sy - header).max(0.0);
            } else if sy + ROW_H > self.scroll[t] + view {
                self.scroll[t] = sy + ROW_H - view;
            }
            self.keep_in_view = false;
        }
        self.scroll[t] = self.scroll[t].clamp(0.0, (total - view).max(0.0));
        let off = self.scroll[t];
        if rows.is_empty() {
            let msg = if self.tab == Tab::Trainer && Cat::ALL[self.cat] == Cat::Fav && self.search.is_empty() {
                "No favourites yet: pick a feature and press * (or X on a pad, or click its star)."
            } else {
                "Nothing matches."
            };
            p.text(area.center(), Align2::CENTER_CENTER, msg, FontId::proportional(15.0), DIM);
            return;
        }
        let mut clicked: Option<(usize, Act)> = None;
        let mut fav_click: Option<usize> = None;
        for (i, row) in rows.iter().enumerate() {
            let top = area.min.y + ys[i] - off;
            if grouped && (i == 0 || rows[i - 1].group != row.group) {
                let hy = top - 13.0;
                if hy > area.min.y - 20.0 && hy < area.max.y {
                    p.text(pos2(area.min.x + 10.0, hy), Align2::LEFT_CENTER, row.group.to_uppercase(), bold(12.0), ACCENT);
                }
            }
            if top + ROW_H < area.min.y || top > area.max.y {
                continue;
            }
            let r = Rect::from_min_size(pos2(area.min.x, top), vec2(area.width(), ROW_H));
            let vis = r.intersect(area);
            let resp = ui.interact(vis, Id::new(("row", t, &row.id)), Sense::click());
            if resp.hovered() && self.mouse_moved {
                self.sel[t] = i;
            }
            let picked = self.sel[t] == i;
            if picked {
                p.rect_filled(r, CornerRadius::same(7), ACCENT_BG);
                p.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 5.0), vec2(3.0, ROW_H - 10.0)), CornerRadius::same(2), ACCENT);
            } else if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(7), Color32::from_white_alpha(6));
            }
            let off_row = matches!(row.avail, Avail::Off(_));
            let label_col = if off_row { FAINT } else { TEXT };
            let mut x = r.min.x + 10.0;
            if let Some(fav) = row.fav {
                let star = Rect::from_center_size(pos2(x + 9.0, r.center().y), vec2(22.0, ROW_H));
                p.text(star.center(), Align2::CENTER_CENTER, if fav { "★" } else { "☆" }, symbol(15.0), if fav { WARN } else { FAINT });
                if resp.clicked() && self.mouse.is_some_and(|m| star.contains(m)) {
                    fav_click = Some(i);
                }
                x += 24.0;
            }
            let g = p.text(pos2(x, r.center().y), Align2::LEFT_CENTER, &row.label, FontId::proportional(15.5), label_col);
            let mut bx = g.max.x + 8.0;
            let mut badge = |text: &str, col: Color32| {
                let br = pill(&p, pos2(bx, r.center().y), text, col, Align2::LEFT_CENTER, 11.0);
                bx = br.max.x + 5.0;
            };
            match &row.avail {
                Avail::Off(_) => badge("N/A", BAD),
                Avail::Experimental(_) => badge("EXP", WARN),
                Avail::Ready => {}
            }
            if row.restart {
                badge("RESTART", DIM);
            }
            if row.changed {
                badge("CHANGED", ACCENT);
            }
            // The value on the right.
            let right = r.max.x - 12.0;
            let cy = r.center().y;
            match &row.value {
                Value::Toggle(on) => {
                    let sw = Rect::from_min_size(pos2(right - 46.0, cy - 11.0), vec2(46.0, 22.0));
                    let col = if off_row { LINE } else if *on { GOOD } else { Color32::from_rgb(70, 74, 90) };
                    p.rect_filled(sw, CornerRadius::same(11), col);
                    let knob = if *on { sw.right_center() - vec2(11.0, 0.0) } else { sw.left_center() + vec2(11.0, 0.0) };
                    p.circle_filled(knob, 8.0, Color32::WHITE);
                    p.text(pos2(sw.min.x - 8.0, cy), Align2::RIGHT_CENTER, if *on { "ON" } else { "OFF" }, bold(12.5), if *on { GOOD } else { DIM });
                }
                Value::Pick(v) => {
                    let g = p.layout_no_wrap(v.clone(), FontId::proportional(15.0), if off_row { FAINT } else { TEXT });
                    let vw = g.size().x.max(70.0);
                    let rarrow = Rect::from_center_size(pos2(right - 8.0, cy), vec2(22.0, ROW_H));
                    let larrow = Rect::from_center_size(pos2(right - 8.0 - vw - 30.0, cy), vec2(22.0, ROW_H));
                    let acol = if picked { ACCENT } else { DIM };
                    triangle(&p, larrow.center(), -1.0, acol);
                    triangle(&p, rarrow.center(), 1.0, acol);
                    p.galley(pos2((larrow.max.x + rarrow.min.x) / 2.0 - g.size().x / 2.0, cy - g.size().y / 2.0), g, TEXT);
                    if resp.clicked()
                        && let Some(m) = self.mouse
                    {
                        if larrow.expand(4.0).contains(m) {
                            clicked = Some((i, Act::Step(-1, false)));
                        } else if rarrow.expand(4.0).contains(m) {
                            clicked = Some((i, Act::Step(1, false)));
                        }
                    }
                    if resp.secondary_clicked() {
                        clicked = Some((i, Act::Step(-1, false)));
                    }
                }
                Value::Button(b) => {
                    let g = p.layout_no_wrap((*b).to_owned(), bold(13.5), if off_row { FAINT } else { TEXT });
                    let br = Rect::from_min_size(pos2(right - g.size().x - 24.0, cy - 12.0), vec2(g.size().x + 24.0, 24.0));
                    p.rect_filled(br, CornerRadius::same(6), if picked && !off_row { ACCENT } else { Color32::from_rgb(52, 56, 72) });
                    p.galley(br.center() - g.size() / 2.0, g, TEXT);
                }
                Value::Info(v) => {
                    p.text(pos2(right, cy), Align2::RIGHT_CENTER, v, FontId::proportional(13.0), DIM);
                }
                Value::Edit(v) => {
                    let editing = self.editing.as_ref().filter(|(id, _)| *id == row.id).map(|(_, t)| t.clone());
                    let fr = Rect::from_min_size(pos2(right - 240.0, cy - 12.0), vec2(240.0, 24.0));
                    p.rect_filled(fr, CornerRadius::same(5), BG);
                    p.rect_stroke(fr, CornerRadius::same(5), Stroke::new(1.0_f32, if editing.is_some() { ACCENT } else { LINE }), StrokeKind::Inside);
                    let text = editing.clone().unwrap_or_else(|| if v.is_empty() { "x y z".to_owned() } else { v.clone() });
                    let g = p.text(fr.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, &text, FontId::monospace(13.0), if editing.is_some() { TEXT } else { FAINT });
                    if editing.is_some() && (self.start.elapsed().as_millis() / 500) % 2 == 0 {
                        p.vline(g.max.x + 1.0, (fr.min.y + 5.0)..=(fr.max.y - 5.0), Stroke::new(1.5_f32, ACCENT));
                    }
                }
                Value::Keys(v) => {
                    let mut kx = right;
                    let capture = v.ends_with("...");
                    if capture {
                        p.text(pos2(kx, cy), Align2::RIGHT_CENTER, v, bold(13.5), ACCENT);
                    } else {
                        for k in v.split("  ").collect::<Vec<_>>().iter().rev() {
                            let kr = keycap(&p, pos2(kx, cy), k, Align2::RIGHT_CENTER);
                            kx = kr.min.x - 6.0;
                        }
                    }
                }
            }
            if resp.clicked() && clicked.is_none() && fav_click.is_none() {
                clicked = Some((i, Act::Activate));
            }
        }
        // A scroll bar when the rows don't fit.
        if total > view {
            let track = Rect::from_min_max(pos2(area.max.x + 2.0, area.min.y), pos2(area.max.x + 5.0, area.max.y));
            let h = (view / total * view).max(24.0);
            let y = track.min.y + (off / (total - view)) * (view - h);
            p.rect_filled(Rect::from_min_size(pos2(track.min.x, y), vec2(3.0, h)), CornerRadius::same(2), FAINT);
        }
        if let Some(i) = fav_click {
            self.sel[t] = i;
            self.fav(rows, i);
        }
        if let Some((i, act)) = clicked {
            self.sel[t] = i;
            self.act(rows, i, act);
        }
    }
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn symbol(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("symbol".into()))
}

/// A rounded label; its rectangle.
fn pill(p: &egui::Painter, at: Pos2, text: &str, col: Color32, align: Align2, size: f32) -> Rect {
    let g = p.layout_no_wrap(text.to_owned(), bold(size), col);
    let s = g.size() + vec2(14.0, 6.0);
    let r = align.anchor_size(at, s);
    p.rect_filled(r, CornerRadius::same((s.y / 2.0) as u8), col.gamma_multiply(0.16));
    p.rect_stroke(r, CornerRadius::same((s.y / 2.0) as u8), Stroke::new(1.0_f32, col.gamma_multiply(0.5)), StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, col);
    r
}

/// A key as a keycap; its rectangle.
fn keycap(p: &egui::Painter, at: Pos2, text: &str, align: Align2) -> Rect {
    let g = p.layout_no_wrap(text.to_owned(), bold(11.5), TEXT);
    let s = vec2(g.size().x + 10.0, 18.0).max(vec2(18.0, 18.0));
    let r = align.anchor_size(at, s);
    p.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(52, 56, 72));
    p.rect_filled(Rect::from_min_size(pos2(r.min.x, r.max.y - 2.0), vec2(r.width(), 2.0)), CornerRadius::same(2), Color32::from_rgb(34, 36, 46));
    p.galley(r.center() - g.size() / 2.0 - vec2(0.0, 1.0), g, TEXT);
    r
}

fn triangle(p: &egui::Painter, c: Pos2, dir: f32, col: Color32) {
    let pts = vec![c + vec2(-4.0 * dir, -6.0), c + vec2(5.0 * dir, 0.0), c + vec2(-4.0 * dir, 6.0)];
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

/// The first clause of a reason, for one line.
fn short(why: &str) -> String {
    why.split(" (").next().unwrap_or(why).to_owned()
}

/// Segoe UI from the PC's own fonts (crisper at small sizes than egui's
/// built-in ones, which stay as the fallback), its semibold for headings
/// and Segoe UI Symbol for stars, ticks and arrows.
fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let dir = std::env::var("WINDIR").map_or_else(|_| std::path::PathBuf::from(r"C:\Windows"), std::path::PathBuf::from).join("Fonts");
    let load = |file: &str| std::fs::read(dir.join(file)).ok();
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = Vec::new();
    let mut boldf = Vec::new();
    let mut sym = Vec::new();
    if let Some(b) = load("segoeui.ttf") {
        defs.font_data.insert("segoe".into(), egui::FontData::from_owned(b).into());
        prop.push("segoe".to_owned());
    }
    if let Some(b) = load("seguisb.ttf").or_else(|| load("segoeuib.ttf")) {
        defs.font_data.insert("segoe-bold".into(), egui::FontData::from_owned(b).into());
        boldf.push("segoe-bold".to_owned());
    }
    if let Some(b) = load("seguisym.ttf") {
        defs.font_data.insert("segoe-symbol".into(), egui::FontData::from_owned(b).into());
        sym.push("segoe-symbol".to_owned());
    }
    let mut p = prop.clone();
    p.extend(sym.iter().cloned());
    p.extend(base.iter().cloned());
    let mut bo = boldf.clone();
    bo.extend(prop.iter().cloned());
    bo.extend(sym.iter().cloned());
    bo.extend(base.iter().cloned());
    let mut sy = sym.clone();
    sy.extend(prop.iter().cloned());
    sy.extend(base.iter().cloned());
    defs.families.insert(FontFamily::Proportional, p);
    defs.families.insert(FontFamily::Name("bold".into()), bo);
    defs.families.insert(FontFamily::Name("symbol".into()), sy);
    if let Some(b) = load("consola.ttf") {
        defs.font_data.insert("consolas".into(), egui::FontData::from_owned(b).into());
        defs.families.entry(FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    ctx.set_fonts(defs);
}
