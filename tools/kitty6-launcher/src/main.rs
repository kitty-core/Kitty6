#![allow(dead_code)]
//! Kitty6's launcher: first-time setup, settings, mouse and keyboard
//! controls, play and logs, in one window.
//!
//!   kitty6-launcher                the window
//!   kitty6-launcher --repo <dir>   the repository, when not found from where the program is
//!   kitty6-launcher --selftest     loads the settings, runs the checks and prints them and the
//!                                  command Play would run, then exits (starts nothing)
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod args;
mod bindings;
mod download;
mod logs;
mod runner;
mod settings;
mod system;
mod theme;

use std::path::PathBuf;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut repo_arg: Option<PathBuf> = None;
    let mut selftest = false;
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--selftest" => selftest = true,
            "--repo" => repo_arg = it.next().map(PathBuf::from),
            "-h" | "--help" => {
                attach_console();
                println!("kitty6-launcher [--repo <dir>] [--selftest]");
                return;
            }
            other => {
                attach_console();
                eprintln!("unknown argument {other} (--repo <dir>, --selftest)");
                std::process::exit(2);
            }
        }
    }
    let repo = system::find_repo(repo_arg.as_deref());
    if selftest {
        attach_console();
        std::process::exit(self_test(repo));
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
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Kitty6")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([980.0, 620.0])
            .with_icon(std::sync::Arc::new(theme::icon())),
        centered: true,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native("Kitty6", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, repo))))) {
        rfd::MessageDialog::new().set_title("Kitty6").set_description(format!("The window could not open: {e}")).show();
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
