//! The window: a header, a sidebar (Play, Settings, Controls, Setup, Logs)
//! and the page picked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, PointerButton, Rect, RichText, Sense,
    Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::args;
use crate::bindings::{self, Bindings};
use crate::download::{Download, Stage};
use crate::logs::Tail;
use crate::runner::{self, Phase, Status, Task};
use crate::settings::{self, Choices, Console, Fps, Prefs, Res, SettingsFile};
use crate::system::{self, Game, Gpu, Hags, PageFile};
use crate::theme::{self, ACCENT, BAD, CARD, DIM, FAINT, FIELD, LINE, OK, SIDE, State, TEXT, WARN};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Play,
    Settings,
    Controls,
    Setup,
    Logs,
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
    show_command: bool,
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

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, repo: PathBuf) -> App {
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
        let page = if prefs.setup_done { Page::Play } else { Page::Setup };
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
            show_command: false,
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
            Ok(()) => self.file_stamp = stamp(&self.settings_path),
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
                self.toast("Settings changed outside the launcher (the F1 menu?): read again.", State::Info);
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
        self.save_settings();
        let plan = self.plan(true);
        let task = Task::spawn("prepare", "powershell.exe", &plan.powershell_args(), &self.repo, &self.run_env());
        task.note(format!("> {}", plan.display()));
        self.work = Some((WorkKind::Prepare, task));
    }

    fn start_build(&mut self, build: &str) {
        let args: Vec<String> = system::build_command(build).into_iter().map(str::to_owned).collect();
        let task = Task::spawn("build", "cargo", &args, &self.repo, &[]);
        task.note(format!("> cargo {}", args.join(" ")));
        self.work = Some((WorkKind::Build(build.to_owned()), task));
    }

    fn setup_needed(&self) -> bool {
        !matches!(self.checks.game, Game::Found(_)) || !self.checks.build_ok(&self.prefs.build)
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
        if matches!(self.page, Page::Logs | Page::Play) && self.tail_checked.elapsed() > Duration::from_millis(500) {
            self.tail_checked = Instant::now();
            let from_run = self.play.as_ref().and_then(|t| match runner::phase(&t.last_lines(400)) {
                Phase::Running(Some(log)) => Some(PathBuf::from(log)),
                _ => None,
            });
            let path = from_run.or_else(|| crate::logs::newest_log(&system::local_victory().join("logs")));
            self.tail.refresh(path);
        }

        egui::TopBottomPanel::top("header")
            .exact_height(66.0)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(Margin::symmetric(20, 0)))
            .show(ctx, |ui| self.header(ui));
        egui::TopBottomPanel::bottom("footer")
            .exact_height(28.0)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(Margin::symmetric(20, 0)))
            .show(ctx, |ui| self.footer(ui));
        egui::SidePanel::left("nav")
            .exact_width(196.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(SIDE).inner_margin(Margin { left: 12, right: 12, top: 14, bottom: 12 }))
            .show(ctx, |ui| self.nav(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(28, 18))).show(
            ctx,
            |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(self.page as u8).show(ui, |ui| {
                    ui.set_max_width(980.0);
                    match self.page {
                        Page::Play => self.page_play(ui),
                        Page::Settings => self.page_settings(ui),
                        Page::Controls => self.page_controls(ui),
                        Page::Setup => self.page_setup(ui),
                        Page::Logs => self.page_logs(ui),
                    }
                    ui.add_space(24.0);
                });
            },
        );
        self.listen_modal(ctx);
        self.toast_area(ctx);

        let busy = self.busy_play() || self.busy_work() || self.download.as_ref().is_some_and(Download::busy);
        ctx.request_repaint_after(if busy { Duration::from_millis(250) } else { Duration::from_secs(1) });
    }
}

// ---- frame: header, sidebar, footer, toasts ------------------------------------------------

impl App {
    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
            theme::logo(ui.painter(), rect.center(), 40.0, ACCENT);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("KITTY6").size(23.0).strong().color(TEXT).extra_letter_spacing(3.0));
                ui.label(RichText::new("launcher  ·  on foxhound").size(11.5).color(FAINT));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (text, state) = self.overall();
                theme::pill(ui, text, state.color());
                if self.other_run.load(Ordering::Relaxed) && !self.busy_play() {
                    ui.add_space(6.0);
                    theme::pill(ui, "victory.exe already running", WARN)
                        .on_hover_text("A run not started by this launcher is going. Play waits until it ends.");
                }
            });
        });
    }

    fn overall(&self) -> (&'static str, State) {
        if let Some(t) = &self.play {
            if t.running() {
                return match runner::phase(&t.last_lines(400)) {
                    Phase::Translating | Phase::Compiling | Phase::Starting => ("Preparing", State::Busy),
                    _ => ("Running", State::Busy),
                };
            }
        }
        if let Some((k, t)) = &self.work {
            if t.running() {
                return (if *k == WorkKind::Prepare { "Preparing shaders" } else { "Building" }, State::Busy);
            }
        }
        if self.setup_needed() { ("Setup needed", State::Warn) } else { ("Ready", State::Ok) }
    }

    fn nav(&mut self, ui: &mut Ui) {
        let items: [(Page, &str, &str); 5] = [
            (Page::Play, "Play", "start the game"),
            (Page::Settings, "Settings", "picture, DLSS, frame rate"),
            (Page::Controls, "Controls", "mouse and keyboard"),
            (Page::Setup, "Setup", "first run checklist"),
            (Page::Logs, "Logs", "live numbers, log"),
        ];
        for (page, name, sub) in items {
            let picked = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
            let t = ui.ctx().animate_bool(resp.id, picked || resp.hovered());
            let p = ui.painter();
            if picked {
                p.rect_filled(rect, CornerRadius::same(10), theme::with_alpha(ACCENT, 34));
                p.rect_filled(
                    Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(3.0, rect.height() - 24.0)),
                    CornerRadius::same(2),
                    ACCENT,
                );
            } else if t > 0.0 {
                p.rect_filled(rect, CornerRadius::same(10), theme::with_alpha(Color32::WHITE, (t * 8.0) as u8));
            }
            let icon_c = pos2(rect.left() + 24.0, rect.center().y);
            nav_icon(p, page, icon_c, if picked { ACCENT } else { DIM });
            p.text(
                pos2(rect.left() + 46.0, rect.center().y - 8.0),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(15.0),
                if picked { Color32::WHITE } else { TEXT },
            );
            p.text(pos2(rect.left() + 46.0, rect.center().y + 10.0), Align2::LEFT_CENTER, sub, FontId::proportional(11.0), FAINT);
            if page == Page::Setup && self.setup_needed() {
                p.circle_filled(pos2(rect.right() - 14.0, rect.center().y), 4.0, WARN);
            }
            if page == Page::Play && self.busy_play() {
                p.circle_filled(pos2(rect.right() - 14.0, rect.center().y), 4.0, OK);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(RichText::new("Your own copy of the title is needed.\nNothing of the game is in Kitty6.").size(11.0).color(FAINT));
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(format!("Repository  {}", self.repo.display())).size(11.5).color(FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(concat!("kitty6-launcher ", env!("CARGO_PKG_VERSION"))).size(11.5).color(FAINT));
            });
        });
    }

    fn toast_area(&mut self, ctx: &egui::Context) {
        let Some((text, at, state)) = self.toast.clone() else { return };
        if at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::new("toast")).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -40.0)).order(egui::Order::Foreground).show(
            ctx,
            |ui| {
                egui::Frame::new()
                    .fill(theme::CARD_HI)
                    .stroke(theme::st(1.0, theme::with_alpha(state.color(), 140)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(380.0);
                        ui.horizontal(|ui| {
                            theme::status_mark(ui, state, 18.0);
                            ui.label(RichText::new(text).color(TEXT));
                        });
                    });
            },
        );
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// The sidebar's small drawn icons.
fn nav_icon(p: &egui::Painter, page: Page, c: egui::Pos2, col: Color32) {
    let st = theme::st(1.8, col);
    match page {
        Page::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(-5.0, -7.0), c + vec2(7.0, 0.0), c + vec2(-5.0, 7.0)],
                col,
                Stroke::NONE,
            ));
        }
        Page::Settings => {
            for (i, y) in [-6.0f32, 0.0, 6.0].iter().enumerate() {
                p.line_segment([c + vec2(-8.0, *y), c + vec2(8.0, *y)], st);
                let x = [-3.0f32, 4.0, -1.0][i];
                p.circle_filled(c + vec2(x, *y), 3.0, col);
            }
        }
        Page::Controls => {
            let r = Rect::from_center_size(c, vec2(18.0, 12.0));
            p.rect_stroke(r, CornerRadius::same(3), st, StrokeKind::Middle);
            for x in [-5.0f32, 0.0, 5.0] {
                p.circle_filled(c + vec2(x, -2.0), 1.2, col);
            }
            p.line_segment([c + vec2(-4.0, 3.0), c + vec2(4.0, 3.0)], st);
        }
        Page::Setup => {
            p.line_segment([c + vec2(-7.0, 0.0), c + vec2(-2.0, 5.0)], st);
            p.line_segment([c + vec2(-2.0, 5.0), c + vec2(8.0, -6.0)], st);
        }
        Page::Logs => {
            for (y, w) in [(-6.0f32, 16.0f32), (-2.0, 12.0), (2.0, 16.0), (6.0, 9.0)] {
                p.line_segment([c + vec2(-8.0, y), c + vec2(-8.0 + w, y)], st);
            }
        }
    }
}

// ---- Play ------------------------------------------------------------------------------

impl App {
    fn summary(&self) -> Vec<String> {
        let c = &self.choices;
        let mut v = vec![match c.console {
            Console::SeriesS => "Series S".to_owned(),
            Console::SeriesX => format!("Series X · {}", c.res.short()),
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
        theme::page_title(ui, "Play", "Starts your copy of the title on Kitty6 with the settings below.");
        let running = self.busy_play();
        let other = self.other_run.load(Ordering::Relaxed) && !running;
        let prep_busy = self.busy_work();
        let game_ok = matches!(self.checks.game, Game::Found(_));
        let build_ok = self.checks.build_ok(&self.prefs.build);

        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 300.0).max(300.0));
                    ui.label(RichText::new(if running { "Kitty6 is running" } else { "Ready when you are" }).size(20.0).strong());
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for s in self.summary() {
                            theme::pill(ui, &s, theme::DIM);
                        }
                    });
                    ui.add_space(6.0);
                    let game = match &self.checks.game {
                        Game::Found(p) => format!("Title: {}", p.display()),
                        Game::Several(_) => "Several game*.exe beside the repository: pick one on the Setup page.".into(),
                        Game::Missing => "The title's executable is not found yet: see Setup.".into(),
                    };
                    ui.label(RichText::new(game).size(12.0).color(if game_ok { FAINT } else { WARN }));
                    if ui.link(RichText::new("Change settings").size(12.5)).clicked() {
                        self.page = Page::Settings;
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        if theme::big_button(ui, "STOP", vec2(260.0, 72.0), true, true)
                            .on_hover_text("Ends the run this launcher started (and only that one).")
                            .clicked()
                        {
                            if let Some(t) = &mut self.play {
                                t.stop();
                            }
                        }
                    } else {
                        let can = game_ok && build_ok && !other && !prep_busy;
                        let r = theme::big_button(ui, "PLAY", vec2(260.0, 72.0), can, false);
                        let r = if !can {
                            r.on_hover_text(if other {
                                "A run is going already (victory.exe)."
                            } else if prep_busy {
                                "Wait for the build or shader prepare to end."
                            } else if !game_ok {
                                "Find the title's executable on the Setup page first."
                            } else {
                                "Build victory.exe on the Setup page first."
                            })
                        } else {
                            r
                        };
                        if r.clicked() {
                            self.start_play();
                        }
                    }
                });
            });

            ui.add_space(10.0);
            theme::separator(ui);
            self.play_status(ui);
        });

        if !game_ok || !build_ok {
            ui.add_space(10.0);
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::status_mark(ui, State::Warn, 26.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("A few things to set up first").strong());
                        let mut what = Vec::new();
                        if !game_ok {
                            what.push("the title's executable");
                        }
                        if !build_ok {
                            what.push(if self.prefs.build == "release" { "a release build of victory.exe" } else { "a diagnostics build of victory.exe" });
                        }
                        ui.label(RichText::new(format!("Missing: {}.", what.join(" and "))).color(DIM));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::accent_button(ui, "Open Setup").clicked() {
                            self.page = Page::Setup;
                        }
                    });
                });
            });
        }

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Live numbers", "The F3 panel's last line from the run's log (Logs has the whole log).");
            self.readout(ui);
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "With the game", "");
            let ls = self.info.lock().unwrap().as_ref().map(|i| i.lossless.clone());
            match ls {
                Some(Some(path)) => {
                    let mut on = self.prefs.lossless;
                    theme::row(
                        ui,
                        "Also start Lossless Scaling",
                        "Your own app (Steam). Its frame generation is the route to 3x and 4x on cards where DLSS \
                         cannot do it; set it up in Lossless Scaling itself.",
                        |ui| {
                            if theme::toggle(ui, &mut on).changed() {
                                self.prefs.lossless = on;
                                self.save_prefs();
                            }
                        },
                    );
                    ui.label(RichText::new(path.display().to_string()).size(11.5).color(FAINT));
                }
                Some(None) => {
                    ui.label(
                        RichText::new(
                            "Lossless Scaling is not installed (looked in your Steam libraries). It is someone else's app; \
                             its frame generation can give 3x and 4x on cards where DLSS cannot.",
                        )
                        .size(12.5)
                        .color(DIM),
                    );
                }
                None => {
                    ui.label(RichText::new("Looking for Lossless Scaling...").size(12.5).color(DIM));
                }
            }
        });
    }

    fn play_status(&mut self, ui: &mut Ui) {
        let Some(t) = &self.play else {
            ui.horizontal(|ui| {
                theme::status_mark(ui, State::Info, 20.0);
                ui.label(RichText::new("Not running. The first start of a new build translates the shaders first (a few minutes).").color(DIM));
            });
            return;
        };
        let lines = t.last_lines(400);
        let phase = runner::phase(&lines);
        let elapsed = t.started.elapsed().as_secs();
        let clock = format!("{}:{:02}", elapsed / 60, elapsed % 60);
        let (state, text) = match t.status() {
            Status::Running => match &phase {
                Phase::Starting => (State::Busy, format!("Starting... {clock}")),
                Phase::Translating => (State::Busy, format!("Translating the title's shaders (a few minutes, once per build)  {clock}")),
                Phase::Compiling => (State::Busy, format!("Compiling the pipelines earlier runs drew with  {clock}")),
                Phase::Running(_) => (State::Busy, format!("Running  {clock}")),
                Phase::Refused(why) => (State::Bad, why.clone()),
            },
            Status::Exited(code) => {
                if t.stopped_by_user {
                    (State::Info, format!("Stopped after {clock}."))
                } else if let Phase::Refused(why) = &phase {
                    (State::Bad, why.clone())
                } else {
                    match code {
                        Some(0) => (State::Ok, format!("Exited normally after {clock}.")),
                        Some(c) => (State::Bad, format!("Exited with code {c} ({:#010X}) after {clock}.", c as u32)),
                        None => (State::Warn, format!("Ended after {clock}.")),
                    }
                }
            }
            Status::Failed(e) => (State::Bad, e),
        };
        ui.horizontal(|ui| {
            theme::status_mark(ui, state, 20.0);
            ui.label(RichText::new(text).color(TEXT));
        });
        egui::CollapsingHeader::new(RichText::new("Script output").size(13.0).color(DIM)).id_salt("play-out").show(ui, |ui| {
            output_box(ui, &lines, 220.0, "play-out-scroll");
        });
    }

    fn readout(&mut self, ui: &mut Ui) {
        let Some(p) = self.tail.panel.clone() else {
            ui.label(
                RichText::new("No panel numbers yet. They appear once a run shows the F3 panel and logs it (Settings: F3 panel, panel numbers to the log).")
                    .size(12.5)
                    .color(DIM),
            );
            return;
        };
        let w = ((ui.available_width() - 4.0 * 10.0) / 5.0 - 30.0).max(90.0);
        ui.horizontal_wrapped(|ui| {
            let fps_sub = match p.rendered {
                Some(r) => format!("shown ({r:.1} rendered)"),
                None => "frames a second".into(),
            };
            theme::stat(ui, "FPS", &format!("{:.1}", p.fps), &fps_sub, w);
            theme::stat(ui, "FRAME", &format!("{:.1} ms", p.frame_ms), "the layer's frame time", w);
            theme::stat(ui, "DRAWS", &p.draws.to_string(), "a frame", w);
            theme::stat(ui, "RAM", &format!("{:.1} GB", p.ram_gb), "the layer's own", w);
            theme::stat(ui, "VRAM", &format!("{:.1} GB", p.vram_gb), &format!("of {:.1} GB budget", p.vram_budget_gb), w);
        });
        let live = self.busy_play();
        ui.label(
            RichText::new(format!(
                "{} {}",
                if live { "Live, from" } else { "Last run's, from" },
                self.tail.path.as_ref().and_then(|p| p.file_name()).map_or(String::new(), |n| n.to_string_lossy().into_owned())
            ) + &if p.at.is_empty() { String::new() } else { format!(" at {} UTC", p.at) })
            .size(11.5)
            .color(FAINT),
        );
    }
}

/// A box of output lines, the newest at the bottom.
fn output_box(ui: &mut Ui, lines: &[String], height: f32, id: &str) {
    egui::Frame::new().fill(FIELD).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let row = 16.0;
        egui::ScrollArea::vertical().id_salt(id).max_height(height).auto_shrink([false, true]).stick_to_bottom(true).show_rows(
            ui,
            row,
            lines.len(),
            |ui, range| {
                for l in &lines[range] {
                    ui.label(RichText::new(l).monospace().size(12.0).color(line_colour(l)));
                }
            },
        );
    });
}

fn line_colour(l: &str) -> Color32 {
    if l.contains(" ERROR") || l.starts_with("error") || l.contains("panicked") {
        BAD
    } else if l.contains(" WARN") && !l.contains("panel: ") || l.starts_with("warning") {
        WARN
    } else if l.contains("panel: FPS") {
        theme::ACCENT_HI
    } else if l.starts_with("> ") {
        FAINT
    } else {
        theme::TEXT
    }
}

// ---- Settings --------------------------------------------------------------------------

impl App {
    fn page_settings(&mut self, ui: &mut Ui) {
        theme::page_title(
            ui,
            "Settings",
            "Saved at once to victory-settings.txt in the repository, the file the in-game F1 menu uses too.",
        );
        let mut changed = false;
        let mut prefs_changed = false;

        theme::card(ui, |ui| {
            theme::card_title(ui, "Console and picture", "The console profile the title runs as.");
            theme::row(ui, "Console", "Series S: 1280x720 inside, lightest. Series X: foxhound's tested profile.", |ui| {
                changed |= theme::segmented(ui, &mut self.choices.console, &[(Console::SeriesS, "Series S"), (Console::SeriesX, "Series X")]);
            });
            ui.add_enabled_ui(self.choices.console == Console::SeriesX, |ui| {
                theme::row(ui, "Series X picture", "1440p is the tested one; 1080p to 1440p is lighter; 4K is the stock output.", |ui| {
                    let before = self.choices.res;
                    egui::ComboBox::from_id_salt("res").selected_text(self.choices.res.label()).width(230.0).show_ui(ui, |ui| {
                        for r in Res::ALL {
                            ui.selectable_value(&mut self.choices.res, r, r.label());
                        }
                    });
                    changed |= before != self.choices.res;
                });
            });
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "DLSS and frame generation", "NVIDIA cards with NVIDIA's Streamline files (Setup).");
            if !self.checks.streamline_ok {
                ui.horizontal(|ui| {
                    theme::status_mark(ui, State::Warn, 18.0);
                    ui.label(RichText::new("Streamline is not set up: runs go without DLSS until it is.").size(12.5).color(WARN));
                    if ui.link("Set it up").clicked() {
                        self.page = Page::Setup;
                    }
                });
                ui.add_space(4.0);
            }
            theme::row(ui, "DLSS", "Super Resolution in place of the title's own upscaling. DLAA: native size, best picture.", |ui| {
                let mut m = self.choices.dlss.clone();
                let opts: Vec<(String, &str)> = settings::DLSS_MODES.iter().rev().map(|m| (m.to_string(), settings::dlss_label(m))).collect();
                if theme::segmented(ui, &mut m, &opts) {
                    self.choices.dlss = m;
                    changed = true;
                }
            });
            ui.add_enabled_ui(self.choices.dlss != "off", |ui| {
                theme::row(
                    ui,
                    "Frame generation",
                    "DLSS Frame Generation: one generated frame for each rendered one (RTX 40 or later). \
                     3x and 4x need an RTX 50 card.",
                    |ui| {
                        let mut on = self.choices.framegen >= 2;
                        if theme::segmented(ui, &mut on, &[(false, "Off"), (true, "2x (DLSS)")]) {
                            self.choices.framegen = if on { 2 } else { 0 };
                            changed = true;
                        }
                    },
                );
            });
            if self.choices.framegen_on() {
                if let Some(info) = self.info.lock().unwrap().as_ref() {
                    if info.hags == Hags::Off {
                        ui.horizontal(|ui| {
                            theme::status_mark(ui, State::Warn, 18.0);
                            ui.label(
                                RichText::new("Hardware-accelerated GPU scheduling is off: DLSS Frame Generation needs it on (Setup).")
                                    .size(12.5)
                                    .color(WARN),
                            );
                        });
                    }
                }
            }
            ui.label(
                RichText::new("More than 2x on this card: Lossless Scaling (your own app) on the Play page.").size(12.0).color(FAINT),
            );
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Frame rate", "Kitty6 runs without a limit by default.");
            theme::row(ui, "Frame rate limit", "30 is the title's own limit; a number asks frames every 1/n s.", |ui| {
                ui.add_enabled_ui(matches!(self.choices.fps, Fps::Limit(n) if n != 60), |ui| {
                    let r = ui.add(egui::DragValue::new(&mut self.custom_fps).range(10..=240).suffix(" fps"));
                    if r.changed() {
                        self.choices.fps = Fps::Limit(self.custom_fps.max(10));
                        changed = true;
                    }
                });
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
                if theme::segmented(ui, &mut k, &[(K::None, "No limit"), (K::T30, "30"), (K::S60, "60"), (K::Custom, "Custom")]) {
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
            });
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Build and measuring", "");
            let (d, r) = (self.checks.diag.is_some(), self.checks.release.is_some());
            theme::row(
                ui,
                "Layer build",
                "Diagnostics: what Kitty6 is measured with (F2 captures, timelines). Release: a little lighter.",
                |ui| {
                    let mut b = self.prefs.build.clone();
                    let dl = if d { "Diagnostics" } else { "Diagnostics (not built)" };
                    let rl = if r { "Release" } else { "Release (not built)" };
                    if theme::segmented(ui, &mut b, &[("diag".to_owned(), dl), ("release".to_owned(), rl)]) {
                        self.prefs.build = b;
                        prefs_changed = true;
                    }
                },
            );
            theme::separator(ui);
            theme::row(ui, "F3 stats panel", "Shown from the start (F3 shows and hides it in game).", |ui| {
                changed |= theme::toggle(ui, &mut self.choices.panel).changed();
            });
            theme::row(ui, "Panel numbers to the log", "Each update of the panel also written to the log: the live numbers here read it.", |ui| {
                prefs_changed |= theme::toggle(ui, &mut self.prefs.panel_log).changed();
            });
            theme::row(ui, "Run probe", "One CSV row a second in %LOCALAPPDATA%\\victory\\probes (victory probe-report compares two).", |ui| {
                prefs_changed |= theme::toggle(ui, &mut self.prefs.probe).changed();
            });
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Renderer mods", "Kitty6's own rule files in mods\\: shaders left out or run one frame in n.");
            if self.checks.mods.is_empty() {
                ui.label(RichText::new("No mods\\*.k6mod files.").color(DIM));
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
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Memory", "For PCs short of RAM. Both are off unless asked.");
            theme::row(
                ui,
                "Trim the driver's shader cache",
                "K6_TRIM_DRIVER_CACHE_S: every n seconds, drops the NVIDIA shader cache file's pages from the process (3.3 GB measured).",
                |ui| {
                    let mut on = self.choices.trim_cache_s.is_some();
                    ui.add_enabled_ui(on, |ui| {
                        if ui.add(egui::DragValue::new(&mut self.trim_s).range(5..=600).suffix(" s")).changed() {
                            self.choices.trim_cache_s = Some(self.trim_s);
                            changed = true;
                        }
                    });
                    if theme::toggle(ui, &mut on).changed() {
                        self.choices.trim_cache_s = on.then_some(self.trim_s);
                        changed = true;
                    }
                },
            );
            theme::row(
                ui,
                "Hard working set",
                "K6_HARD_WORKING_SET: keeps the layer's memory resident (all RAM but 10 GB). For A/B runs.",
                |ui| {
                    changed |= theme::toggle(ui, &mut self.choices.hard_working_set).changed();
                },
            );
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(
                ui,
                "Advanced: extra switches",
                "Any VICTORY_... or K6_... switch, given to the run as NAME=value. An empty value takes a switch away.",
            );
            let mut remove: Option<usize> = None;
            let mut save = false;
            for (i, (k, v)) in self.extras.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized(vec2(300.0, 26.0), egui::Label::new(RichText::new(k.as_str()).monospace().color(TEXT)));
                    ui.label(RichText::new("=").color(FAINT));
                    let r = ui.add(egui::TextEdit::singleline(v).desired_width(240.0).font(egui::TextStyle::Monospace));
                    if r.lost_focus() || (r.changed() && !r.has_focus()) {
                        save = true;
                    }
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.extras.remove(i);
                save = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_switch.0).hint_text("VICTORY_NAME").desired_width(300.0).font(egui::TextStyle::Monospace));
                ui.label(RichText::new("=").color(FAINT));
                ui.add(egui::TextEdit::singleline(&mut self.new_switch.1).hint_text("value").desired_width(240.0).font(egui::TextStyle::Monospace));
                let name = self.new_switch.0.trim().to_ascii_uppercase();
                let ok = settings::is_switch(&name) && !name.starts_with("VICTORY_MENU_") && !settings::MANAGED.contains(&name.as_str());
                if ui.add_enabled(ok, egui::Button::new("Add")).clicked() {
                    self.extras.retain(|(k, _)| *k != name);
                    self.extras.push((name, self.new_switch.1.trim().to_owned()));
                    self.new_switch = (String::new(), String::new());
                    save = true;
                }
            });
            if !self.new_switch.0.is_empty() {
                let name = self.new_switch.0.trim().to_ascii_uppercase();
                if settings::MANAGED.contains(&name.as_str()) || name.starts_with("VICTORY_MENU_") {
                    ui.label(RichText::new("That one has its own control on these pages.").size(12.0).color(WARN));
                } else if !settings::is_switch(&name) {
                    ui.label(RichText::new("A switch's name starts with VICTORY_ or K6_ (letters, digits, _).").size(12.0).color(FAINT));
                }
            }
            changed |= save;
            ui.add_space(4.0);
            ui.label(RichText::new("Other lines in victory-settings.txt (comments, names this launcher does not know) are kept as they are.").size(11.5).color(FAINT));
            ui.horizontal(|ui| {
                if ui.link(RichText::new("Open victory-settings.txt").size(12.5)).clicked() {
                    if !self.settings_path.exists() {
                        self.save_settings();
                    }
                    system::open(&self.settings_path);
                }
                if ui.link(RichText::new("Reset to Kitty6's defaults").size(12.5)).clicked() {
                    self.choices = Choices { mnk: self.choices.mnk, mouse_capture: self.choices.mouse_capture, ..Choices::default() };
                    changed = true;
                }
            });
        });

        if changed {
            self.save_settings();
        }
        if prefs_changed {
            self.save_prefs();
            self.checks = Checks::make(&self.repo, &self.prefs);
        }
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

impl App {
    /// What is bound to a key of the drawing (its names separated by spaces).
    fn bound(&self, names: &str) -> Vec<&'static str> {
        if names.is_empty() {
            return Vec::new();
        }
        let want: Vec<&str> = names.split(' ').collect();
        bindings::ROWS
            .iter()
            .filter(|(a, _, _)| self.bindings.keys(a).iter().any(|k| want.contains(&norm_key(k).as_str())))
            .map(|(a, _, _)| *a)
            .collect()
    }

    fn draw_keyboard(&self, ui: &mut Ui) {
        let units = 15.0 + 0.5 + 3.0;
        let u = (ui.available_width() / units).min(44.0);
        let h = u * 0.9;
        let gap = 4.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(u * units, h * 6.0 + 10.0), Sense::hover());
        let p = ui.painter_at(rect);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let mut tip: Option<String> = None;
        let draw = |label: &str, names: &str, r: Rect, tip: &mut Option<String>| {
            let r = r.shrink(gap / 2.0);
            let acts = self.bound(names);
            let lit = !acts.is_empty();
            let fill = if lit { theme::with_alpha(ACCENT, 46) } else { FIELD };
            let stroke = if lit { theme::st(1.2, ACCENT) } else { theme::st(1.0, LINE) };
            p.rect_filled(r, CornerRadius::same(5), fill);
            p.rect_stroke(r, CornerRadius::same(5), stroke, StrokeKind::Inside);
            let fs = if label.len() > 3 { (u * 0.24).min(11.0) } else { (u * 0.3).min(13.0) };
            if lit {
                p.text(r.center() - vec2(0.0, h * 0.14), Align2::CENTER_CENTER, label, FontId::proportional(fs), Color32::WHITE);
                p.text(
                    r.center() + vec2(0.0, h * 0.2),
                    Align2::CENTER_CENTER,
                    short_action(acts[0]),
                    FontId::proportional((u * 0.22).min(10.0)),
                    theme::ACCENT_HI,
                );
            } else {
                p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(fs), if names.is_empty() { FAINT } else { DIM });
            }
            if pointer.is_some_and(|q| r.contains(q)) && !label.is_empty() {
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
            let y = rect.top() + row as f32 * h + if row > 0 { 10.0 } else { 0.0 };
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
        let y4 = rect.top() + 4.0 * h + 10.0;
        let y5 = rect.top() + 5.0 * h + 10.0;
        draw("Up", "UP", Rect::from_min_size(pos2(ax + u, y4), vec2(u, h)), &mut tip);
        draw("Left", "LEFT", Rect::from_min_size(pos2(ax, y5), vec2(u, h)), &mut tip);
        draw("Down", "DOWN", Rect::from_min_size(pos2(ax + u, y5), vec2(u, h)), &mut tip);
        draw("Right", "RIGHT", Rect::from_min_size(pos2(ax + 2.0 * u, y5), vec2(u, h)), &mut tip);
        if let Some(t) = tip {
            resp.on_hover_text_at_pointer(t);
        }
    }

    fn draw_mouse(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(110.0, 170.0), Sense::hover());
        let p = ui.painter_at(rect.expand(2.0));
        let body = Rect::from_center_size(rect.center(), vec2(84.0, 150.0));
        let lit = |name: &str| self.bound(name);
        p.rect_filled(body, CornerRadius::same(40), FIELD);
        p.rect_stroke(body, CornerRadius::same(40), theme::st(1.0, LINE), StrokeKind::Inside);
        let split_y = body.top() + body.height() * 0.42;
        let left = Rect::from_min_max(body.min, pos2(body.center().x, split_y));
        let right = Rect::from_min_max(pos2(body.center().x, body.top()), pos2(body.right(), split_y));
        for (r, name, cr) in [
            (left, "MOUSE1", CornerRadius { nw: 40, ne: 0, sw: 0, se: 0 }),
            (right, "MOUSE2", CornerRadius { nw: 0, ne: 40, sw: 0, se: 0 }),
        ] {
            let acts = lit(name);
            let r = r.shrink(2.0);
            p.rect_filled(r, cr, if acts.is_empty() { theme::CARD_HI } else { theme::with_alpha(ACCENT, 70) });
            if let Some(a) = acts.first() {
                p.text(r.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, short_action(a), FontId::proportional(12.0), Color32::WHITE);
            }
        }
        let wheel = Rect::from_center_size(pos2(body.center().x, body.top() + 34.0), vec2(12.0, 26.0));
        let m3 = lit("MOUSE3");
        p.rect_filled(wheel, CornerRadius::same(6), if m3.is_empty() { LINE } else { ACCENT });
        p.line_segment([pos2(body.left(), split_y), pos2(body.right(), split_y)], theme::st(1.0, LINE));
        for (i, name) in ["MOUSE5", "MOUSE4"].iter().enumerate() {
            let r = Rect::from_min_size(pos2(body.left() - 6.0, split_y + 12.0 + i as f32 * 26.0), vec2(8.0, 20.0));
            p.rect_filled(r, CornerRadius::same(3), if lit(name).is_empty() { LINE } else { ACCENT });
        }
    }

    fn page_controls(&mut self, ui: &mut Ui) {
        theme::page_title(
            ui,
            "Controls",
            "Mouse and keyboard in place of a pad. A pad works either way.",
        );
        let mut changed = false;
        theme::card(ui, |ui| {
            theme::card_title(ui, "Mouse and keyboard", "Takes effect at the next start. In game, F1 opens the settings menu.");
            theme::row(ui, "Mouse and keyboard", "The keys and buttons below act as a pad's (VICTORY_MNK).", |ui| {
                changed |= theme::toggle(ui, &mut self.choices.mnk).changed();
            });
            theme::row(ui, "Capture the mouse", "The cursor is held in the game's window while it has the focus (VICTORY_MOUSE_CAPTURE).", |ui| {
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
        });
        if changed {
            self.save_settings();
        }

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Layout", "Keys and buttons that do something are lit; point at one to see what.");
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 140.0).max(400.0));
                    self.draw_keyboard(ui);
                });
                ui.add_space(12.0);
                self.draw_mouse(ui);
            });
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "Bindings", "Change: press the new key or mouse button. Add: a second one. Esc cancels.");
            let groups: [(&str, std::ops::Range<usize>); 3] = [("Movement", 0..4), ("Buttons", 4..16), ("D-pad", 16..20)];
            for (g, range) in groups {
                ui.add_space(4.0);
                ui.label(RichText::new(g).size(12.0).color(FAINT).strong());
                for (name, pad, game) in &bindings::ROWS[range] {
                    self.binding_row(ui, name, pad, game);
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::button(ui, "Reset all to defaults").clicked() {
                    let s = self.bindings.sensitivity();
                    self.bindings = Bindings::defaults();
                    self.bindings.set_sensitivity(s);
                    self.save_bindings();
                    self.toast("Bindings reset to the defaults.", State::Ok);
                }
                if theme::button(ui, "Open the file").clicked() {
                    if !self.bindings_path.exists() {
                        self.save_bindings();
                    }
                    system::open(&self.bindings_path);
                }
                ui.label(RichText::new(self.bindings_path.display().to_string()).size(11.5).color(FAINT));
            });
        });
    }

    fn binding_row(&mut self, ui: &mut Ui, name: &'static str, pad: &str, game: &str) {
        let keys = self.bindings.keys(name);
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(250.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(250.0);
                ui.label(RichText::new(pad).strong().color(TEXT));
                if !game.is_empty() {
                    ui.label(RichText::new(game).size(12.0).color(DIM));
                }
            });
            let mut remove: Option<String> = None;
            ui.allocate_ui_with_layout(vec2(ui.available_width() - 230.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
                if keys.is_empty() {
                    ui.label(RichText::new("not bound").size(12.5).color(FAINT));
                }
                for k in &keys {
                    let text = format!("{}  ×", bindings::pretty(k));
                    let r = ui.add(
                        egui::Button::new(RichText::new(text).size(12.5).color(Color32::WHITE))
                            .fill(theme::with_alpha(ACCENT, 40))
                            .stroke(theme::st(1.0, theme::with_alpha(ACCENT, 120)))
                            .corner_radius(CornerRadius::same(255)),
                    );
                    if r.on_hover_text("Click to take this key away").clicked() {
                        remove = Some(k.clone());
                    }
                }
            });
            if let Some(k) = remove {
                let left: Vec<String> = keys.iter().filter(|x| **x != k).cloned().collect();
                self.bindings.set_keys(name, &left);
                self.save_bindings();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt(("pick", name)).selected_text("Pick").width(70.0).show_ui(ui, |ui| {
                    for k in bindings::PICKABLE {
                        if ui.selectable_label(false, bindings::pretty(k)).clicked() {
                            self.bind(name, k, true);
                        }
                    }
                });
                if theme::button(ui, "Add").clicked() {
                    self.listen = Some(Listen { action: name, add: true, opened: self.frame, mods: Default::default(), cancel_rect: Rect::NOTHING });
                }
                if theme::button(ui, "Change").clicked() {
                    self.listen = Some(Listen { action: name, add: false, opened: self.frame, mods: Default::default(), cancel_rect: Rect::NOTHING });
                }
            });
        });
    }

    fn listen_modal(&mut self, ctx: &egui::Context) {
        let Some(l) = &self.listen else { return };
        let (pad, add) = (bindings::ROWS.iter().find(|(n, _, _)| *n == l.action).map_or("", |r| r.1), l.add);
        let mut cancel = false;
        let mut cancel_rect = Rect::NOTHING;
        egui::Modal::new(Id::new("listen")).frame(
            egui::Frame::new().fill(CARD).stroke(theme::st(1.0, ACCENT)).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(if add { "Add a key" } else { "Change the key" }).size(13.0).color(DIM));
                ui.label(RichText::new(pad).size(22.0).strong().color(TEXT));
                ui.add_space(8.0);
                theme::status_mark(ui, State::Busy, 34.0);
                ui.add_space(8.0);
                ui.label(RichText::new("Press a key or click a mouse button.").color(TEXT));
                ui.label(RichText::new("Esc cancels. Shift, Ctrl and Alt work too.").size(12.0).color(FAINT));
                ui.add_space(10.0);
                let r = theme::button(ui, "Cancel");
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
    fn check_row(&mut self, ui: &mut Ui, state: State, title: &str, detail: &str, actions: impl FnOnce(&mut Self, &mut Ui)) {
        ui.horizontal(|ui| {
            theme::status_mark(ui, state, 28.0);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 330.0).max(260.0));
                ui.label(RichText::new(title).strong().size(15.0).color(TEXT));
                if !detail.is_empty() {
                    ui.label(RichText::new(detail).size(12.5).color(DIM));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| actions(self, ui));
        });
    }

    fn page_setup(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Setup", "Work down the list once; it stays here as a checklist.");
        if !self.prefs.setup_done {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                    theme::logo(ui.painter(), r.center(), 48.0, ACCENT);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Welcome to Kitty6").size(19.0).strong());
                        ui.label(
                            RichText::new(
                                "Kitty6 runs your own copy of the title on Windows. You need: the title's files, a build of \
                                 victory.exe (the layer), and for DLSS NVIDIA's Streamline files. Nothing is downloaded \
                                 unless you press a button.",
                            )
                            .size(12.5)
                            .color(DIM),
                        );
                    });
                });
            });
            ui.add_space(10.0);
        }
        let info = self.info.lock().unwrap().clone();

        // The title and the layer.
        theme::card(ui, |ui| {
            theme::card_title(ui, "The game and the layer", "");
            let (state, detail) = match &self.checks.game {
                Game::Found(p) => (State::Ok, p.display().to_string()),
                Game::Several(v) => (State::Warn, format!("{} game*.exe found beside the repository: pick one.", v.len())),
                Game::Missing => (
                    State::Bad,
                    "Not found beside the repository (game*.exe in the folder above it). Pick the folder that holds your copy.".into(),
                ),
            };
            let several = if let Game::Several(v) = &self.checks.game { v.clone() } else { Vec::new() };
            self.check_row(ui, state, "The title's executable", &detail, |app, ui| {
                if theme::button(ui, "Pick folder...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("The folder that holds your copy of the title").pick_folder() {
                        match system::game_in(&dir) {
                            Some(exe) => {
                                app.prefs.game_exe = exe.display().to_string();
                                app.save_prefs();
                                app.toast(format!("Found {}", exe.file_name().unwrap_or_default().to_string_lossy()), State::Ok);
                            }
                            None => app.toast("No single executable in that folder: pick the .exe itself with 'Pick file'.", State::Warn),
                        }
                        app.checks = Checks::make(&app.repo, &app.prefs);
                    }
                }
                if theme::button(ui, "Pick file...").clicked() {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Programs", &["exe"]).set_title("The title's executable").pick_file() {
                        app.prefs.game_exe = f.display().to_string();
                        app.save_prefs();
                        app.checks = Checks::make(&app.repo, &app.prefs);
                    }
                }
            });
            for p in several {
                ui.horizontal(|ui| {
                    ui.add_space(40.0);
                    if ui.link(p.display().to_string()).clicked() {
                        self.prefs.game_exe = p.display().to_string();
                        self.save_prefs();
                        self.checks = Checks::make(&self.repo, &self.prefs);
                    }
                });
            }
            theme::separator(ui);

            let cargo = info.as_ref().and_then(|i| i.cargo.clone());
            let built = |b: &Option<(PathBuf, SystemTime)>| b.as_ref().map(|(_, t)| system::ago(*t));
            let detail = format!(
                "Diagnostics: {}.  Release: {}.{}",
                built(&self.checks.diag).map_or("not built".into(), |a| format!("built {a}")),
                built(&self.checks.release).map_or("not built".into(), |a| format!("built {a}")),
                match (&cargo, &info) {
                    (Some(v), _) => format!("  {v}."),
                    (None, Some(_)) => "  No cargo: install Rust (README, Build it yourself) to build here.".into(),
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
            self.check_row(ui, state, "victory.exe (the layer)", &detail, |app, ui| {
                ui.add_enabled_ui(cargo.is_some() && !busy, |ui| {
                    if theme::button(ui, "Build release").on_hover_text("cargo build --release --locked -p victory").clicked() {
                        app.start_build("release");
                    }
                    if theme::button(ui, "Build diagnostics")
                        .on_hover_text("cargo build --locked --profile diag -p victory --features diagnostics")
                        .clicked()
                    {
                        app.start_build("diag");
                    }
                });
            });
            if let Some((WorkKind::Build(b), t)) = &self.work {
                let lines = t.last_lines(600);
                let status = match t.status() {
                    Status::Running => {
                        format!("Building {} ({} s; 10 to 15 minutes the first time)...", b, t.started.elapsed().as_secs())
                    }
                    Status::Exited(Some(0)) => format!("The {b} build is done."),
                    Status::Exited(c) => format!("The build failed (code {}). See the output.", c.unwrap_or(-1)),
                    Status::Failed(e) => e,
                };
                ui.add_space(4.0);
                if t.running() {
                    theme::progress(ui, None, &status);
                } else {
                    ui.label(RichText::new(status).size(12.5).color(DIM));
                }
                output_box(ui, &lines, 180.0, "build-out");
            }
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "DLSS and frame generation", "NVIDIA's Streamline SDK: NVIDIA's own files, under NVIDIA's licences.");
            let dir = self.checks.streamline.clone();
            let ok = self.checks.streamline_ok;
            let detail = if ok {
                dir.display().to_string()
            } else {
                format!("Not in {}. Without it runs go without DLSS and frame generation.", dir.display())
            };
            let downloading = self.download.as_ref().is_some_and(Download::busy);
            self.check_row(ui, if ok { State::Ok } else { State::Warn }, "NVIDIA Streamline", &detail, |app, ui| {
                if theme::button(ui, "Choose folder...").on_hover_text("The folder that holds sl.interposer.dll (the SDK's bin\\x64).").clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_title("Streamline's bin\\x64 folder").pick_folder() {
                        let d = if system::has_streamline(&d) { d } else { d.join("bin").join("x64") };
                        if system::has_streamline(&d) {
                            app.prefs.streamline_dir = d.display().to_string();
                            app.save_prefs();
                            app.checks = Checks::make(&app.repo, &app.prefs);
                        } else {
                            app.toast("No sl.interposer.dll there (nor in its bin\\x64).", State::Warn);
                        }
                    }
                }
                if !ok && !downloading && theme::accent_button(ui, "Download (263 MB)").on_hover_text(system::STREAMLINE_URL).clicked() {
                    let bin = system::streamline_dir(&app.prefs.streamline_dir);
                    app.download = Some(Download::start(bin));
                }
            });
            if !ok && self.download.is_none() {
                ui.label(
                    RichText::new(format!(
                        "Download: 263 MB from github.com/NVIDIA-RTX/Streamline releases ({}), unpacked to {}. Only when you press the button.",
                        system::STREAMLINE_TAG,
                        system::STREAMLINE_DEFAULT.trim_end_matches(r"\bin\x64")
                    ))
                    .size(11.5)
                    .color(FAINT),
                );
            }
            let mut clear = false;
            if let Some(d) = &self.download {
                ui.add_space(4.0);
                match d.stage() {
                    Stage::Asking => theme::progress(ui, None, "Asking GitHub for the archive..."),
                    Stage::Downloading { got, total } => {
                        theme::progress(
                            ui,
                            Some(got as f32 / total.max(1) as f32),
                            &format!("Downloading: {:.0} of {:.0} MB", got as f64 / 1048576.0, total as f64 / 1048576.0),
                        );
                    }
                    Stage::Unpacking => theme::progress(ui, None, "Unpacking..."),
                    Stage::Done(p) => {
                        ui.label(RichText::new(format!("Streamline is in {}.", p.display())).color(OK));
                    }
                    Stage::Failed(e) => {
                        ui.label(RichText::new(format!("The download did not work: {e}")).color(BAD));
                    }
                    Stage::Cancelled => {
                        ui.label(RichText::new("Cancelled.").color(DIM));
                    }
                }
                ui.horizontal(|ui| {
                    if d.busy() {
                        if theme::button(ui, "Cancel").clicked() {
                            d.cancel();
                        }
                    } else if ui.link("Hide").clicked() {
                        clear = true;
                    }
                });
            }
            if clear {
                self.download = None;
            }
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(ui, "This PC", "");
            match &info {
                None => {
                    ui.horizontal(|ui| {
                        theme::status_mark(ui, State::Busy, 20.0);
                        ui.label(RichText::new("Looking at the graphics card and memory...").color(DIM));
                    });
                }
                Some(i) => {
                    let gpu = i.gpus.iter().find(|g| g.name.contains("NVIDIA")).or(i.gpus.first());
                    let (state, title, detail) = match gpu {
                        Some(g) => (
                            if g.name.contains("NVIDIA") { State::Ok } else { State::Warn },
                            g.name.clone(),
                            format!(
                                "Driver {}.  {}{}",
                                if g.driver.is_empty() { "?" } else { &g.driver },
                                if g.vram_mb > 0 { format!("{:.1} GB of video memory", g.vram_mb as f64 / 1024.0) } else { "Video memory unknown".into() },
                                if g.name.contains("NVIDIA") { "" } else { ".  Kitty6 is tuned for NVIDIA RTX cards (DLSS)." }
                            ),
                        ),
                        None => (State::Warn, "Graphics card".into(), "Could not ask Windows about it.".into()),
                    };
                    self.check_row(ui, state, &title, &detail, |_, _| {});
                    theme::separator(ui);
                    let (total, free) = i.ram;
                    let ram_state = if total >= 30 << 30 { State::Ok } else { State::Warn };
                    let ram_detail = format!(
                        "{} in all, {} free now.{}",
                        system::gb(total),
                        system::gb(free),
                        if total < 30 << 30 { "  The layer holds about 24 GB: 32 GB is what Kitty6 is tuned for." } else { "" }
                    );
                    self.check_row(ui, ram_state, "Memory", &ram_detail, |_, _| {});
                    theme::separator(ui);
                    let (ps, pd) = match &i.page {
                        PageFile::SystemManaged => (State::Ok, "On, sized by Windows.".to_owned()),
                        PageFile::Sized(v) => (State::Ok, format!("On: {}.", v.join(", "))),
                        PageFile::Off => (State::Bad, "Off. Turn it on: a run commits about 28 GB, more than most PCs have.".into()),
                        PageFile::Unknown => (State::Info, "Could not read the setting.".into()),
                    };
                    self.check_row(ui, ps, "Page file", &pd, |_, ui| {
                        if theme::button(ui, "Windows settings").on_hover_text("System Properties, Advanced (opens Windows' own dialog)").clicked() {
                            let _ = std::process::Command::new("SystemPropertiesAdvanced.exe").spawn();
                        }
                    });
                    theme::separator(ui);
                    let (hs, hd) = match i.hags {
                        Hags::On => (State::Ok, "On. DLSS Frame Generation needs it."),
                        Hags::Off => (State::Warn, "Off. DLSS Frame Generation needs it on (Windows restarts to change it)."),
                        Hags::Default => (State::Info, "Not set: Windows' default for this card and driver."),
                    };
                    self.check_row(ui, hs, "Hardware-accelerated GPU scheduling", hd, |_, ui| {
                        if theme::button(ui, "Windows settings").on_hover_text("Settings, Display, Graphics").clicked() {
                            system::open_url("ms-settings:display-advancedgraphics");
                        }
                    });
                    theme::separator(ui);
                    match &i.lossless {
                        Some(p) => self.check_row(ui, State::Ok, "Lossless Scaling (optional)", &p.display().to_string(), |_, _| {}),
                        None => self.check_row(
                            ui,
                            State::Info,
                            "Lossless Scaling (optional)",
                            "Not installed. Your own app if you want 3x or 4x frame generation where DLSS cannot.",
                            |_, _| {},
                        ),
                    }
                }
            }
            ui.add_space(4.0);
            if ui.link(RichText::new("Look again").size(12.5)).clicked() {
                *self.info.lock().unwrap() = None;
                gather_in_background(&self.info);
            }
        });

        ui.add_space(10.0);
        theme::card(ui, |ui| {
            theme::card_title(
                ui,
                "Shaders",
                "Translating the title's shaders takes a few minutes once per build of the layer; Play does it when needed. \
                 Doing it here first means the first Play starts at once.",
            );
            let detail = match self.checks.prepared {
                Some(t) => format!("Last prepared {} for the {} build. Settings that change translations prepare again.", system::ago(t), self.prefs.build),
                None => format!("Not prepared yet for the {} build.", self.prefs.build),
            };
            let can = !self.busy_work() && !self.busy_play() && matches!(self.checks.game, Game::Found(_)) && self.checks.build_ok(&self.prefs.build);
            self.check_row(ui, if self.checks.prepared.is_some() { State::Ok } else { State::Info }, "Shader prepare", &detail, |app, ui| {
                if ui.add_enabled(can, egui::Button::new(RichText::new("Prepare shaders now").size(13.5)).min_size(vec2(0.0, 30.0))).clicked() {
                    app.start_prepare();
                }
            });
            let mut stop = false;
            if let Some((WorkKind::Prepare, t)) = &self.work {
                let lines = t.last_lines(400);
                let ph = runner::phase(&lines);
                let secs = t.started.elapsed().as_secs();
                let text = match (t.status(), &ph) {
                    (Status::Running, Phase::Translating) => format!("Translating the title's shaders, {}:{:02}  (a few minutes, once per build)", secs / 60, secs % 60),
                    (Status::Running, Phase::Compiling) => format!("Compiling the pipelines earlier runs drew with, {}:{:02}", secs / 60, secs % 60),
                    (Status::Running, _) => format!("Starting, {}:{:02}", secs / 60, secs % 60),
                    (_, Phase::Refused(why)) => why.clone(),
                    (Status::Exited(Some(0)), _) => "Prepared. The next Play starts without waiting.".into(),
                    (Status::Exited(c), _) => format!("The prepare ended with code {}.", c.unwrap_or(-1)),
                    (Status::Failed(e), _) => e,
                };
                ui.add_space(4.0);
                if t.running() {
                    theme::progress(ui, None, &text);
                    if theme::button(ui, "Stop the prepare").clicked() {
                        stop = true;
                    }
                } else {
                    ui.label(RichText::new(text).size(12.5).color(DIM));
                }
                output_box(ui, &lines, 160.0, "prep-out");
            }
            if stop {
                if let Some((_, t)) = &mut self.work {
                    t.stop();
                }
            }
        });

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if !self.prefs.setup_done {
                if theme::accent_button(ui, "Done: go to Play").clicked() {
                    self.prefs.setup_done = true;
                    self.save_prefs();
                    self.page = Page::Play;
                }
                ui.label(RichText::new("You can come back to this list at any time.").size(12.0).color(FAINT));
            }
        });
    }
}

// ---- Logs ------------------------------------------------------------------------------

impl App {
    fn page_logs(&mut self, ui: &mut Ui) {
        theme::page_title(ui, "Logs", "The run's log as it is written, colour codes taken out.");
        theme::card(ui, |ui| {
            theme::card_title(ui, "Live numbers", "From the newest F3 panel line in the log.");
            self.readout(ui);
        });
        ui.add_space(10.0);
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                let lv = system::local_victory();
                for (label, dir) in [("Logs folder", "logs"), ("Probes", "probes"), ("Captures", "captures")] {
                    if theme::button(ui, label).clicked() {
                        let p = lv.join(dir);
                        let _ = std::fs::create_dir_all(&p);
                        system::open(&p);
                    }
                }
                if let Some(p) = self.tail.path.clone() {
                    if theme::button(ui, "Open this log").clicked() {
                        system::open(&p);
                    }
                    if theme::button(ui, "Copy").on_hover_text("The lines shown, to the clipboard").clicked() {
                        ui.ctx().copy_text(self.tail.lines.join("\r\n"));
                        self.toast("Copied.", State::Ok);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let name = self.tail.path.as_ref().and_then(|p| p.file_name()).map_or("no log yet".into(), |n| n.to_string_lossy().into_owned());
                ui.label(RichText::new(name).strong().color(TEXT));
                if self.tail.size > 0 {
                    ui.label(RichText::new(format!("{:.1} MB", self.tail.size as f64 / 1048576.0)).size(12.0).color(FAINT));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::toggle(ui, &mut self.follow);
                    ui.label(RichText::new("Follow").size(12.5).color(DIM));
                    ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Filter").desired_width(200.0));
                });
            });
            ui.add_space(4.0);
            let f = self.filter.to_ascii_lowercase();
            let lines: Vec<&String> =
                if f.is_empty() { self.tail.lines.iter().collect() } else { self.tail.lines.iter().filter(|l| l.to_ascii_lowercase().contains(&f)).collect() };
            egui::Frame::new().fill(FIELD).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let row = 16.0;
                egui::ScrollArea::both()
                    .id_salt("log")
                    .max_height(460.0)
                    .min_scrolled_height(460.0)
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.follow)
                    .show_rows(ui, row, lines.len(), |ui, range| {
                        for l in &lines[range] {
                            ui.add(egui::Label::new(RichText::new(l.as_str()).monospace().size(12.0).color(line_colour(l))).extend());
                        }
                    });
            });
            if self.tail.lines.is_empty() {
                ui.label(RichText::new("Each run writes a log to %LOCALAPPDATA%\\victory\\logs (foxhound-<date>-<time>.log).").size(12.0).color(FAINT));
            }
        });
    }
}
