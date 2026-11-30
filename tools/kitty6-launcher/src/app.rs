//! The window: a sidebar (the mark, Play, Settings, Controls, Setup, Logs),
//! the page picked, and a status bar.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Key, Layout, Margin, PointerButton, Rect, Sense, StrokeKind,
    Ui, UiBuilder, pos2, vec2,
};

use crate::args;
use crate::bindings::{self, Bindings};
use crate::download::{Download, Stage};
use crate::logs::Tail;
use crate::mark::{self, Marks};
use crate::runner::{self, Phase, Status, Task};
use crate::settings::{self, Choices, Console, Fps, Prefs, Res, SettingsFile};
use crate::system::{self, Game, Gpu, Hags, PageFile};
use crate::theme::{
    self, ACCENT, ACCENT_HI, BAD, BG, Btn, CHROME, EDGE, Icon, Kind, LINE, OK, RAISED, RAISED_LO, S1, S2, S3, S4, S5, S6,
    State, T_BODY, T_CAPTION, T_HERO, T_SMALL, TEXT, TEXT_2, TEXT_3, WARN, strong, txt,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Play,
    Settings,
    Controls,
    Setup,
    Logs,
}

impl Page {
    const ALL: [(Page, &'static str, Icon); 5] = [
        (Page::Play, "Play", Icon::Play),
        (Page::Settings, "Settings", Icon::Sliders),
        (Page::Controls, "Controls", Icon::Keyboard),
        (Page::Setup, "Setup", Icon::Checklist),
        (Page::Logs, "Logs", Icon::Terminal),
    ];

    pub fn from_name(name: &str) -> Option<Page> {
        Page::ALL.iter().find(|(_, n, _)| n.eq_ignore_ascii_case(name)).map(|(p, _, _)| *p)
    }
}

/// --screenshot: one page drawn at a given size and scale, saved as a PNG, then the window closes.
pub struct Shot {
    pub out: PathBuf,
    /// The window's inside, in pixels.
    pub size: [u32; 2],
    /// The display scale to draw at (1.25 is Windows' 125 %).
    pub scale: f32,
    pub page: Page,
    /// How far down the page to scroll first, in points.
    pub scroll: f32,
    pub done: Arc<Mutex<Option<Result<String, String>>>>,
    frames: u32,
    started: Instant,
    asked: bool,
}

impl Shot {
    pub fn new(out: PathBuf) -> Shot {
        Shot {
            out,
            size: [1366, 768],
            scale: 1.0,
            page: Page::Play,
            scroll: 0.0,
            done: Arc::new(Mutex::new(None)),
            frames: 0,
            started: Instant::now(),
            asked: false,
        }
    }
}

/// What Setup learns in the background (it takes a second or two).
#[derive(Clone)]
pub struct PcInfo {
    pub gpus: Vec<Gpu>,
    pub ram: (u64, u64),
    pub hags: Hags,
    pub page: PageFile,
    pub cargo: Option<String>,
    pub lossless: Option<PathBuf>,
}

impl PcInfo {
    pub fn gather() -> PcInfo {
        PcInfo {
            gpus: system::gpus(),
            ram: system::memory(),
            hags: system::hags(),
            page: system::page_file(),
            cargo: system::cargo_version(),
            lossless: system::lossless_scaling(),
        }
    }
}

/// Quick checks, made again every two seconds (file look-ups only).
struct Checks {
    game: Game,
    diag: Option<(PathBuf, SystemTime)>,
    release: Option<(PathBuf, SystemTime)>,
    streamline: PathBuf,
    streamline_ok: bool,
    prepared: Option<SystemTime>,
    mods: Vec<(String, String)>,
}

impl Checks {
    fn make(repo: &Path, prefs: &Prefs) -> Checks {
        let streamline = system::streamline_dir(&prefs.streamline_dir);
        Checks {
            game: system::find_game(repo, &prefs.game_exe),
            diag: system::victory_build(repo, "diag"),
            release: system::victory_build(repo, "release"),
            streamline_ok: system::has_streamline(&streamline),
            streamline,
            prepared: system::prepared_at(&prefs.build),
            mods: system::mods(repo),
        }
    }

    fn build_ok(&self, build: &str) -> bool {
        if build == "release" { self.release.is_some() } else { self.diag.is_some() }
    }
}

#[derive(Clone, PartialEq)]
enum WorkKind {
    Build(String),
    Prepare,
}

/// Waiting for a key or mouse button for a binding.
struct Listen {
    action: &'static str,
    add: bool,
    opened: u64,
    mods: egui::Modifiers,
    cancel_rect: Rect,
}

pub struct App {
    repo: PathBuf,
    settings_path: PathBuf,
    file: SettingsFile,
    file_stamp: Option<SystemTime>,
    choices: Choices,
    extras: Vec<(String, String)>,
    new_switch: (String, String),
    prefs: Prefs,
    page: Page,
    info: Arc<Mutex<Option<PcInfo>>>,
    checks: Checks,
    checked: Instant,
    play: Option<Task>,
    work: Option<(WorkKind, Task)>,
    download: Option<Download>,
    other_run: Arc<AtomicBool>,
    tail: Tail,
    tail_checked: Instant,
    follow: bool,
    filter: String,
    bindings_path: PathBuf,
    bindings: Bindings,
    bindings_stamp: Option<SystemTime>,
    listen: Option<Listen>,
    frame: u64,
    toast: Option<(String, Instant, State)>,
    custom_fps: u32,
    trim_s: u32,
    marks: Marks,
    /// Where the window is (x, y, width, height in points), kept for the next start.
    window: Option<[f32; 4]>,
    saved_at: Option<SystemTime>,
    shot: Option<Shot>,
}

fn stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

fn gather_in_background(slot: &Arc<Mutex<Option<PcInfo>>>) {
    let slot = slot.clone();
    std::thread::spawn(move || {
        let info = PcInfo::gather();
        *slot.lock().unwrap() = Some(info);
    });
}

fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, repo: PathBuf, shot: Option<Shot>) -> App {
        theme::install(&cc.egui_ctx);
        let settings_path = system::settings_path(&repo);
        let file = SettingsFile::load(&settings_path).unwrap_or_default();
        let prefs = Prefs::from_file(&SettingsFile::load(&system::prefs_path()).unwrap_or_default());
        let choices = Choices::from_file(&file);
        let extras = settings::extra_switches(&file);
        let info = Arc::new(Mutex::new(None));
        gather_in_background(&info);
        let other_run = Arc::new(AtomicBool::new(false));
        {
            let flag = other_run.clone();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                loop {
                    let now = system::victory_running();
                    if flag.swap(now, Ordering::Relaxed) != now {
                        ctx.request_repaint();
                    }
                    std::thread::sleep(Duration::from_secs(3));
                }
            });
        }
        let bindings_path = file.get(settings::MNK_BINDINGS).filter(|p| !p.is_empty()).map_or_else(system::default_bindings_path, PathBuf::from);
        let bindings = Bindings::load(&bindings_path);
        let checks = Checks::make(&repo, &prefs);
        let page = match &shot {
            Some(s) => s.page,
            None if prefs.setup_done => Page::Play,
            None => Page::Setup,
        };
        App {
            file_stamp: stamp(&settings_path),
            custom_fps: match choices.fps {
                Fps::Limit(n) => n,
                _ => 45,
            },
            trim_s: choices.trim_cache_s.unwrap_or(30),
            repo,
            settings_path,
            file,
            choices,
            extras,
            new_switch: (String::new(), String::new()),
            prefs,
            page,
            info,
            checks,
            checked: Instant::now(),
            play: None,
            work: None,
            download: None,
            other_run,
            tail: Tail::new(),
            tail_checked: Instant::now() - Duration::from_secs(10),
            follow: true,
            filter: String::new(),
            bindings_stamp: stamp(&bindings_path),
            bindings_path,
            bindings,
            listen: None,
            frame: 0,
            toast: None,
            marks: Marks::default(),
            window: None,
            saved_at: None,
            shot,
        }
    }

    fn toast(&mut self, text: impl Into<String>, state: State) {
        self.toast = Some((text.into(), Instant::now(), state));
    }

    // ---- saving -------------------------------------------------------------------------

    fn save_settings(&mut self) {
        self.file.ensure_header(&settings::HEADER);
        self.choices.apply(&mut self.file);
        settings::set_extra_switches(&mut self.file, &self.extras);
        match self.file.save(&self.settings_path) {
            Ok(()) => {
                self.file_stamp = stamp(&self.settings_path);
                self.saved_at = Some(SystemTime::now());
            }
            Err(e) => self.toast(format!("Could not save victory-settings.txt: {e}"), State::Bad),
        }
    }

    fn save_prefs(&mut self) {
        let path = system::prefs_path();
        let mut f = SettingsFile::load(&path).unwrap_or_default();
        self.prefs.apply(&mut f);
        if let Err(e) = f.save(&path) {
            self.toast(format!("Could not save the launcher's choices: {e}"), State::Bad);
        }
    }

    fn save_bindings(&mut self) {
        match self.bindings.save(&self.bindings_path) {
            Ok(()) => self.bindings_stamp = stamp(&self.bindings_path),
            Err(e) => self.toast(format!("Could not save the bindings: {e}"), State::Bad),
        }
    }

    /// The settings file again, if something else (the F1 menu) changed it.
    fn reload_if_changed(&mut self, ctx: &egui::Context) {
        let now = stamp(&self.settings_path);
        if now != self.file_stamp && !ctx.wants_keyboard_input() {
            self.file_stamp = now;
            if let Ok(f) = SettingsFile::load(&self.settings_path) {
                self.file = f;
                self.choices = Choices::from_file(&self.file);
                self.extras = settings::extra_switches(&self.file);
                self.toast("Settings changed in game (F1 menu): read again.", State::Info);
            }
        }
        let b = stamp(&self.bindings_path);
        if b != self.bindings_stamp && self.listen.is_none() {
            self.bindings_stamp = b;
            self.bindings = Bindings::load(&self.bindings_path);
        }
    }

    // ---- running ------------------------------------------------------------------------

    fn game_path(&self) -> Option<PathBuf> {
        match &self.checks.game {
            Game::Found(p) => Some(p.clone()),
            _ => None,
        }
    }

    fn plan(&self, prepare_only: bool) -> args::RunPlan {
        let mods: Vec<String> = self.checks.mods.iter().map(|(n, _)| n.clone()).collect();
        let exe = self.game_path();
        let cx = args::Context {
            repo: &self.repo,
            exe: exe.as_deref(),
            mods: &mods,
            settings_path: &self.settings_path,
            bindings: Some(&self.bindings_path),
        };
        args::plan(&self.file, &self.prefs, &cx, prepare_only)
    }

    fn run_env(&self) -> Vec<(String, String)> {
        let mut env = Vec::new();
        if !self.prefs.streamline_dir.is_empty() {
            env.push(("VICTORY_STREAMLINE_DIR".to_owned(), self.prefs.streamline_dir.clone()));
        }
        env
    }

    fn busy_play(&self) -> bool {
        self.play.as_ref().is_some_and(Task::running)
    }

    fn busy_work(&self) -> bool {
        self.work.as_ref().is_some_and(|(_, t)| t.running())
    }

    fn start_play(&mut self) {
        if self.shot.is_some() {
            return;
        }
        // The file may have been changed in game since it was read.
        if let Ok(f) = SettingsFile::load(&self.settings_path) {
            self.file = f;
        }
        self.save_settings();
        if self.choices.mnk && !self.bindings_path.exists() {
            self.save_bindings();
        }
        let plan = self.plan(false);
        let task = Task::spawn("play", "powershell.exe", &plan.powershell_args(), &self.repo, &self.run_env());
        task.note(format!("> {}", plan.display()));
        self.play = Some(task);
        self.tail = Tail::new();
        if self.prefs.lossless {
            if let Some(ls) = self.info.lock().unwrap().as_ref().and_then(|i| i.lossless.clone()) {
                system::open(&ls);
            }
        }
    }

    fn start_prepare(&mut self) {
        if self.shot.is_some() {
            return;
        }
        self.save_settings();
        let plan = self.plan(true);
        let task = Task::spawn("prepare", "powershell.exe", &plan.powershell_args(), &self.repo, &self.run_env());
        task.note(format!("> {}", plan.display()));
        self.work = Some((WorkKind::Prepare, task));
    }

    fn start_build(&mut self, build: &str) {
        if self.shot.is_some() {
            return;
        }
        let args: Vec<String> = system::build_command(build).into_iter().map(str::to_owned).collect();
        let task = Task::spawn("build", "cargo", &args, &self.repo, &[]);
        task.note(format!("> cargo {}", args.join(" ")));
        self.work = Some((WorkKind::Build(build.to_owned()), task));
    }

    fn setup_needed(&self) -> bool {
        !matches!(self.checks.game, Game::Found(_)) || !self.checks.build_ok(&self.prefs.build)
    }

    /// What is missing before Play can start, in words.
    fn missing(&self) -> Vec<&'static str> {
        let mut what = Vec::new();
        if !matches!(self.checks.game, Game::Found(_)) {
            what.push("the title's executable");
        }
        if !self.checks.build_ok(&self.prefs.build) {
            what.push(if self.prefs.build == "release" { "a release build of victory.exe" } else { "a diagnostics build of victory.exe" });
        }
        what
    }

    // ---- input for bindings ---------------------------------------------------------------

    fn listen_input(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.listen else { return };
        if self.frame <= l.opened + 1 {
            l.mods = ctx.input(|i| i.modifiers);
            return;
        }
        let cancel_rect = l.cancel_rect;
        let (heard, cancel, mods) = ctx.input(|i| {
            let mut heard: Option<String> = None;
            let mut cancel = false;
            for e in &i.events {
                match e {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => {
                        if *key == Key::Escape {
                            cancel = true;
                        } else if heard.is_none() {
                            heard = bindings::key_name(*key);
                        }
                    }
                    egui::Event::PointerButton { button, pressed: true, pos, .. } => {
                        if cancel_rect.contains(*pos) {
                            continue;
                        }
                        let name = match button {
                            PointerButton::Primary => "Mouse1",
                            PointerButton::Secondary => "Mouse2",
                            PointerButton::Middle => "Mouse3",
                            PointerButton::Extra1 => "Mouse4",
                            PointerButton::Extra2 => "Mouse5",
                        };
                        heard.get_or_insert_with(|| name.to_owned());
                    }
                    _ => {}
                }
            }
            (heard, cancel, i.modifiers)
        });
        let mut heard = heard;
        if heard.is_none() {
            if mods.shift && !l.mods.shift {
                heard = Some("Shift".into());
            } else if mods.ctrl && !l.mods.ctrl {
                heard = Some("Ctrl".into());
            } else if mods.alt && !l.mods.alt {
                heard = Some("Alt".into());
            }
        }
        l.mods = mods;
        if cancel {
            self.listen = None;
            return;
        }
        if let Some(k) = heard {
            let (action, add) = (l.action, l.add);
            self.listen = None;
            self.bind(action, &k, add);
        }
    }

    fn bind(&mut self, action: &str, key: &str, add: bool) {
        let mut keys = if add { self.bindings.keys(action) } else { Vec::new() };
        if !keys.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            keys.push(key.to_owned());
        }
        self.bindings.set_keys(action, &keys);
        self.save_bindings();
        if let Some(other) = self.bindings.action_of(key).filter(|o| *o != action) {
            self.toast(format!("{} is also bound to {other}.", bindings::pretty(key)), State::Warn);
        }
    }

    // ---- the window's place, and --screenshot ----------------------------------------------

    fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, inner, min, max, full) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.minimized, v.maximized, v.fullscreen)
        });
        if min == Some(true) || max == Some(true) || full == Some(true) {
            return;
        }
        if let (Some(o), Some(i)) = (outer, inner) {
            self.window = Some([o.min.x, o.min.y, i.width(), i.height()]);
        }
    }

    fn drive_shot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        shot.frames += 1;
        ctx.request_repaint();
        let native = ctx.native_pixels_per_point().unwrap_or(1.0);
        let want = vec2(shot.size[0] as f32, shot.size[1] as f32);
        if shot.frames == 1 {
            ctx.set_zoom_factor(shot.scale / native);
            return;
        }
        let ppp = ctx.pixels_per_point();
        let got = ctx.content_rect().size() * ppp;
        let info_ready = self.info.lock().unwrap().is_some();
        let settled = (got - want).abs().max_elem() <= 1.5;
        // The size is asked in points, which the zoom has changed: ask again until it is right.
        if !settled && shot.frames % 4 == 2 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want / ppp));
        }
        let waited = shot.started.elapsed();
        if !shot.asked && shot.frames > 12 && settled && (info_ready || waited > Duration::from_secs(6)) {
            shot.asked = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = image {
            let r = mark::save_screenshot(&img, &shot.out).map(|()| format!("{} ({}x{})", shot.out.display(), img.size[0], img.size[1]));
            *shot.done.lock().unwrap() = Some(r);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if waited > Duration::from_secs(25) {
            *shot.done.lock().unwrap() = Some(Err(format!("no screenshot after 25 s (window {got:?}, wanted {want:?})")));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame += 1;
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.checks = Checks::make(&self.repo, &self.prefs);
            self.checked = Instant::now();
            self.reload_if_changed(ctx);
        }
        self.listen_input(ctx);
        // The log: the run's own, else the newest.
        if self.tail_checked.elapsed() > Duration::from_millis(500) {
            self.tail_checked = Instant::now();
            let from_run = self.play.as_ref().and_then(|t| match runner::phase(&t.last_lines(400)) {
                Phase::Running(Some(log)) => Some(PathBuf::from(log)),
                _ => None,
            });
            let path = from_run.or_else(|| crate::logs::newest_log(&system::local_victory().join("logs")));
            self.tail.refresh(path);
        }
        if self.shot.is_none() {
            self.track_window(ctx);
        }

        egui::TopBottomPanel::bottom("status")
            .exact_height(28.0)
            .frame(egui::Frame::new().fill(CHROME).inner_margin(Margin::symmetric(16, 0)))
            .show_separator_line(false)
            .show(ctx, |ui| self.status_bar(ui));
        egui::SidePanel::left("nav")
            .exact_width(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(CHROME).inner_margin(Margin { left: 12, right: 12, top: 16, bottom: 12 }))
            .show(ctx, |ui| self.nav(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ctx, |ui| {
            // The 1-point lines between the panels.
            let r = ui.max_rect();
            let p = ui.painter();
            p.line_segment([pos2(r.left() + 0.5, r.top()), pos2(r.left() + 0.5, r.bottom())], theme::st(1.0, LINE));
            p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], theme::st(1.0, LINE));
            self.page_area(ui);
        });
        self.listen_modal(ctx);
        self.toast_area(ctx);
        self.drive_shot(ctx);

        let busy = self.busy_play() || self.busy_work() || self.download.as_ref().is_some_and(Download::busy);
        ctx.request_repaint_after(if busy { Duration::from_millis(250) } else { Duration::from_secs(1) });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.shot.is_some() {
            return;
        }
        if let Some(r) = self.window {
            let path = system::prefs_path();
            let mut f = SettingsFile::load(&path).unwrap_or_default();
            settings::set_window(&mut f, r);
            let _ = f.save(&path);
        }
    }
}

/// The widest the page's column gets, and the space around it.
const CONTENT_MAX: f32 = 920.0;

impl App {
    fn page_area(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let side = if full.width() < 900.0 { S5 } else { S6 };
        let cw = (full.width() - side * 2.0).min(CONTENT_MAX).max(200.0);
        let left = full.left() + ((full.width() - cw) / 2.0).max(side);
        let top_pad = if full.height() < 640.0 { S5 } else { S6 };
        if self.page == Page::Logs {
            // The log fills the height; nothing else on the page scrolls.
            let rect = Rect::from_min_max(pos2(left, full.top() + top_pad), pos2(left + cw, full.bottom() - S5));
            ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_width(cw);
                self.page_logs(ui);
            });
            return;
        }
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(self.page as u8);
        if let Some(s) = self.shot.as_ref().filter(|s| s.scroll > 0.0 && s.frames < 4) {
            area = area.vertical_scroll_offset(s.scroll);
        }
        area.show(ui, |ui| {
            let origin = ui.cursor().min;
            let x = left - full.left() + origin.x;
            let rect = Rect::from_min_size(pos2(x, origin.y + top_pad), vec2(cw, f32::INFINITY));
            ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_width(cw);
                match self.page {
                    Page::Play => self.page_play(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::Controls => self.page_controls(ui),
                    Page::Setup => self.page_setup(ui),
                    Page::Logs => {}
                }
                ui.add_space(S6);
            });
        });
    }
}

// ---- frame: sidebar, status bar, toasts ----------------------------------------------------

impl App {
    fn nav(&mut self, ui: &mut Ui) {
        // The mark and the name.
        let (brand, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let m = Rect::from_center_size(pos2(brand.left() + 4.0 + 14.0, brand.center().y), vec2(28.0, 28.0));
        self.marks.paint(ui, m);
        ui.painter().text(pos2(m.right() + 10.0, brand.center().y), Align2::LEFT_CENTER, "Kitty6", theme::semibold(17.0), TEXT);
        ui.add_space(S5);

        for (page, name, icon) in Page::ALL {
            let picked = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, picked, name));
            let hovered = resp.hovered();
            let p = ui.painter();
            if picked {
                p.rect_filled(rect, CornerRadius::same(6), RAISED);
                p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(2.0, rect.height() - 20.0)), CornerRadius::same(1), ACCENT);
            } else if hovered {
                p.rect_filled(rect, CornerRadius::same(6), RAISED_LO);
            }
            let fg = if picked || hovered { TEXT } else { TEXT_2 };
            theme::paint_icon(p, icon, pos2(rect.left() + 22.0, rect.center().y), 16.0, if picked { TEXT } else { TEXT_3 });
            let font = if picked { theme::semibold(T_BODY) } else { theme::regular(T_BODY) };
            p.text(pos2(rect.left() + 42.0, rect.center().y), Align2::LEFT_CENTER, name, font, fg);
            let badge = if page == Page::Setup && self.setup_needed() {
                Some(WARN)
            } else if page == Page::Play && self.busy_play() {
                Some(OK)
            } else {
                None
            };
            if let Some(c) = badge {
                theme::dot(p, pos2(rect.right() - 14.0, rect.center().y), c);
            }
            theme::focus_ring(ui, &resp, rect, CornerRadius::same(6));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }

        // The repository, at the bottom.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let name = self.repo.file_name().map_or_else(|| self.repo.display().to_string(), |n| n.to_string_lossy().into_owned());
            let w = ui.available_width();
            let r = theme::elided(ui, &name, T_SMALL, TEXT_2, w).interact(Sense::click());
            let r = r.on_hover_text(format!("{}\nClick to open the folder.", self.repo.display()));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                system::open(&self.repo);
            }
            ui.add_space(-4.0);
            ui.label(txt("Repository", T_CAPTION, TEXT_3));
            ui.add_space(S2);
            theme::hline(ui);
        });
    }

    /// The status bar's message: what the launcher is doing, or what it waits for.
    fn status(&self) -> (State, String) {
        if let Some(t) = &self.play {
            let lines = t.last_lines(400);
            let secs = t.started.elapsed().as_secs();
            if t.running() {
                return match runner::phase(&lines) {
                    Phase::Starting => (State::Busy, format!("Starting  {}", clock(secs))),
                    Phase::Translating => (State::Busy, format!("Translating the title's shaders  {}", clock(secs))),
                    Phase::Compiling => (State::Busy, format!("Compiling pipelines  {}", clock(secs))),
                    Phase::Running(_) => (State::Ok, format!("Running  {}", clock(secs))),
                    Phase::Refused(why) => (State::Bad, why),
                };
            }
        }
        if let Some((k, t)) = &self.work {
            if t.running() {
                let secs = t.started.elapsed().as_secs();
                return match k {
                    WorkKind::Prepare => (State::Busy, format!("Preparing shaders  {}", clock(secs))),
                    WorkKind::Build(b) => (State::Busy, format!("Building the {b} layer  {}", clock(secs))),
                };
            }
        }
        if let Some(d) = &self.download {
            match d.stage() {
                Stage::Asking => return (State::Busy, "Streamline: asking GitHub".into()),
                Stage::Downloading { got, total } => {
                    return (State::Busy, format!("Streamline: {:.0} of {:.0} MB", got as f64 / 1048576.0, total as f64 / 1048576.0));
                }
                Stage::Unpacking => return (State::Busy, "Streamline: unpacking".into()),
                _ => {}
            }
        }
        if self.other_run.load(Ordering::Relaxed) {
            return (State::Warn, "victory.exe is running, started outside the launcher".into());
        }
        let missing = self.missing();
        if !missing.is_empty() {
            return (State::Warn, format!("Setup needed: {}", missing.join(", ")));
        }
        if let Some(t) = &self.play {
            let secs = t.started.elapsed().as_secs();
            match t.status() {
                Status::Exited(Some(0)) => return (State::Ok, "Ready. The last run ended normally".into()),
                Status::Exited(Some(c)) if !t.stopped_by_user => return (State::Bad, format!("Ready. The last run exited with code {c}")),
                Status::Failed(e) => return (State::Bad, e),
                _ => {
                    let _ = secs;
                }
            }
        }
        let build = if self.prefs.build == "release" { "release" } else { "diagnostics" };
        (State::Ok, format!("Ready  ·  {build} build"))
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let (state, text) = self.status();
        let rect = ui.max_rect();
        let p = ui.painter();
        let cy = rect.center().y;
        theme::dot(p, pos2(rect.left() + 4.0, cy), state.color());
        // The right side first: the version, when the settings were saved, the live numbers.
        let mut right = vec![concat!("v", env!("CARGO_PKG_VERSION")).to_owned()];
        if let Some(t) = self.saved_at {
            right.push(format!("Settings saved {}", system::ago(t)));
        }
        if self.busy_play() {
            if let Some(pn) = &self.tail.panel {
                right.push(format!("{:.1} fps  ·  {:.1} ms  ·  VRAM {:.1} / {:.1} GB", pn.fps, pn.frame_ms, pn.vram_gb, pn.vram_budget_gb));
            }
        }
        let mut x = rect.right();
        for (i, s) in right.iter().enumerate() {
            let g = p.layout_no_wrap(s.clone(), theme::regular(T_CAPTION), TEXT_3);
            if x - g.size().x < rect.left() + 260.0 {
                break;
            }
            x -= g.size().x;
            p.galley(pos2(x, cy - g.size().y / 2.0), g, if i == 0 { TEXT_3 } else { TEXT_2 });
            x -= S5;
        }
        let maxw = (x - rect.left() - 16.0).max(40.0);
        let mut job = egui::text::LayoutJob::simple_singleline(text, theme::regular(T_CAPTION), TEXT_2);
        job.wrap = egui::text::TextWrapping { max_width: maxw, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let g = p.layout_job(job);
        p.galley(pos2(rect.left() + 14.0, cy - g.size().y / 2.0), g, TEXT_2);
    }

    fn toast_area(&mut self, ctx: &egui::Context) {
        let Some((text, at, state)) = self.toast.clone() else { return };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::new("toast")).anchor(Align2::RIGHT_BOTTOM, vec2(-S4, -(28.0 + S4))).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(RAISED)
                .stroke(theme::st(1.0, EDGE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 10))
                .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: theme::with_alpha(Color32::BLACK, 110) })
                .show(ui, |ui| {
                    ui.set_max_width(360.0);
                    ui.horizontal(|ui| {
                        theme::status_mark(ui, state, 16.0);
                        theme::wrapped(ui, txt(text, T_SMALL, TEXT));
                    });
                });
        });
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

// ---- Play ------------------------------------------------------------------------------

impl App {
    fn summary(&self) -> Vec<String> {
        let c = &self.choices;
        let mut v = vec![match c.console {
            Console::SeriesS => "Series S".to_owned(),
            Console::SeriesX => format!("Series X {}", c.res.short()),
        }];
        v.push(if c.dlss == "off" { "No DLSS".into() } else { format!("DLSS {}", settings::dlss_label(&c.dlss)) });
        if c.framegen_on() {
            v.push("Frame generation 2x".into());
        }
        v.push(c.fps.label());
        v.push(if self.prefs.build == "release" { "Release build".into() } else { "Diagnostics build".into() });
        let on = self.checks.mods.iter().filter(|(m, _)| !self.prefs.mods_off.contains(m)).count();
        v.push(format!("{on} of {} mods", self.checks.mods.len()));
        if c.mnk {
            v.push("Mouse and keyboard".into());
        }
        v
    }

    fn page_play(&mut self, ui: &mut Ui) {
        let running = self.busy_play();
        let other = self.other_run.load(Ordering::Relaxed) && !running;
        let prep_busy = self.busy_work();
        let game_ok = matches!(self.checks.game, Game::Found(_));
        let build_ok = self.checks.build_ok(&self.prefs.build);

        // The hero: the mark, what state things are in, and Play.
        let w = ui.available_width();
        let wide = w >= 560.0;
        let mark = if wide { (w * 0.17).clamp(104.0, 152.0) } else { 72.0 };
        let headline = if running {
            "Running"
        } else if other {
            "Already running"
        } else if !game_ok || !build_ok {
            "Setup needed"
        } else {
            "Ready to play"
        };
        let hero = |app: &mut App, ui: &mut Ui| {
            ui.label(strong(headline, T_HERO, TEXT));
            ui.add_space(S1);
            // The choices in effect, wrapped between items, never inside one.
            theme::inline_list(ui, &app.summary(), T_BODY, TEXT_2);
            ui.add_space(S4);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(S2, S2);
                if running {
                    if Btn::new("Stop").kind(Kind::Danger).icon(Icon::Stop).large().show(ui).on_hover_text("Ends the run this launcher started, and only that one.").clicked() {
                        if let Some(t) = &mut app.play {
                            t.stop();
                        }
                    }
                } else {
                    let can = game_ok && build_ok && !other && !prep_busy;
                    let r = Btn::primary("Play").icon(Icon::Play).large().enabled(can).show(ui);
                    let r = if can {
                        r
                    } else {
                        r.on_disabled_hover_text(if other {
                            "victory.exe is running already."
                        } else if prep_busy {
                            "Wait for the build or the shader prepare to end."
                        } else if !game_ok {
                            "Find the title's executable on the Setup page first."
                        } else {
                            "Build victory.exe on the Setup page first."
                        })
                    };
                    if r.clicked() {
                        app.start_play();
                    }
                }
                if Btn::new("Settings").icon(Icon::Sliders).large().kind(Kind::Secondary).show(ui).clicked() {
                    app.page = Page::Settings;
                }
            });
            ui.add_space(S3);
            let (text, col) = match &app.checks.game {
                Game::Found(p) => (format!("Title  {}", p.display()), TEXT_3),
                Game::Several(_) => ("Several game*.exe beside the repository: pick one in Setup.".into(), WARN),
                Game::Missing => ("The title's executable is not found yet.".into(), WARN),
            };
            let w = ui.available_width();
            theme::elided(ui, &text, T_CAPTION, col, w);
        };
        if wide {
            let top = ui.cursor().min;
            let m = Rect::from_min_size(top, vec2(mark, mark));
            self.marks.paint(ui, m);
            let text_rect = Rect::from_min_size(pos2(m.right() + S5, top.y + 4.0), vec2(w - mark - S5, 4000.0));
            let mut child = ui.new_child(UiBuilder::new().id_salt("hero").max_rect(text_rect).layout(Layout::top_down(Align::Min)));
            hero(self, &mut child);
            let used = child.min_rect().union(m);
            ui.advance_cursor_after_rect(used);
        } else {
            let (m, _) = ui.allocate_exact_size(vec2(mark, mark), Sense::hover());
            self.marks.paint(ui, m);
            ui.add_space(S3);
            hero(self, ui);
        }

        if (!game_ok || !build_ok) && !running {
            theme::section_gap(ui);
            let missing = self.missing().join(" and ");
            theme::row_with(ui, Some(State::Warn), "A few things to set up first", &format!("Missing: {missing}."), |ui| {
                if Btn::primary("Open Setup").show(ui).clicked() {
                    self.page = Page::Setup;
                }
            });
        }

        theme::section_gap(ui);
        theme::section(ui, "Session");
        self.play_status(ui);

        theme::section_gap(ui);
        theme::section(ui, "Live numbers");
        theme::hline(ui);
        ui.add_space(S3);
        self.readout(ui);

        theme::section_gap(ui);
        theme::section(ui, "With the game");
        let ls = self.info.lock().unwrap().as_ref().map(|i| i.lossless.clone());
        match ls {
            Some(Some(path)) => {
                let mut on = self.prefs.lossless;
                let help = format!("Your own app, for 3x and 4x frame generation where DLSS cannot. {}", path.display());
                theme::row(ui, "Also start Lossless Scaling", &help, |ui| {
                    if theme::toggle(ui, &mut on).changed() {
                        self.prefs.lossless = on;
                        self.save_prefs();
                    }
                });
            }
            Some(None) => {
                theme::row(ui, "Lossless Scaling", "Not installed (looked in your Steam libraries). Optional: 3x and 4x frame generation where DLSS cannot.", |_| {});
            }
            None => {
                theme::row(ui, "Lossless Scaling", "Looking in your Steam libraries…", |_| {});
            }
        }
    }

    fn play_status(&mut self, ui: &mut Ui) {
        let Some(t) = &self.play else {
            theme::row_with(ui, Some(State::Info), "Not running", "The first start of a new build translates the title's shaders first, a few minutes.", |_| {});
            return;
        };
        let lines = t.last_lines(400);
        let phase = runner::phase(&lines);
        let c = clock(t.started.elapsed().as_secs());
        let (state, title, detail) = match t.status() {
            Status::Running => match &phase {
                Phase::Starting => (State::Busy, format!("Starting  {c}"), String::new()),
                Phase::Translating => (State::Busy, format!("Translating shaders  {c}"), "A few minutes, once for each build of the layer.".to_owned()),
                Phase::Compiling => (State::Busy, format!("Compiling pipelines  {c}"), "The pipelines earlier runs drew with.".to_owned()),
                Phase::Running(_) => (State::Ok, format!("Running  {c}"), String::new()),
                Phase::Refused(why) => (State::Bad, "Refused".to_owned(), why.clone()),
            },
            Status::Exited(code) => {
                if t.stopped_by_user {
                    (State::Info, format!("Stopped after {c}"), String::new())
                } else if let Phase::Refused(why) = &phase {
                    (State::Bad, "Refused".to_owned(), why.clone())
                } else {
                    match code {
                        Some(0) => (State::Ok, format!("Ended normally after {c}"), String::new()),
                        Some(x) => (State::Bad, format!("Exited with code {x} after {c}"), format!("{:#010X}", x as u32)),
                        None => (State::Warn, format!("Ended after {c}"), String::new()),
                    }
                }
            }
            Status::Failed(e) => (State::Bad, "Could not start".to_owned(), e),
        };
        theme::row_with(ui, Some(state), &title, &detail, |_| {});
        ui.add_space(S1);
        theme::disclosure(ui, Id::new("play-out"), "Script output", |ui| {
            output_box(ui, &lines, 220.0, "play-out-scroll");
        });
    }

    fn readout(&mut self, ui: &mut Ui) {
        let Some(p) = self.tail.panel.clone() else {
            theme::wrapped(ui, txt("No numbers yet. They come from the F3 panel's lines in the run's log (Settings: F3 stats panel, panel numbers to the log).", T_SMALL, TEXT_3));
            return;
        };
        let fps_sub = match p.rendered {
            Some(r) => format!("{r:.1} rendered"),
            None => "frames a second".into(),
        };
        theme::stats(
            ui,
            &[
                ("FPS", format!("{:.1}", p.fps), fps_sub),
                ("Frame time", format!("{:.1} ms", p.frame_ms), "the layer's".into()),
                ("Draws", p.draws.to_string(), "a frame".into()),
                ("RAM", format!("{:.1} GB", p.ram_gb), "the layer's own".into()),
                ("VRAM", format!("{:.1} GB", p.vram_gb), format!("of {:.1} GB budget", p.vram_budget_gb)),
            ],
        );
        let live = self.busy_play();
        let name = self.tail.path.as_ref().and_then(|p| p.file_name()).map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let at = if p.at.is_empty() { String::new() } else { format!(" at {} UTC", p.at) };
        theme::wrapped(ui, txt(format!("{} {name}{at}", if live { "Live from" } else { "Last run, from" }), T_CAPTION, TEXT_3));
    }
}

/// At the start of a row of ghost buttons: their text lines up with the column's edge.
fn flush_left(ui: &mut Ui) {
    ui.add_space(-S3);
}

/// A box of output lines, the newest at the bottom.
fn output_box(ui: &mut Ui, lines: &[String], height: f32, id: &str) {
    theme::code_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let row = 16.0;
        egui::ScrollArea::both().id_salt(id).max_height(height).auto_shrink([false, true]).stick_to_bottom(true).show_rows(ui, row, lines.len(), |ui, range| {
            for l in &lines[range] {
                ui.add(egui::Label::new(egui::RichText::new(l).monospace().size(12.0).color(line_colour(l))).extend());
            }
        });
    });
}

fn line_colour(l: &str) -> Color32 {
    if l.contains(" ERROR") || l.starts_with("error") || l.contains("panicked") {
        BAD
    } else if l.contains(" WARN") && !l.contains("panel: ") || l.starts_with("warning") {
        WARN
    } else if l.contains("panel: FPS") {
        ACCENT_HI
    } else if l.starts_with("> ") {
        TEXT_3
    } else {
        TEXT_2
    }
}

// ---- Settings --------------------------------------------------------------------------

impl App {
    fn page_settings(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Settings", "Saved as you change them to victory-settings.txt, the file the in-game F1 menu uses too.");
        let mut changed = false;
        let mut prefs_changed = false;

        theme::section(ui, "Console and picture");
        theme::row(ui, "Console", "Series S renders 1280x720 inside, the lightest. Series X is foxhound's tested profile.", |ui| {
            changed |= theme::segmented(ui, &mut self.choices.console, &[(Console::SeriesS, "Series S"), (Console::SeriesX, "Series X")]);
        });
        ui.add_enabled_ui(self.choices.console == Console::SeriesX, |ui| {
            theme::row(ui, "Series X picture", "1440p is the tested one. 1080p to 1440p is lighter. 4K is the stock output.", |ui| {
                let before = self.choices.res;
                egui::ComboBox::from_id_salt("res").selected_text(self.choices.res.label()).width(200.0).show_ui(ui, |ui| {
                    for r in Res::ALL {
                        ui.selectable_value(&mut self.choices.res, r, r.label());
                    }
                });
                changed |= before != self.choices.res;
            });
        });

        theme::section_gap(ui);
        theme::section(ui, "DLSS and frame generation");
        if !self.checks.streamline_ok {
            theme::row_with(ui, Some(State::Warn), "Streamline is not set up", "Runs go without DLSS until NVIDIA's Streamline files are in place.", |ui| {
                if Btn::new("Set up").show(ui).clicked() {
                    self.page = Page::Setup;
                }
            });
        }
        theme::row(ui, "DLSS", "Super Resolution in place of the title's own upscaling. DLAA renders at full size for the best picture.", |ui| {
            let mut m = self.choices.dlss.clone();
            // Off, then from the lightest to the best picture.
            let order = std::iter::once(&settings::DLSS_MODES[0]).chain(settings::DLSS_MODES[1..].iter().rev());
            let opts: Vec<(String, &str)> = order.map(|m| (m.to_string(), settings::dlss_label(m))).collect();
            if theme::segmented(ui, &mut m, &opts) {
                self.choices.dlss = m;
                changed = true;
            }
        });
        ui.add_enabled_ui(self.choices.dlss != "off", |ui| {
            theme::row(ui, "Frame generation", "One generated frame for each rendered one. Needs an RTX 40 card or later. For 3x and 4x, see Lossless Scaling on Play.", |ui| {
                let mut on = self.choices.framegen >= 2;
                if theme::segmented(ui, &mut on, &[(false, "Off"), (true, "2x")]) {
                    self.choices.framegen = if on { 2 } else { 0 };
                    changed = true;
                }
            });
        });
        if self.choices.framegen_on() {
            if let Some(info) = self.info.lock().unwrap().as_ref() {
                if info.hags == Hags::Off {
                    ui.add_space(S1);
                    theme::note(ui, State::Warn, "Hardware-accelerated GPU scheduling is off. Frame generation needs it on (Setup).");
                }
            }
        }

        theme::section_gap(ui);
        theme::section(ui, "Frame rate");
        theme::row(ui, "Limit", "Kitty6 runs without one by default. 30 is the title's own.", |ui| {
            #[derive(Clone, PartialEq)]
            enum K {
                None,
                T30,
                S60,
                Custom,
            }
            let mut k = match self.choices.fps {
                Fps::None => K::None,
                Fps::Title30 => K::T30,
                Fps::Limit(60) => K::S60,
                Fps::Limit(_) => K::Custom,
            };
            if theme::segmented(ui, &mut k, &[(K::None, "None"), (K::T30, "30"), (K::S60, "60"), (K::Custom, "Custom")]) {
                self.choices.fps = match k {
                    K::None => Fps::None,
                    K::T30 => Fps::Title30,
                    K::S60 => Fps::Limit(60),
                    K::Custom => Fps::Limit(if self.custom_fps == 60 || self.custom_fps == 30 { 45 } else { self.custom_fps }),
                };
                if let Fps::Limit(n) = self.choices.fps {
                    if n != 60 {
                        self.custom_fps = n;
                    }
                }
                changed = true;
            }
            if matches!(self.choices.fps, Fps::Limit(n) if n != 60) {
                let r = ui.add_sized(vec2(84.0, theme::CONTROL_H), egui::DragValue::new(&mut self.custom_fps).range(10..=240).suffix(" fps"));
                if r.changed() {
                    self.choices.fps = Fps::Limit(self.custom_fps.max(10));
                    changed = true;
                }
            }
        });

        theme::section_gap(ui);
        theme::section(ui, "Build and measuring");
        let (d, r) = (self.checks.diag.is_some(), self.checks.release.is_some());
        theme::row(ui, "Layer build", "Diagnostics is what Kitty6 is measured with (F2 captures, timelines). Release is a little lighter.", |ui| {
            let mut b = self.prefs.build.clone();
            let dl = if d { "Diagnostics" } else { "Diagnostics (not built)" };
            let rl = if r { "Release" } else { "Release (not built)" };
            if theme::segmented(ui, &mut b, &[("diag".to_owned(), dl), ("release".to_owned(), rl)]) {
                self.prefs.build = b;
                prefs_changed = true;
            }
        });
        theme::row(ui, "F3 stats panel", "Shown from the start. F3 shows and hides it in game.", |ui| {
            changed |= theme::toggle(ui, &mut self.choices.panel).changed();
        });
        theme::row(ui, "Panel numbers to the log", "Each panel update is also logged, which is where the live numbers here come from.", |ui| {
            prefs_changed |= theme::toggle(ui, &mut self.prefs.panel_log).changed();
        });
        theme::row(
            ui,
            "Dev test preset",
            "The speed-ups being tested on the dev branch: changed-lines transfer (K6_DELTA, K6_LINE_PACK), the next submission prepared while one is sent (VICTORY_SUBMIT_SPLIT), and transfer numbers in the log (K6_XFER_STATS). May show picture glitches.",
            |ui| {
                changed |= theme::toggle(ui, &mut self.choices.dev_preset).changed();
            },
        );
        theme::row(ui, "Run probe", "One CSV row a second in %LOCALAPPDATA%\\victory\\probes. victory probe-report compares two runs.", |ui| {
            prefs_changed |= theme::toggle(ui, &mut self.prefs.probe).changed();
        });

        theme::section_gap(ui);
        theme::section(ui, "Renderer mods");
        if self.checks.mods.is_empty() {
            theme::row(ui, "No mods", "Kitty6's rule files go in mods\\*.k6mod.", |_| {});
        }
        for (name, about) in self.checks.mods.clone() {
            let mut on = !self.prefs.mods_off.contains(&name);
            theme::row(ui, &name, &about, |ui| {
                if theme::toggle(ui, &mut on).changed() {
                    if on {
                        self.prefs.mods_off.retain(|m| *m != name);
                    } else {
                        self.prefs.mods_off.push(name.clone());
                    }
                    prefs_changed = true;
                }
            });
        }

        theme::section_gap(ui);
        theme::section(ui, "Memory");
        theme::row(ui, "Trim the driver's shader cache", "K6_TRIM_DRIVER_CACHE_S. Every n seconds, drops the NVIDIA shader cache file's pages from the process (3.3 GB measured).", |ui| {
            let mut on = self.choices.trim_cache_s.is_some();
            if on {
                if ui.add_sized(vec2(72.0, theme::CONTROL_H), egui::DragValue::new(&mut self.trim_s).range(5..=600).suffix(" s")).changed() {
                    self.choices.trim_cache_s = Some(self.trim_s);
                    changed = true;
                }
                ui.add_space(S2);
            }
            if theme::toggle(ui, &mut on).changed() {
                self.choices.trim_cache_s = on.then_some(self.trim_s);
                changed = true;
            }
        });
        theme::row(ui, "Hard working set", "K6_HARD_WORKING_SET. Keeps the layer's memory resident, all RAM but 10 GB. For A/B runs.", |ui| {
            changed |= theme::toggle(ui, &mut self.choices.hard_working_set).changed();
        });

        theme::section_gap(ui);
        theme::section(ui, "Extra switches");
        theme::wrapped(ui, txt("Any VICTORY_ or K6_ switch, given to the run as NAME=value. An empty value takes a switch away.", T_SMALL, TEXT_3));
        ui.add_space(S2);
        changed |= self.extra_switches(ui);
        ui.add_space(S3);
        theme::wrapped(ui, txt("Other lines in victory-settings.txt (comments, names this launcher does not know) are kept as they are.", T_CAPTION, TEXT_3));
        ui.add_space(S2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = S2;
            flush_left(ui);
            if Btn::ghost("Open victory-settings.txt").icon(Icon::File).show(ui).clicked() {
                if !self.settings_path.exists() {
                    self.save_settings();
                }
                system::open(&self.settings_path);
            }
            if Btn::ghost("Reset to Kitty6's defaults").icon(Icon::Refresh).show(ui).clicked() {
                self.choices = Choices { mnk: self.choices.mnk, mouse_capture: self.choices.mouse_capture, ..Choices::default() };
                changed = true;
            }
        });

        if changed {
            self.save_settings();
        }
        if prefs_changed {
            self.save_prefs();
            self.checks = Checks::make(&self.repo, &self.prefs);
        }
    }

    /// The extra switches table. Returns true when it changed.
    fn extra_switches(&mut self, ui: &mut Ui) -> bool {
        let mut save = false;
        let w = ui.available_width();
        let name_w = (w * 0.42).clamp(140.0, 320.0);
        let btn_w = theme::CONTROL_H;
        let value_w = (w - name_w - btn_w - S2 * 3.0 - 10.0).max(80.0);
        let mut remove: Option<usize> = None;
        for (i, (k, v)) in self.extras.iter_mut().enumerate() {
            theme::hline(ui);
            ui.add_space(S1);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(name_w, theme::CONTROL_H), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(name_w);
                    theme::elided(ui, k, T_SMALL, TEXT, name_w).on_hover_text(k.as_str());
                });
                ui.label(txt("=", T_SMALL, TEXT_3));
                let r = ui.add_sized(vec2(value_w, 28.0), egui::TextEdit::singleline(v).font(egui::TextStyle::Monospace).vertical_align(Align::Center));
                if r.lost_focus() || (r.changed() && !r.has_focus()) {
                    save = true;
                }
                if Btn::ghost("").icon(Icon::Close).show(ui).on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            });
            ui.add_space(S1);
        }
        if let Some(i) = remove {
            self.extras.remove(i);
            save = true;
        }
        theme::hline(ui);
        ui.add_space(S2);
        ui.horizontal(|ui| {
            ui.add_sized(vec2(name_w, 28.0), egui::TextEdit::singleline(&mut self.new_switch.0).hint_text("VICTORY_NAME").font(egui::TextStyle::Monospace).vertical_align(Align::Center));
            ui.label(txt("=", T_SMALL, TEXT_3));
            ui.add_sized(vec2(value_w, 28.0), egui::TextEdit::singleline(&mut self.new_switch.1).hint_text("value").font(egui::TextStyle::Monospace).vertical_align(Align::Center));
            let name = self.new_switch.0.trim().to_ascii_uppercase();
            let ok = settings::is_switch(&name) && !name.starts_with("VICTORY_MENU_") && !settings::MANAGED.contains(&name.as_str());
            if Btn::new("").icon(Icon::Plus).enabled(ok).show(ui).on_hover_text("Add").clicked() {
                self.extras.retain(|(k, _)| *k != name);
                self.extras.push((name, self.new_switch.1.trim().to_owned()));
                self.new_switch = (String::new(), String::new());
                save = true;
            }
        });
        if !self.new_switch.0.is_empty() {
            let name = self.new_switch.0.trim().to_ascii_uppercase();
            ui.add_space(S1);
            if settings::MANAGED.contains(&name.as_str()) || name.starts_with("VICTORY_MENU_") {
                theme::note(ui, State::Warn, "That one has its own control on these pages.");
            } else if !settings::is_switch(&name) {
                theme::note(ui, State::Info, "A switch's name starts with VICTORY_ or K6_ (letters, digits, _).");
            }
        }
        save
    }
}

// ---- Controls --------------------------------------------------------------------------

/// The keyboard as drawn: (label, the names in the file that mean it, width in keys).
type Key3 = (&'static str, &'static str, f32);
const KB: [&[Key3]; 6] = [
    &[
        ("Esc", "ESC", 1.0),
        ("", "", 1.0),
        ("F1", "0X70", 1.0),
        ("F2", "0X71", 1.0),
        ("F3", "0X72", 1.0),
        ("F4", "0X73", 1.0),
        ("", "", 0.5),
        ("F5", "0X74", 1.0),
        ("F6", "0X75", 1.0),
        ("F7", "0X76", 1.0),
        ("F8", "0X77", 1.0),
        ("", "", 0.5),
        ("F9", "0X78", 1.0),
        ("F10", "0X79", 1.0),
        ("F11", "0X7A", 1.0),
        ("F12", "0X7B", 1.0),
    ],
    &[
        ("`", "0XC0", 1.0),
        ("1", "1", 1.0),
        ("2", "2", 1.0),
        ("3", "3", 1.0),
        ("4", "4", 1.0),
        ("5", "5", 1.0),
        ("6", "6", 1.0),
        ("7", "7", 1.0),
        ("8", "8", 1.0),
        ("9", "9", 1.0),
        ("0", "0", 1.0),
        ("-", "0XBD", 1.0),
        ("=", "0XBB", 1.0),
        ("Backspace", "BACKSPACE", 2.0),
    ],
    &[
        ("Tab", "TAB", 1.5),
        ("Q", "Q", 1.0),
        ("W", "W", 1.0),
        ("E", "E", 1.0),
        ("R", "R", 1.0),
        ("T", "T", 1.0),
        ("Y", "Y", 1.0),
        ("U", "U", 1.0),
        ("I", "I", 1.0),
        ("O", "O", 1.0),
        ("P", "P", 1.0),
        ("[", "0XDB", 1.0),
        ("]", "0XDD", 1.0),
        ("\\", "0XDC", 1.5),
    ],
    &[
        ("Caps", "", 1.75),
        ("A", "A", 1.0),
        ("S", "S", 1.0),
        ("D", "D", 1.0),
        ("F", "F", 1.0),
        ("G", "G", 1.0),
        ("H", "H", 1.0),
        ("J", "J", 1.0),
        ("K", "K", 1.0),
        ("L", "L", 1.0),
        (";", "0XBA", 1.0),
        ("'", "0XDE", 1.0),
        ("Enter", "ENTER", 2.25),
    ],
    &[
        ("Shift", "SHIFT 0XA0", 2.25),
        ("Z", "Z", 1.0),
        ("X", "X", 1.0),
        ("C", "C", 1.0),
        ("V", "V", 1.0),
        ("B", "B", 1.0),
        ("N", "N", 1.0),
        ("M", "M", 1.0),
        (",", "0XBC", 1.0),
        (".", "0XBE", 1.0),
        ("/", "0XBF", 1.0),
        ("Shift", "SHIFT 0XA1", 2.75),
    ],
    &[
        ("Ctrl", "CTRL 0XA2", 1.5),
        ("Win", "", 1.25),
        ("Alt", "ALT 0XA4", 1.25),
        ("Space", "SPACE", 6.25),
        ("Alt", "ALT 0XA5", 1.25),
        ("Win", "", 1.25),
        ("Ctrl", "CTRL 0XA3", 2.25),
    ],
];

/// A key's name in the file, in the form the drawing uses ("0x57" is "W").
fn norm_key(k: &str) -> String {
    let u = k.trim().to_ascii_uppercase();
    if let Some(h) = u.strip_prefix("0X") {
        if let Ok(vk) = u8::from_str_radix(h, 16) {
            return match vk {
                b'A'..=b'Z' | b'0'..=b'9' => (vk as char).to_string(),
                8 => "BACKSPACE".into(),
                9 => "TAB".into(),
                13 => "ENTER".into(),
                16 => "SHIFT".into(),
                17 => "CTRL".into(),
                18 => "ALT".into(),
                27 => "ESC".into(),
                32 => "SPACE".into(),
                37 => "LEFT".into(),
                38 => "UP".into(),
                39 => "RIGHT".into(),
                40 => "DOWN".into(),
                _ => format!("0X{vk:02X}"),
            };
        }
    }
    u
}

fn short_action(a: &str) -> &str {
    match a {
        "MoveUp" => "FWD",
        "MoveDown" => "BACK",
        "MoveLeft" => "LEFT",
        "MoveRight" => "RIGHT",
        "DpadUp" => "D-UP",
        "DpadDown" => "D-DN",
        "DpadLeft" => "D-LT",
        "DpadRight" => "D-RT",
        "Menu" => "MENU",
        "View" => "VIEW",
        other => other,
    }
}

/// The keyboard drawing's width in key units (main block, a gap, the arrows).
const KB_UNITS: f32 = 15.0 + 0.5 + 3.0;

impl App {
    /// What is bound to a key of the drawing (its names separated by spaces).
    fn bound(&self, names: &str) -> Vec<&'static str> {
        if names.is_empty() {
            return Vec::new();
        }
        let want: Vec<&str> = names.split(' ').collect();
        bindings::ROWS.iter().filter(|(a, _, _)| self.bindings.keys(a).iter().any(|k| want.contains(&norm_key(k).as_str()))).map(|(a, _, _)| *a).collect()
    }

    fn draw_keyboard(&self, ui: &mut Ui, width: f32) {
        let u = (width / KB_UNITS).min(44.0);
        let h = u * 0.88;
        let gap = (u * 0.09).clamp(2.0, 4.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(u * KB_UNITS, h * 6.0 + 8.0), Sense::hover());
        let p = ui.painter_at(rect);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let mut tip: Option<String> = None;
        let draw = |label: &str, names: &str, r: Rect, tip: &mut Option<String>| {
            let r = r.shrink(gap / 2.0);
            let acts = self.bound(names);
            let lit = !acts.is_empty();
            let hover = pointer.is_some_and(|q| r.contains(q));
            let fill = if lit { theme::with_alpha(ACCENT, if hover { 52 } else { 32 }) } else if hover { RAISED } else { RAISED_LO };
            let stroke = if lit { theme::st(1.0, theme::with_alpha(ACCENT, 190)) } else { theme::st(1.0, LINE) };
            p.rect(r, CornerRadius::same(4), fill, stroke, StrokeKind::Inside);
            let fs = if label.len() > 3 { (u * 0.24).clamp(8.0, 11.0) } else { (u * 0.3).clamp(9.0, 13.0) };
            if lit {
                p.text(r.center() - vec2(0.0, h * 0.14), Align2::CENTER_CENTER, label, theme::semibold(fs), TEXT);
                p.text(r.center() + vec2(0.0, h * 0.2), Align2::CENTER_CENTER, short_action(acts[0]), theme::semibold((u * 0.2).clamp(7.0, 9.5)), ACCENT_HI);
            } else {
                p.text(r.center(), Align2::CENTER_CENTER, label, theme::regular(fs), if names.is_empty() { TEXT_3 } else { TEXT_2 });
            }
            if hover && !label.is_empty() {
                *tip = Some(if lit {
                    acts.iter()
                        .map(|a| {
                            let (_, pad, game) = bindings::ROWS.iter().find(|(n, _, _)| n == a).unwrap();
                            if game.is_empty() { format!("{label}: {pad}") } else { format!("{label}: {pad} ({game})") }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    format!("{label}: not bound")
                });
            }
        };
        for (row, keys) in KB.iter().enumerate() {
            let mut x = rect.left();
            let y = rect.top() + row as f32 * h + if row > 0 { 8.0 } else { 0.0 };
            for (label, names, w) in keys.iter() {
                let r = Rect::from_min_size(pos2(x, y), vec2(u * w, h));
                if !label.is_empty() || !names.is_empty() {
                    draw(label, names, r, &mut tip);
                }
                x += u * w;
            }
        }
        // The arrows, to the right of the bottom rows.
        let ax = rect.left() + u * 15.5;
        let y4 = rect.top() + 4.0 * h + 8.0;
        let y5 = rect.top() + 5.0 * h + 8.0;
        draw("Up", "UP", Rect::from_min_size(pos2(ax + u, y4), vec2(u, h)), &mut tip);
        draw("Left", "LEFT", Rect::from_min_size(pos2(ax, y5), vec2(u, h)), &mut tip);
        draw("Down", "DOWN", Rect::from_min_size(pos2(ax + u, y5), vec2(u, h)), &mut tip);
        draw("Right", "RIGHT", Rect::from_min_size(pos2(ax + 2.0 * u, y5), vec2(u, h)), &mut tip);
        if let Some(t) = tip {
            resp.on_hover_text_at_pointer(t);
        }
    }

    fn draw_mouse(&self, ui: &mut Ui, height: f32) {
        let hgt = height.clamp(120.0, 170.0);
        let wid = hgt * 0.62;
        let (rect, _) = ui.allocate_exact_size(vec2(wid + 12.0, hgt), Sense::hover());
        let p = ui.painter_at(rect.expand(2.0));
        let body = Rect::from_center_size(rect.center() + vec2(4.0, 0.0), vec2(wid - 4.0, hgt - 4.0));
        let round = (body.width() / 2.0).min(60.0) as u8;
        let lit = |name: &str| self.bound(name);
        p.rect(body, CornerRadius::same(round), RAISED_LO, theme::st(1.0, LINE), StrokeKind::Inside);
        let split_y = body.top() + body.height() * 0.42;
        let left = Rect::from_min_max(body.min, pos2(body.center().x, split_y));
        let right = Rect::from_min_max(pos2(body.center().x, body.top()), pos2(body.right(), split_y));
        for (r, name, cr) in [
            (left, "MOUSE1", CornerRadius { nw: round, ne: 0, sw: 0, se: 0 }),
            (right, "MOUSE2", CornerRadius { nw: 0, ne: round, sw: 0, se: 0 }),
        ] {
            let acts = lit(name);
            let r = r.shrink(2.0);
            if !acts.is_empty() {
                p.rect(r, cr, theme::with_alpha(ACCENT, 32), theme::st(1.0, theme::with_alpha(ACCENT, 190)), StrokeKind::Inside);
            }
            if let Some(a) = acts.first() {
                p.text(r.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, short_action(a), theme::semibold(10.0), ACCENT_HI);
            }
        }
        let wheel = Rect::from_center_size(pos2(body.center().x, body.top() + body.height() * 0.2), vec2(10.0, 22.0));
        let m3 = lit("MOUSE3");
        p.rect(wheel, CornerRadius::same(5), if m3.is_empty() { RAISED } else { theme::with_alpha(ACCENT, 60) }, theme::st(1.0, if m3.is_empty() { EDGE } else { ACCENT }), StrokeKind::Inside);
        p.line_segment([pos2(body.left(), split_y), pos2(body.right(), split_y)], theme::st(1.0, LINE));
        p.line_segment([pos2(body.center().x, body.top()), pos2(body.center().x, wheel.top())], theme::st(1.0, LINE));
        p.line_segment([pos2(body.center().x, wheel.bottom()), pos2(body.center().x, split_y)], theme::st(1.0, LINE));
        for (i, name) in ["MOUSE5", "MOUSE4"].iter().enumerate() {
            let r = Rect::from_min_size(pos2(body.left() - 5.0, split_y + 12.0 + i as f32 * 24.0), vec2(6.0, 18.0));
            let on = !lit(name).is_empty();
            p.rect(r, CornerRadius::same(2), if on { ACCENT } else { RAISED }, theme::st(1.0, if on { ACCENT } else { EDGE }), StrokeKind::Inside);
        }
    }

    fn page_controls(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Controls", "Mouse and keyboard in place of a pad. A pad works either way.");
        let mut changed = false;
        theme::section(ui, "Mouse and keyboard");
        theme::row(ui, "Mouse and keyboard", "Keys and buttons act as a pad's (VICTORY_MNK). Takes effect at the next start.", |ui| {
            changed |= theme::toggle(ui, &mut self.choices.mnk).changed();
        });
        theme::row(ui, "Capture the mouse", "Holds the cursor in the game's window while it has the focus (VICTORY_MOUSE_CAPTURE).", |ui| {
            changed |= theme::toggle(ui, &mut self.choices.mouse_capture).changed();
        });
        theme::row(ui, "Mouse sensitivity", "How far the camera turns for each pixel the mouse moves.", |ui| {
            let mut s = self.bindings.sensitivity();
            let r = ui.add(egui::Slider::new(&mut s, 0.015..=1.5).logarithmic(true).fixed_decimals(3));
            if r.changed() {
                self.bindings.set_sensitivity(s);
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                self.save_bindings();
            }
        });
        if changed {
            self.save_settings();
        }

        theme::section_gap(ui);
        theme::section(ui, "Layout");
        theme::wrapped(ui, txt("Bound keys are lit. Point at one to see what it does. In game, F1 opens the settings menu.", T_SMALL, TEXT_3));
        ui.add_space(S3);
        let w = ui.available_width();
        let mouse_w = 120.0;
        if w >= 620.0 {
            ui.horizontal_top(|ui| {
                let kb_w = w - mouse_w - S5;
                self.draw_keyboard(ui, kb_w);
                ui.add_space(S5 - ui.spacing().item_spacing.x);
                let kh = (kb_w / KB_UNITS).min(44.0) * 0.88 * 6.0 + 8.0;
                self.draw_mouse(ui, kh);
            });
        } else {
            self.draw_keyboard(ui, w);
            ui.add_space(S3);
            self.draw_mouse(ui, 140.0);
        }

        theme::section_gap(ui);
        theme::section(ui, "Bindings");
        theme::wrapped(ui, txt("Change replaces a binding with the next key or button you press; Add adds one. Esc cancels. Click a key to take it away.", T_SMALL, TEXT_3));
        ui.add_space(S2);
        let groups: [(&str, std::ops::Range<usize>); 3] = [("Movement", 0..4), ("Buttons", 4..16), ("D-pad", 16..20)];
        for (g, range) in groups {
            ui.add_space(S3);
            ui.label(strong(g, T_CAPTION, TEXT_3));
            ui.add_space(S1);
            for (name, pad, game) in &bindings::ROWS[range] {
                self.binding_row(ui, name, pad, game);
            }
        }
        ui.add_space(S4);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = S2;
            if Btn::new("Reset all to defaults").icon(Icon::Refresh).show(ui).clicked() {
                let s = self.bindings.sensitivity();
                self.bindings = Bindings::defaults();
                self.bindings.set_sensitivity(s);
                self.save_bindings();
                self.toast("Bindings reset to the defaults.", State::Ok);
            }
            if Btn::ghost("Open the file").icon(Icon::File).show(ui).on_hover_text(self.bindings_path.display().to_string()).clicked() {
                if !self.bindings_path.exists() {
                    self.save_bindings();
                }
                system::open(&self.bindings_path);
            }
        });
    }

    fn binding_row(&mut self, ui: &mut Ui, name: &'static str, pad: &str, game: &str) {
        let keys = self.bindings.keys(name);
        theme::hline(ui);
        ui.add_space(6.0);
        let w = ui.available_width();
        let narrow = w < 640.0;
        let name_w = if narrow { w * 0.5 } else { (w * 0.3).clamp(180.0, 260.0) };
        let buttons_w = 190.0;
        let mut remove: Option<String> = None;
        let mut chips = |app: &mut App, ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if keys.is_empty() {
                    ui.add_sized(vec2(0.0, 24.0), egui::Label::new(txt("not bound", T_SMALL, TEXT_3)));
                }
                for k in &keys {
                    if theme::key_chip(ui, &bindings::pretty(k)).on_hover_text("Click to take this key away").clicked() {
                        remove = Some(k.clone());
                    }
                }
            });
            let _ = app;
        };
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(name_w, theme::CONTROL_H), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(name_w);
                ui.label(txt(pad, T_BODY, TEXT));
                if !game.is_empty() {
                    ui.label(txt(game, T_SMALL, TEXT_3));
                }
            });
            if !narrow {
                let cw = (w - name_w - buttons_w - S3 * 2.0).max(60.0);
                ui.allocate_ui_with_layout(vec2(cw, theme::CONTROL_H), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(cw);
                    chips(self, ui);
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // Quiet until pointed at: twenty rows of framed buttons would drown the keys.
                let w = &mut ui.visuals_mut().widgets.inactive;
                w.bg_fill = Color32::TRANSPARENT;
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_stroke = theme::st(0.0, Color32::TRANSPARENT);
                w.fg_stroke = theme::st(1.0, TEXT_2);
                egui::ComboBox::from_id_salt(("pick", name)).selected_text("Pick").width(64.0).show_ui(ui, |ui| {
                    for k in bindings::PICKABLE {
                        if ui.selectable_label(false, bindings::pretty(k)).clicked() {
                            self.bind(name, k, true);
                        }
                    }
                });
                if Btn::ghost("Add").show(ui).clicked() {
                    self.listen = Some(Listen { action: name, add: true, opened: self.frame, mods: Default::default(), cancel_rect: Rect::NOTHING });
                }
                if Btn::ghost("Change").show(ui).clicked() {
                    self.listen = Some(Listen { action: name, add: false, opened: self.frame, mods: Default::default(), cancel_rect: Rect::NOTHING });
                }
            });
        });
        if narrow {
            ui.add_space(S1);
            chips(self, ui);
        }
        ui.add_space(6.0);
        if let Some(k) = remove {
            let left: Vec<String> = keys.iter().filter(|x| **x != k).cloned().collect();
            self.bindings.set_keys(name, &left);
            self.save_bindings();
        }
    }

    fn listen_modal(&mut self, ctx: &egui::Context) {
        let Some(l) = &self.listen else { return };
        let (pad, add) = (bindings::ROWS.iter().find(|(n, _, _)| *n == l.action).map_or("", |r| r.1), l.add);
        let mut cancel = false;
        let mut cancel_rect = Rect::NOTHING;
        egui::Modal::new(Id::new("listen"))
            .backdrop_color(theme::with_alpha(Color32::BLACK, 150))
            .frame(egui::Frame::new().fill(RAISED_LO).stroke(theme::st(1.0, EDGE)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(320.0);
                ui.vertical_centered(|ui| {
                    ui.label(txt(if add { "Add a key" } else { "Change the key" }, T_SMALL, TEXT_3));
                    ui.label(strong(pad, theme::T_TITLE, TEXT));
                    ui.add_space(S4);
                    theme::status_mark(ui, State::Busy, 24.0);
                    ui.add_space(S4);
                    ui.label(txt("Press a key or click a mouse button.", T_BODY, TEXT));
                    ui.label(txt("Shift, Ctrl and Alt work too. Esc cancels.", T_SMALL, TEXT_3));
                    ui.add_space(S4);
                    let r = Btn::new("Cancel").show(ui);
                    cancel_rect = r.rect;
                    cancel = r.clicked();
                });
            });
        if let Some(l) = &mut self.listen {
            l.cancel_rect = cancel_rect;
        }
        if cancel {
            self.listen = None;
        }
    }
}

// ---- Setup -----------------------------------------------------------------------------

impl App {
    fn page_setup(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Setup", "Kitty6 runs your own copy of the title. Nothing is downloaded unless you press a button.");
        let info = self.info.lock().unwrap().clone();

        theme::section(ui, "Game and layer");
        let (state, detail) = match &self.checks.game {
            Game::Found(p) => (State::Ok, p.display().to_string()),
            Game::Several(v) => (State::Warn, format!("{} game*.exe beside the repository. Pick one.", v.len())),
            Game::Missing => (State::Bad, "Not found beside the repository (game*.exe in the folder above it). Pick the folder with your copy.".into()),
        };
        let several = if let Game::Several(v) = &self.checks.game { v.clone() } else { Vec::new() };
        let mut pick_folder = false;
        let mut pick_file = false;
        theme::row_with(ui, Some(state), "The title's executable", &detail, |ui| {
            pick_folder = Btn::new("Pick folder…").icon(Icon::Folder).show(ui).clicked();
            pick_file = Btn::new("Pick file…").icon(Icon::File).show(ui).clicked();
        });
        if pick_folder {
            if let Some(dir) = rfd::FileDialog::new().set_title("The folder that holds your copy of the title").pick_folder() {
                match system::game_in(&dir) {
                    Some(exe) => {
                        self.prefs.game_exe = exe.display().to_string();
                        self.save_prefs();
                        self.toast(format!("Found {}", exe.file_name().unwrap_or_default().to_string_lossy()), State::Ok);
                    }
                    None => self.toast("No single executable in that folder. Pick the .exe itself with Pick file.", State::Warn),
                }
                self.checks = Checks::make(&self.repo, &self.prefs);
            }
        }
        if pick_file {
            if let Some(f) = rfd::FileDialog::new().add_filter("Programs", &["exe"]).set_title("The title's executable").pick_file() {
                self.prefs.game_exe = f.display().to_string();
                self.save_prefs();
                self.checks = Checks::make(&self.repo, &self.prefs);
            }
        }
        for p in several {
            ui.horizontal(|ui| {
                ui.add_space(16.0 + S3);
                if theme::link(ui, &p.display().to_string()).clicked() {
                    self.prefs.game_exe = p.display().to_string();
                    self.save_prefs();
                    self.checks = Checks::make(&self.repo, &self.prefs);
                }
            });
            ui.add_space(S1);
        }

        let cargo = info.as_ref().and_then(|i| i.cargo.clone());
        let built = |b: &Option<(PathBuf, SystemTime)>| b.as_ref().map(|(_, t)| system::ago(*t));
        let detail = format!(
            "Diagnostics {}. Release {}.{}",
            built(&self.checks.diag).map_or("not built".into(), |a| format!("built {a}")),
            built(&self.checks.release).map_or("not built".into(), |a| format!("built {a}")),
            match (&cargo, &info) {
                (Some(v), _) => format!(" {v}."),
                (None, Some(_)) => " No cargo: install Rust (README, Build it yourself) to build here.".into(),
                (None, None) => String::new(),
            }
        );
        let state = if self.checks.build_ok(&self.prefs.build) {
            State::Ok
        } else if self.checks.diag.is_some() || self.checks.release.is_some() {
            State::Warn
        } else {
            State::Bad
        };
        let busy = self.busy_work() || self.busy_play();
        let can_build = cargo.is_some() && !busy;
        let mut build: Option<&str> = None;
        theme::row_with(ui, Some(state), "victory.exe, the layer", &detail, |ui| {
            if Btn::new("Build release").icon(Icon::Hammer).enabled(can_build).show(ui).on_hover_text("cargo build --release --locked -p victory").clicked() {
                build = Some("release");
            }
            if Btn::new("Build diagnostics").icon(Icon::Hammer).enabled(can_build).show(ui).on_hover_text("cargo build --locked --profile diag -p victory --features diagnostics").clicked() {
                build = Some("diag");
            }
        });
        if let Some(b) = build {
            self.start_build(b);
        }
        if let Some((WorkKind::Build(b), t)) = &self.work {
            let lines = t.last_lines(600);
            let status = match t.status() {
                Status::Running => format!("Building {b}, {} s (10 to 15 minutes the first time)", t.started.elapsed().as_secs()),
                Status::Exited(Some(0)) => format!("The {b} build is done."),
                Status::Exited(c) => format!("The build failed (code {}). See the output.", c.unwrap_or(-1)),
                Status::Failed(e) => e,
            };
            ui.add_space(S1);
            if t.running() {
                theme::progress(ui, None, &status);
            } else {
                theme::wrapped(ui, txt(status, T_SMALL, TEXT_2));
            }
            ui.add_space(S2);
            output_box(ui, &lines, 180.0, "build-out");
            ui.add_space(S2);
        }

        theme::section_gap(ui);
        theme::section(ui, "DLSS and frame generation");
        let dir = self.checks.streamline.clone();
        let ok = self.checks.streamline_ok;
        let detail = if ok { dir.display().to_string() } else { format!("Not in {}. Without it, runs go without DLSS and frame generation.", dir.display()) };
        let downloading = self.download.as_ref().is_some_and(Download::busy);
        let mut choose = false;
        let mut start_dl = false;
        theme::row_with(ui, Some(if ok { State::Ok } else { State::Warn }), "NVIDIA Streamline", &detail, |ui| {
            choose = Btn::new("Choose folder…").icon(Icon::Folder).show(ui).on_hover_text("The folder that holds sl.interposer.dll (the SDK's bin\\x64).").clicked();
            if !ok && !downloading {
                start_dl = Btn::primary("Download, 263 MB").icon(Icon::Download).show(ui).on_hover_text(system::STREAMLINE_URL).clicked();
            }
        });
        if choose {
            if let Some(d) = rfd::FileDialog::new().set_title("Streamline's bin\\x64 folder").pick_folder() {
                let d = if system::has_streamline(&d) { d } else { d.join("bin").join("x64") };
                if system::has_streamline(&d) {
                    self.prefs.streamline_dir = d.display().to_string();
                    self.save_prefs();
                    self.checks = Checks::make(&self.repo, &self.prefs);
                } else {
                    self.toast("No sl.interposer.dll there, nor in its bin\\x64.", State::Warn);
                }
            }
        }
        if start_dl && self.shot.is_none() {
            let bin = system::streamline_dir(&self.prefs.streamline_dir);
            self.download = Some(Download::start(bin));
        }
        if !ok && self.download.is_none() {
            ui.add_space(S1);
            theme::wrapped(
                ui,
                txt(
                    format!(
                        "NVIDIA's own files under NVIDIA's licences: github.com/NVIDIA-RTX/Streamline, release {}, unpacked to {}.",
                        system::STREAMLINE_TAG,
                        system::STREAMLINE_DEFAULT.trim_end_matches(r"\bin\x64")
                    ),
                    T_CAPTION,
                    TEXT_3,
                ),
            );
        }
        let mut clear = false;
        if let Some(d) = &self.download {
            ui.add_space(S2);
            match d.stage() {
                Stage::Asking => theme::progress(ui, None, "Asking GitHub for the archive…"),
                Stage::Downloading { got, total } => {
                    theme::progress(ui, Some(got as f32 / total.max(1) as f32), &format!("Downloading {:.0} of {:.0} MB", got as f64 / 1048576.0, total as f64 / 1048576.0));
                }
                Stage::Unpacking => theme::progress(ui, None, "Unpacking…"),
                Stage::Done(p) => theme::note(ui, State::Ok, &format!("Streamline is in {}.", p.display())),
                Stage::Failed(e) => theme::note(ui, State::Bad, &format!("The download did not work: {e}")),
                Stage::Cancelled => theme::note(ui, State::Info, "Cancelled."),
            }
            ui.add_space(S2);
            if d.busy() {
                if Btn::new("Cancel").show(ui).clicked() {
                    d.cancel();
                }
            } else if theme::link(ui, "Hide").clicked() {
                clear = true;
            }
        }
        if clear {
            self.download = None;
        }

        theme::section_gap(ui);
        theme::section(ui, "This PC");
        match &info {
            None => theme::row_with(ui, Some(State::Busy), "Looking at the graphics card and memory…", "", |_| {}),
            Some(i) => {
                let gpu = i.gpus.iter().find(|g| g.name.contains("NVIDIA")).or(i.gpus.first());
                let (state, title, detail) = match gpu {
                    Some(g) => (
                        if g.name.contains("NVIDIA") { State::Ok } else { State::Warn },
                        g.name.clone(),
                        format!(
                            "Driver {}. {}{}",
                            if g.driver.is_empty() { "?" } else { &g.driver },
                            if g.vram_mb > 0 { format!("{:.1} GB of video memory", g.vram_mb as f64 / 1024.0) } else { "Video memory unknown".into() },
                            if g.name.contains("NVIDIA") { "." } else { ". Kitty6 is tuned for NVIDIA RTX cards (DLSS)." }
                        ),
                    ),
                    None => (State::Warn, "Graphics card".into(), "Could not ask Windows about it.".into()),
                };
                theme::row_with(ui, Some(state), &title, &detail, |_| {});
                let (total, free) = i.ram;
                let ram_state = if total >= 30 << 30 { State::Ok } else { State::Warn };
                let ram_detail = format!(
                    "{} in all, {} free now.{}",
                    system::gb(total),
                    system::gb(free),
                    if total < 30 << 30 { " The layer holds about 24 GB; Kitty6 is tuned for 32 GB." } else { "" }
                );
                theme::row_with(ui, Some(ram_state), "Memory", &ram_detail, |_| {});
                let (ps, pd) = match &i.page {
                    PageFile::SystemManaged => (State::Ok, "On, sized by Windows.".to_owned()),
                    PageFile::Sized(v) => (State::Ok, format!("On: {}.", v.join(", "))),
                    PageFile::Off => (State::Bad, "Off. Turn it on: a run commits about 28 GB, more than most PCs have.".into()),
                    PageFile::Unknown => (State::Info, "Could not read the setting.".into()),
                };
                theme::row_with(ui, Some(ps), "Page file", &pd, |ui| {
                    if Btn::new("Windows settings").icon(Icon::External).show(ui).on_hover_text("System Properties, Advanced (Windows' own dialog)").clicked() {
                        let _ = std::process::Command::new("SystemPropertiesAdvanced.exe").spawn();
                    }
                });
                let (hs, hd) = match i.hags {
                    Hags::On => (State::Ok, "On. DLSS frame generation needs it."),
                    Hags::Off => (State::Warn, "Off. DLSS frame generation needs it on; Windows restarts to change it."),
                    Hags::Default => (State::Info, "Not set: Windows' default for this card and driver."),
                };
                theme::row_with(ui, Some(hs), "Hardware-accelerated GPU scheduling", hd, |ui| {
                    if Btn::new("Windows settings").icon(Icon::External).show(ui).on_hover_text("Settings, Display, Graphics").clicked() {
                        system::open_url("ms-settings:display-advancedgraphics");
                    }
                });
                match &i.lossless {
                    Some(p) => theme::row_with(ui, Some(State::Ok), "Lossless Scaling (optional)", &p.display().to_string(), |_| {}),
                    None => theme::row_with(ui, Some(State::Info), "Lossless Scaling (optional)", "Not installed. Your own app, for 3x or 4x frame generation where DLSS cannot.", |_| {}),
                }
            }
        }
        ui.add_space(S1);
        let again = ui.horizontal(|ui| {
            flush_left(ui);
            Btn::ghost("Check again").icon(Icon::Refresh).show(ui).clicked()
        });
        if again.inner {
            *self.info.lock().unwrap() = None;
            gather_in_background(&self.info);
        }

        theme::section_gap(ui);
        theme::section(ui, "Shaders");
        let detail = match self.checks.prepared {
            Some(t) => format!("Prepared {} for the {} build. Play prepares again when a setting needs it.", system::ago(t), self.prefs.build),
            None => format!("Not prepared yet for the {} build. Play does it when needed (a few minutes, once per build); doing it here means the first Play starts at once.", self.prefs.build),
        };
        let can = !self.busy_work() && !self.busy_play() && matches!(self.checks.game, Game::Found(_)) && self.checks.build_ok(&self.prefs.build);
        let mut prepare = false;
        theme::row_with(ui, Some(if self.checks.prepared.is_some() { State::Ok } else { State::Info }), "Shader prepare", &detail, |ui| {
            prepare = Btn::new("Prepare now").enabled(can).show(ui).clicked();
        });
        if prepare {
            self.start_prepare();
        }
        let mut stop = false;
        if let Some((WorkKind::Prepare, t)) = &self.work {
            let lines = t.last_lines(400);
            let ph = runner::phase(&lines);
            let c = clock(t.started.elapsed().as_secs());
            let text = match (t.status(), &ph) {
                (Status::Running, Phase::Translating) => format!("Translating the title's shaders, {c} (a few minutes, once per build)"),
                (Status::Running, Phase::Compiling) => format!("Compiling the pipelines earlier runs drew with, {c}"),
                (Status::Running, _) => format!("Starting, {c}"),
                (_, Phase::Refused(why)) => why.clone(),
                (Status::Exited(Some(0)), _) => "Prepared. The next Play starts without waiting.".into(),
                (Status::Exited(c), _) => format!("The prepare ended with code {}.", c.unwrap_or(-1)),
                (Status::Failed(e), _) => e,
            };
            ui.add_space(S1);
            if t.running() {
                theme::progress(ui, None, &text);
                ui.add_space(S2);
                stop = Btn::new("Stop the prepare").icon(Icon::Stop).show(ui).clicked();
            } else {
                theme::wrapped(ui, txt(text, T_SMALL, TEXT_2));
            }
            ui.add_space(S2);
            output_box(ui, &lines, 160.0, "prep-out");
        }
        if stop {
            if let Some((_, t)) = &mut self.work {
                t.stop();
            }
        }

        if !self.prefs.setup_done {
            theme::section_gap(ui);
            theme::hline(ui);
            ui.add_space(S4);
            ui.horizontal_wrapped(|ui| {
                if Btn::primary("Done, go to Play").show(ui).clicked() && self.shot.is_none() {
                    self.prefs.setup_done = true;
                    self.save_prefs();
                    self.page = Page::Play;
                }
                ui.add_space(S2);
                ui.label(txt("This list stays here for later.", T_SMALL, TEXT_3));
            });
        }
    }
}

// ---- Logs ------------------------------------------------------------------------------

impl App {
    fn page_logs(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Logs", "The run's log as it is written, colour codes taken out.");
        theme::section(ui, "Live numbers");
        theme::hline(ui);
        ui.add_space(S3);
        self.readout(ui);
        ui.add_space(S5);

        // The log's name, the filter and Follow; the folders under it.
        let name = self.tail.path.as_ref().and_then(|p| p.file_name()).map_or("No log yet".into(), |n| n.to_string_lossy().into_owned());
        let w = ui.available_width();
        ui.horizontal(|ui| {
            let right_w = 200.0 + 100.0;
            let lw = (w - right_w - S3).max(120.0);
            ui.allocate_ui_with_layout(vec2(lw, theme::CONTROL_H), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(lw);
                let size = if self.tail.size > 0 { format!("  {:.1} MB", self.tail.size as f64 / 1048576.0) } else { String::new() };
                let nw = lw - 80.0;
                theme::elided(ui, &name, T_BODY, TEXT, nw);
                ui.label(txt(size, T_CAPTION, TEXT_3));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::toggle(ui, &mut self.follow);
                ui.label(txt("Follow", T_SMALL, TEXT_2));
                ui.add_space(S3);
                let fw = (ui.available_width()).clamp(80.0, 200.0);
                ui.add_sized(vec2(fw, 28.0), egui::TextEdit::singleline(&mut self.filter).hint_text("Filter").vertical_align(Align::Center));
            });
        });
        ui.add_space(S2);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(S1, S1);
            flush_left(ui);
            let lv = system::local_victory();
            for (label, dir) in [("Logs folder", "logs"), ("Probes", "probes"), ("Captures", "captures")] {
                if Btn::ghost(label).icon(Icon::Folder).show(ui).clicked() {
                    let p = lv.join(dir);
                    let _ = std::fs::create_dir_all(&p);
                    system::open(&p);
                }
            }
            if let Some(p) = self.tail.path.clone() {
                if Btn::ghost("Open this log").icon(Icon::External).show(ui).clicked() {
                    system::open(&p);
                }
                if Btn::ghost("Copy").icon(Icon::Copy).show(ui).on_hover_text("The lines shown, to the clipboard").clicked() {
                    ui.ctx().copy_text(self.tail.lines.join("\r\n"));
                    self.toast("Copied.", State::Ok);
                }
            }
        });
        ui.add_space(S2);
        let f = self.filter.to_ascii_lowercase();
        let lines: Vec<&String> = if f.is_empty() { self.tail.lines.iter().collect() } else { self.tail.lines.iter().filter(|l| l.to_ascii_lowercase().contains(&f)).collect() };
        let empty = self.tail.lines.is_empty();
        let h = (ui.available_height() - 18.0 - if empty { 24.0 } else { 0.0 }).max(120.0);
        theme::code_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row = 16.0;
            egui::ScrollArea::both().id_salt("log").max_height(h).min_scrolled_height(h).auto_shrink([false, false]).stick_to_bottom(self.follow).show_rows(ui, row, lines.len(), |ui, range| {
                for l in &lines[range] {
                    ui.add(egui::Label::new(egui::RichText::new(l.as_str()).monospace().size(12.0).color(line_colour(l))).extend());
                }
            });
        });
        if empty {
            ui.add_space(S1);
            theme::wrapped(ui, txt("Each run writes a log to %LOCALAPPDATA%\\victory\\logs (foxhound-<date>-<time>.log).", T_CAPTION, TEXT_3));
        }
    }
}
