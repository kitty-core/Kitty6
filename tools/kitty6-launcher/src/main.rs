#![allow(dead_code)]
//! Kitty6's launcher: first-time setup, settings, mouse and keyboard
//! controls, play and logs, in one window.
//!
//!   kitty6-launcher                the window
//!   kitty6-launcher --repo <dir>   the repository, when not found from where the program is
//!   kitty6-launcher --selftest     loads the settings, runs the checks and prints them and the
//!                                  command Play would run, then exits (starts nothing)
//!   kitty6-launcher --screenshot <file.png> [--size WxH] [--scale 1.25] [--page setup]
//!                                  draws one page at that size (pixels) and display scale, saves
//!                                  it, then exits; the window stays off the screen and unfocused
//!   kitty6-launcher --mark-png <file.png> [--px 512] [--tile] [--svg <file>]
//!                                  the Kitty6 mark as a PNG (`--tile`: as the window icon)
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod args;
mod bindings;
mod download;
mod logs;
mod mark;
mod runner;
mod settings;
mod system;
mod theme;

use std::path::PathBuf;

const USAGE: &str = "kitty6-launcher [--repo <dir>] [--selftest]\n\
    kitty6-launcher --screenshot <file.png> [--size WxH] [--scale 1.25] [--page play|settings|controls|setup|logs] [--scroll <points>]\n\
    kitty6-launcher --mark-png <file.png> [--px 512] [--tile] [--svg <file>]";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut repo_arg: Option<PathBuf> = None;
    let mut selftest = false;
    let mut shot: Option<app::Shot> = None;
    let mut shot_size = [1366u32, 768];
    let mut shot_scale = 1.0f32;
    let mut shot_page = app::Page::Play;
    let mut shot_scroll = 0.0f32;
    let mut mark_png: Option<PathBuf> = None;
    let mut mark_px = 512u32;
    let mut mark_tile = false;
    let mut mark_svg: Option<PathBuf> = None;
    let bad = |msg: String| -> ! {
        attach_console();
        eprintln!("{msg}\n{USAGE}");
        std::process::exit(2);
    };
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().unwrap_or_else(|| bad(format!("{a} needs a value")));
        match a.as_str() {
            "--selftest" => selftest = true,
            "--repo" => repo_arg = Some(PathBuf::from(value())),
            "--screenshot" => shot = Some(app::Shot::new(PathBuf::from(value()))),
            "--size" => {
                let v = value();
                let wh: Vec<u32> = v.split(['x', 'X']).filter_map(|n| n.trim().parse().ok()).collect();
                match wh[..] {
                    [w, h] if w >= 320 && h >= 240 => shot_size = [w, h],
                    _ => bad(format!("--size {v}: give it as WxH, such as 1366x768")),
                }
            }
            "--scale" => {
                let v = value();
                shot_scale = v.parse().ok().filter(|s: &f32| (0.5..=4.0).contains(s)).unwrap_or_else(|| bad(format!("--scale {v}")));
            }
            "--page" => {
                let v = value();
                shot_page = app::Page::from_name(&v).unwrap_or_else(|| bad(format!("--page {v}")));
            }
            "--scroll" => {
                let v = value();
                shot_scroll = v.parse().ok().filter(|s: &f32| *s >= 0.0).unwrap_or_else(|| bad(format!("--scroll {v}")));
            }
            "--mark-png" => mark_png = Some(PathBuf::from(value())),
            "--px" => {
                let v = value();
                mark_px = v.parse().ok().filter(|p| (8..=4096).contains(p)).unwrap_or_else(|| bad(format!("--px {v}")));
            }
            "--tile" => mark_tile = true,
            "--svg" => mark_svg = Some(PathBuf::from(value())),
            "-h" | "--help" => {
                attach_console();
                println!("{USAGE}");
                return;
            }
            other => bad(format!("unknown argument {other}")),
        }
    }
    if let Some(out) = mark_png {
        attach_console();
        let svg = match &mark_svg {
            Some(p) => std::fs::read(p).unwrap_or_else(|e| bad(format!("{}: {e}", p.display()))),
            None => mark::SVG.to_vec(),
        };
        match mark::save_png(&svg, mark_px, mark_tile, &out) {
            Ok(()) => println!("{}", out.display()),
            Err(e) => {
                eprintln!("the mark could not be drawn: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let repo = system::find_repo(repo_arg.as_deref());
    if selftest {
        attach_console();
        std::process::exit(self_test(repo));
    }
    if let Some(mut shot) = shot {
        attach_console();
        let Some(repo) = repo else { bad("--screenshot: the repository was not found".into()) };
        shot.size = shot_size;
        shot.scale = shot_scale;
        shot.page = shot_page;
        shot.scroll = shot_scroll;
        std::process::exit(run_screenshot(repo, shot));
    }
    let Some(repo) = repo else {
        rfd::MessageDialog::new()
            .set_title("Kitty6")
            .set_description(
                "The Kitty6 repository was not found (the folder with scripts\\kitty6.ps1).\n\n\
                 Build and start the launcher from inside the repository, or give it with --repo <folder>.",
            )
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    };
    // Before eframe makes the program DPI aware, Windows reports the screen in the same
    // points egui uses: the default size and the remembered place are checked against it.
    let work = screen::work_area();
    let min = [880.0f32.min(work[2] - 16.0), 560.0f32.min(work[3] - 40.0)];
    let default = [1180.0f32.min(work[2] - 64.0).max(min[0]), 720.0f32.min(work[3] - 72.0).max(min[1])];
    let saved = settings::window_of(&settings::SettingsFile::load(&system::prefs_path()).unwrap_or_default());
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Kitty6")
        .with_min_inner_size(min)
        .with_icon(std::sync::Arc::new(mark::icon()));
    let mut centered = true;
    match saved.filter(|r| screen::on_screen(*r)) {
        Some([x, y, w, h]) => {
            viewport = viewport.with_position([x, y]).with_inner_size([w.max(min[0]), h.max(min[1])]);
            centered = false;
        }
        None => viewport = viewport.with_inner_size(default),
    }
    let options = eframe::NativeOptions { viewport, centered, ..Default::default() };
    if let Err(e) = eframe::run_native("Kitty6", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, repo, None))))) {
        rfd::MessageDialog::new().set_title("Kitty6").set_description(format!("The window could not open: {e}")).show();
    }
}

/// --screenshot: draws one page in a window off the screen that never takes the focus,
/// saves it and exits. Starts nothing and writes no settings.
fn run_screenshot(repo: PathBuf, shot: app::Shot) -> i32 {
    let done = shot.done.clone();
    let out = shot.out.clone();
    let [w, h] = shot.size;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Kitty6 screenshot")
            .with_inner_size([w as f32, h as f32])
            .with_position([-32000.0, -32000.0])
            .with_decorations(false)
            .with_active(false)
            .with_taskbar(false),
        centered: false,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Kitty6 screenshot", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, repo, Some(shot)))))) {
        eprintln!("the window could not open: {e}");
        return 1;
    }
    match done.lock().unwrap().take() {
        Some(Ok(text)) => {
            println!("{text}");
            0
        }
        Some(Err(e)) => {
            eprintln!("{}: {e}", out.display());
            1
        }
        None => {
            eprintln!("{}: the window closed before the screenshot", out.display());
            1
        }
    }
}

/// The screen as Windows gives it to a program that is not DPI aware (in points).
mod screen {
    #[cfg(windows)]
    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[cfg(windows)]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, uiparam: u32, pvparam: *mut core::ffi::c_void, winini: u32) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
    }

    /// The primary screen less the taskbar: x, y, width, height.
    pub fn work_area() -> [f32; 4] {
        #[cfg(windows)]
        {
            let mut r = Rect::default();
            // SAFETY: SPI_GETWORKAREA fills the RECT it is given.
            let ok = unsafe { SystemParametersInfoW(0x0030, 0, (&mut r as *mut Rect).cast(), 0) };
            if ok != 0 && r.right > r.left && r.bottom > r.top {
                return [r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
            }
        }
        [0.0, 0.0, 1366.0, 728.0]
    }

    /// Whether a remembered window (x, y, width, height) still has its title bar on a screen.
    pub fn on_screen(r: [f32; 4]) -> bool {
        #[cfg(windows)]
        {
            // SAFETY: plain reads (SM_XVIRTUALSCREEN .. SM_CYVIRTUALSCREEN).
            let (x, y, w, h) = unsafe { (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)) };
            if w > 0 && h > 0 {
                let (l, t, rt, b) = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
                let (cx, cy) = (r[0] + r[2].min(240.0) / 2.0, r[1] + 12.0);
                return cx >= l && cx <= rt - 40.0 && cy >= t && cy <= b - 40.0 && r[2] <= (w as f32) * 1.05 && r[3] <= (h as f32) * 1.05;
            }
        }
        let _ = r;
        false
    }
}

/// Output for --selftest and --help when started from a console (the program has no console of its own).
fn attach_console() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        // SAFETY: a plain call; ATTACH_PARENT_PROCESS.
        unsafe { AttachConsole(u32::MAX) };
    }
}

/// Everything the window would show at its start, printed. Starts nothing.
fn self_test(repo: Option<PathBuf>) -> i32 {
    let Some(repo) = repo else {
        println!("repository     NOT FOUND (no scripts\\kitty6.ps1 above this program or the current folder)");
        return 1;
    };
    println!("repository     {}", repo.display());
    let sp = system::settings_path(&repo);
    let file = match settings::SettingsFile::load(&sp) {
        Ok(f) => f,
        Err(e) => {
            println!("settings       cannot read {}: {e}", sp.display());
            return 1;
        }
    };
    println!("settings       {} ({})", sp.display(), if sp.exists() { "found" } else { "not written yet: defaults" });
    let c = settings::Choices::from_file(&file);
    println!(
        "choices        console={:?} res={} dlss={} framegen={} fps={} panel={} trim={:?} hard_ws={} mnk={} capture={}",
        c.console,
        c.res.key(),
        c.dlss,
        c.framegen,
        c.fps.label(),
        c.panel,
        c.trim_cache_s,
        c.hard_working_set,
        c.mnk,
        c.mouse_capture
    );
    let extra = settings::extra_switches(&file);
    let extra_text =
        if extra.is_empty() { "none".to_owned() } else { extra.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ") };
    println!("extra switches {extra_text}");
    let pp = system::prefs_path();
    let prefs = settings::Prefs::from_file(&settings::SettingsFile::load(&pp).unwrap_or_default());
    println!(
        "launcher prefs {} build={} probe={} panel_log={} lossless={} mods_off={:?}",
        pp.display(),
        prefs.build,
        prefs.probe,
        prefs.panel_log,
        prefs.lossless,
        prefs.mods_off
    );
    let game = system::find_game(&repo, &prefs.game_exe);
    println!("title          {game:?}");
    for b in ["diag", "release"] {
        match system::victory_build(&repo, b) {
            Some((p, t)) => println!("victory {b:<7}{} (built {})", p.display(), system::ago(t)),
            None => println!("victory {b:<7}not built"),
        }
    }
    println!("cargo          {}", system::cargo_version().unwrap_or_else(|| "not found".into()));
    let sl = system::streamline_dir(&prefs.streamline_dir);
    println!("streamline     {} ({})", sl.display(), if system::has_streamline(&sl) { "found" } else { "missing" });
    for g in system::gpus() {
        println!("gpu            {} | driver {} | {} MB ({})", g.name, g.driver, g.vram_mb, g.source);
    }
    let (t, f) = system::memory();
    println!("ram            {} total, {} free", system::gb(t), system::gb(f));
    println!("gpu scheduling {:?}", system::hags());
    println!("page file      {:?}", system::page_file());
    println!("lossless       {:?}", system::lossless_scaling());
    println!("victory.exe    {}", if system::victory_running() { "running now" } else { "not running" });
    println!("prepared       {}", system::prepared_at(&prefs.build).map_or("never".into(), system::ago));
    let mods = system::mods(&repo);
    for (m, about) in &mods {
        println!("mod            {m}{} {about}", if prefs.mods_off.contains(m) { " (off)" } else { "" });
    }
    let bp = file.get(settings::MNK_BINDINGS).filter(|p| !p.is_empty()).map_or_else(system::default_bindings_path, PathBuf::from);
    let b = bindings::Bindings::load(&bp);
    println!("bindings       {} ({}), sensitivity {:.3}", bp.display(), if bp.exists() { "found" } else { "defaults" }, b.sensitivity());
    match logs::newest_log(&system::local_victory().join("logs")) {
        Some(l) => {
            let mut tail = logs::Tail::new();
            tail.refresh(Some(l.clone()));
            println!("newest log     {} ({} lines read)", l.display(), tail.lines.len());
            match tail.panel {
                Some(p) => println!(
                    "panel          fps {:.1}{} frame {:.1} ms, draws {}, RAM {:.1} GB, VRAM {:.1}/{:.1} GB at {}",
                    p.fps,
                    p.rendered.map_or(String::new(), |r| format!(" ({r:.1} rendered)")),
                    p.frame_ms,
                    p.draws,
                    p.ram_gb,
                    p.vram_gb,
                    p.vram_budget_gb,
                    p.at
                ),
                None => println!("panel          no panel line in it"),
            }
        }
        None => println!("newest log     none"),
    }
    let names: Vec<String> = mods.iter().map(|(n, _)| n.clone()).collect();
    let exe = match &game {
        system::Game::Found(p) => Some(p.clone()),
        _ => None,
    };
    let cx = args::Context { repo: &repo, exe: exe.as_deref(), mods: &names, settings_path: &sp, bindings: Some(&bp) };
    println!("play would run {}", args::plan(&file, &prefs, &cx, false).display());
    println!("prepare runs   {}", args::plan(&file, &prefs, &cx, true).display());
    println!("selftest       done (nothing was started)");
    0
}
