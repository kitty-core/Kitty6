//! What the Play button (and the shader prepare) runs: `scripts\kitty6.ps1`
//! with arguments from the settings, in Windows PowerShell.
//!
//! The script takes its switches as a hashtable (`-More @{...}`), which
//! `-File` cannot pass, so the launcher uses `-Command "& '<script>' ..."`,
//! and ends it with `exit $LASTEXITCODE` so that the run's exit code (the
//! layer's) is PowerShell's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::settings::{self, Choices, Console, Fps, Prefs, Res, SettingsFile};

/// One start of the script.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPlan {
    pub script: PathBuf,
    /// The script's own arguments, PowerShell tokens (`-SeriesX`, `-Dlss`, `quality`, ...).
    pub args: Vec<String>,
    /// `-More`: switches added or overridden (an empty value takes one away).
    pub more: BTreeMap<String, String>,
}

/// What the run needs to know besides the settings.
pub struct Context<'a> {
    pub repo: &'a Path,
    /// The title's executable or folder; `None`: kitty6.ps1 finds it beside the repository.
    pub exe: Option<&'a Path>,
    /// The file names of every mods\*.k6mod.
    pub mods: &'a [String],
    /// victory-settings.txt, for the in-game menu (`VICTORY_MENU_FILE`).
    pub settings_path: &'a Path,
    /// The bindings file, when mouse and keyboard is on.
    pub bindings: Option<&'a Path>,
}

/// The plan for a run (`prepare_only`: the script's `-PrepareOnly`, the
/// shaders and pipelines of exactly that run, without starting it).
pub fn plan(file: &SettingsFile, prefs: &Prefs, cx: &Context, prepare_only: bool) -> RunPlan {
    let c = Choices::from_file(file);
    let mut args: Vec<String> = Vec::new();
    let mut more: BTreeMap<String, String> = BTreeMap::new();
    let flag = |a: &mut Vec<String>, s: &str| a.push(s.to_owned());

    if let Some(exe) = cx.exe {
        flag(&mut args, "-Exe");
        args.push(ps_quote(&exe.to_string_lossy()));
    }
    flag(&mut args, "-Build");
    flag(&mut args, if prefs.build == "release" { "release" } else { "diag" });
    if c.console == Console::SeriesX {
        flag(&mut args, "-SeriesX");
    }
    flag(&mut args, "-Dlss");
    args.push(c.dlss.clone());
    if c.framegen_on() {
        flag(&mut args, "-FrameGen");
    }
    match c.fps {
        Fps::None => {}
        Fps::Title30 => flag(&mut args, "-Cap"),
        Fps::Limit(n) => {
            flag(&mut args, "-Fps");
            args.push(n.clamp(1, 1000).to_string());
        }
    }
    if !c.panel {
        flag(&mut args, "-NoPanel");
    }

    // Every switch of the file goes with the run: what the F1 menu or the
    // extra switches list saved (the script applies the file too, once it
    // reads it; the same values either way).
    for (k, v) in file.entries() {
        if settings::is_switch(&k) && !k.starts_with("VICTORY_MENU_") && k != settings::PANEL {
            more.insert(k, v);
        }
    }
    // The Series X picture (kitty6.ps1 has no -Res: play-foxhound's own switches for it).
    if c.console == Console::SeriesX {
        match c.res {
            Res::R1440 => {}
            Res::R1080To1440 => drop(more.insert("VICTORY_RENDER_1080P".into(), "1".into())),
            Res::R4k => drop(more.insert("VICTORY_NATIVE_1440P".into(), "0".into())),
        }
    }
    if !prefs.probe {
        more.insert("VICTORY_PROBE".into(), String::new());
    }
    if c.panel && !prefs.panel_log {
        more.insert("K6_PANEL_LOG".into(), String::new());
    }
    // Some mods off: the script's own list left out, the ones on named.
    let on: Vec<&String> = cx.mods.iter().filter(|m| !prefs.mods_off.contains(m)).collect();
    if on.len() < cx.mods.len() {
        flag(&mut args, "-NoMods");
        if !on.is_empty() {
            let list: Vec<String> = on.iter().map(|m| cx.repo.join("mods").join(m).to_string_lossy().into_owned()).collect();
            more.insert("VICTORY_MODS".into(), list.join(";"));
        }
    }
    if c.mnk {
        if let Some(b) = cx.bindings {
            more.entry(settings::MNK_BINDINGS.into()).or_insert_with(|| b.to_string_lossy().into_owned());
        }
    }
    more.insert("VICTORY_MENU_FILE".into(), cx.settings_path.to_string_lossy().into_owned());
    if prepare_only {
        flag(&mut args, "-PrepareOnly");
    }
    RunPlan { script: cx.repo.join("scripts").join("kitty6.ps1"), args, more }
}

/// A PowerShell string literal: single quotes, a quote inside doubled.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

impl RunPlan {
    /// The text after `-Command`. No double quotes anywhere in it (Windows'
    /// argument quoting would have to escape them), so values that hold one
    /// lose it.
    pub fn command(&self) -> String {
        let mut s = String::from("[Console]::OutputEncoding = [Text.Encoding]::UTF8; & ");
        s.push_str(&ps_quote(&self.script.to_string_lossy()));
        for a in &self.args {
            s.push(' ');
            s.push_str(a);
        }
        if !self.more.is_empty() {
            s.push_str(" -More @{");
            let pairs: Vec<String> =
                self.more.iter().map(|(k, v)| format!("{}={}", ps_quote(k), ps_quote(&v.replace('"', "")))).collect();
            s.push_str(&pairs.join("; "));
            s.push('}');
        }
        s.push_str("; exit [int]$LASTEXITCODE");
        s.replace('"', "")
    }

    /// `powershell.exe`'s arguments.
    pub fn powershell_args(&self) -> Vec<String> {
        vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-Command".into(), self.command()]
    }

    /// The command as one would type it, for the Play page and --selftest.
    pub fn display(&self) -> String {
        format!("powershell -NoProfile -ExecutionPolicy Bypass -Command \"{}\"", self.command())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx<'a>(repo: &'a Path, mods: &'a [String], exe: Option<&'a Path>) -> Context<'a> {
        Context { repo, exe, mods, settings_path: Path::new(r"C:\fern\Kitty6\victory-settings.txt"), bindings: None }
    }

    #[test]
    fn defaults_are_kitty6_ps1_defaults() {
        let repo = Path::new(r"C:\fern\Kitty6");
        let mods = vec!["kitty6.k6mod".to_owned()];
        let p = plan(&SettingsFile::default(), &Prefs::default(), &cx(repo, &mods, None), false);
        assert_eq!(p.args, ["-Build", "diag", "-Dlss", "off"]);
        assert_eq!(p.more.keys().collect::<Vec<_>>(), ["VICTORY_MENU_FILE"]);
        assert_eq!(p.script, repo.join("scripts").join("kitty6.ps1"));
        let cmd = p.command();
        assert!(cmd.contains(r"& 'C:\fern\Kitty6\scripts\kitty6.ps1' -Build diag -Dlss off -More @{'VICTORY_MENU_FILE'="));
        assert!(cmd.ends_with("; exit [int]$LASTEXITCODE"));
        assert!(!cmd.contains('"'));
    }

    #[test]
    fn every_setting_becomes_an_argument() {
        let repo = Path::new(r"C:\fern\Kitty6");
        let mods = vec!["a.k6mod".to_owned(), "b.k6mod".to_owned()];
        let mut f = SettingsFile::default();
        Choices {
            console: Console::SeriesX,
            res: Res::R1080To1440,
            dlss: "quality".into(),
            framegen: 2,
            fps: Fps::Limit(60),
            panel: false,
            trim_cache_s: Some(30),
            hard_working_set: true,
            mnk: false,
            mouse_capture: false,
            dev_preset: false,
        }
        .apply(&mut f);
        f.set("VICTORY_AMBIENT", "0.5");
        f.set("VICTORY_BVH_BUILDER", "");
        let prefs = Prefs { build: "release".into(), mods_off: vec!["b.k6mod".into()], probe: false, ..Prefs::default() };
        let exe = Path::new(r"D:\Fern's games\game_scarlett_master.exe");
        let p = plan(&f, &prefs, &cx(repo, &mods, Some(exe)), true);
        assert_eq!(
            p.args,
            [
                "-Exe",
                r"'D:\Fern''s games\game_scarlett_master.exe'",
                "-Build",
                "release",
                "-SeriesX",
                "-Dlss",
                "quality",
                "-FrameGen",
                "-Fps",
                "60",
                "-NoPanel",
                "-NoMods",
                "-PrepareOnly"
            ]
        );
        let get = |k: &str| p.more.get(k).map(String::as_str);
        assert_eq!(get("VICTORY_RENDER_1080P"), Some("1"));
        assert_eq!(get("K6_TRIM_DRIVER_CACHE_S"), Some("30"));
        assert_eq!(get("K6_HARD_WORKING_SET"), Some("1"));
        assert_eq!(get("VICTORY_AMBIENT"), Some("0.5"));
        assert_eq!(get("VICTORY_BVH_BUILDER"), Some(""));
        assert_eq!(get("VICTORY_PROBE"), Some(""));
        assert_eq!(get("VICTORY_MODS"), Some(r"C:\fern\Kitty6\mods\a.k6mod"));
        assert_eq!(get("VICTORY_PANEL"), None, "-NoPanel does it");
        assert!(!p.more.keys().any(|k| k.starts_with("VICTORY_MENU_") && k != "VICTORY_MENU_FILE"));
        let cmd = p.command();
        assert!(cmd.contains("'VICTORY_BVH_BUILDER'=''"));
        assert!(cmd.contains("-FrameGen -Fps 60 -NoPanel -NoMods -PrepareOnly -More @{"));
    }

    #[test]
    fn caps_frame_generation_and_mods() {
        let repo = Path::new(r"C:\fern\Kitty6");
        let mods = vec!["a.k6mod".to_owned()];
        let mut f = SettingsFile::default();
        // Frame generation without DLSS is not asked; 30 fps is the title's own (-Cap); 4K turns 1440p off.
        f.set(settings::MENU_FRAMEGEN, "2");
        f.set(settings::MENU_FPS, "30");
        f.set(settings::MENU_CONSOLE, "series-x");
        f.set(settings::MENU_RES, "4k");
        let prefs = Prefs { mods_off: vec!["a.k6mod".into()], ..Prefs::default() };
        let p = plan(&f, &prefs, &cx(repo, &mods, None), false);
        assert!(!p.args.contains(&"-FrameGen".to_owned()));
        assert!(p.args.contains(&"-Cap".to_owned()));
        assert!(p.args.contains(&"-NoMods".to_owned()));
        assert_eq!(p.more.get("VICTORY_MODS"), None);
        assert_eq!(p.more.get("VICTORY_NATIVE_1440P").map(String::as_str), Some("0"));
        // Series S ignores the Series X picture.
        f.set(settings::MENU_CONSOLE, "series-s");
        let p = plan(&f, &prefs, &cx(repo, &mods, None), false);
        assert_eq!(p.more.get("VICTORY_NATIVE_1440P"), None);
        assert!(!p.args.contains(&"-SeriesX".to_owned()));
    }

    #[test]
    fn quotes_are_safe() {
        assert_eq!(ps_quote("it's"), "'it''s'");
        let p = RunPlan {
            script: PathBuf::from(r"C:\x\kitty6.ps1"),
            args: vec![],
            more: [("K6_X".to_owned(), "a\"b'c".to_owned())].into_iter().collect(),
        };
        assert!(p.command().contains("'K6_X'='ab''c'"));
        assert_eq!(p.powershell_args()[..4], ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"]);
    }

    #[test]
    fn mouse_and_keyboard_names_the_bindings_file() {
        let repo = Path::new(r"C:\fern\Kitty6");
        let mut f = SettingsFile::default();
        f.set(settings::MNK, "1");
        let b = Path::new(r"C:\fern\AppData\Local\victory\bindings.ini");
        let c = Context { bindings: Some(b), ..cx(repo, &[], None) };
        let p = plan(&f, &Prefs::default(), &c, false);
        assert_eq!(p.more.get("VICTORY_MNK").map(String::as_str), Some("1"));
        assert_eq!(p.more.get("VICTORY_MNK_BINDINGS").map(String::as_str), Some(b.to_str().unwrap()));
    }
}
