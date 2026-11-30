//! `victory-settings.txt` in the repository's folder: `NAME=value` lines and
//! `#` comments, the file the in-game F1 menu saves to as well. The
//! `VICTORY_MENU_...` lines are the launcher's choices (console, picture,
//! DLSS, frame generation, frame rate), which it turns into the script's
//! arguments; every other `VICTORY_...` or `K6_...` line is a switch, passed
//! to the run as it is (an empty value takes the switch away).
//!
//! Lines this launcher does not know (comments, other names, anything else)
//! are kept as they were when it saves.
//!
//! The launcher's own choices that have no place in that file (where the
//! title is, which build, which mods, Lossless Scaling) are kept in
//! `%LOCALAPPDATA%\victory\kitty6-launcher.txt`, in the same form.

use std::collections::BTreeMap;
use std::path::Path;

/// One line of a settings file.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// `NAME=value`. `raw` is the line as it was read, written back as long
    /// as the value is not changed.
    Entry { key: String, value: String, raw: Option<String> },
    /// A comment, a blank line, or anything else: kept as it is.
    Other(String),
}

/// A `NAME=value` file, lines kept in order.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsFile {
    lines: Vec<Line>,
    crlf: bool,
}

impl Default for SettingsFile {
    fn default() -> Self {
        SettingsFile { lines: Vec::new(), crlf: true }
    }
}

/// A name the file may hold: letters, digits and `_`.
pub fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A switch the run is given: `VICTORY_...` or `K6_...`, upper case.
pub fn is_switch(k: &str) -> bool {
    (k.starts_with("VICTORY_") || k.starts_with("K6_"))
        && k.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

impl SettingsFile {
    pub fn parse(text: &str) -> SettingsFile {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let crlf = text.contains("\r\n") || !text.contains('\n');
        let lines = text
            .lines()
            .map(|l| {
                let trimmed = l.trim_start();
                if trimmed.starts_with('#') {
                    return Line::Other(l.to_owned());
                }
                match l.split_once('=') {
                    Some((k, v)) if valid_key(k.trim()) => {
                        Line::Entry { key: k.trim().to_owned(), value: v.trim().to_owned(), raw: Some(l.to_owned()) }
                    }
                    _ => Line::Other(l.to_owned()),
                }
            })
            .collect();
        SettingsFile { lines, crlf }
    }

    /// The file at `path`; an empty one if there is none yet.
    pub fn load(path: &Path) -> std::io::Result<SettingsFile> {
        match std::fs::read_to_string(path) {
            Ok(t) => Ok(SettingsFile::parse(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SettingsFile::default()),
            Err(e) => Err(e),
        }
    }

    /// Written whole: to a file beside it first, then moved over it, so a
    /// reader (the F1 menu, the script) never sees half of it.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = path.with_extension("txt.part");
        std::fs::write(&part, self.render())?;
        std::fs::rename(&part, path)
    }

    /// The value of `key`: its last line, as the game reads it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|l| match l {
            Line::Entry { key: k, value, .. } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    /// `key` set to `value`: its last line changed (others of it dropped),
    /// or a new line at the end.
    pub fn set(&mut self, key: &str, value: &str) {
        let last = self.lines.iter().rposition(|l| matches!(l, Line::Entry { key: k, .. } if k == key));
        match last {
            Some(i) => {
                if let Line::Entry { value: v, raw, .. } = &mut self.lines[i] {
                    if v != value {
                        *v = value.to_owned();
                        *raw = None;
                    }
                }
                let mut at = 0;
                self.lines.retain(|l| {
                    let keep = at == i || !matches!(l, Line::Entry { key: k, .. } if k == key);
                    at += 1;
                    keep
                });
            }
            None => self.lines.push(Line::Entry { key: key.to_owned(), value: value.to_owned(), raw: None }),
        }
    }

    /// Every line of `key` taken out.
    pub fn remove(&mut self, key: &str) {
        self.lines.retain(|l| !matches!(l, Line::Entry { key: k, .. } if k == key));
    }

    /// `key` set to `value`, or taken out when `value` is `None`.
    pub fn put(&mut self, key: &str, value: Option<&str>) {
        match value {
            Some(v) => self.set(key, v),
            None => self.remove(key),
        }
    }

    /// The names and values, the last line of each name only, in file order.
    pub fn entries(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for l in &self.lines {
            if let Line::Entry { key, value, .. } = l {
                out.retain(|(k, _)| k != key);
                out.push((key.clone(), value.clone()));
            }
        }
        out
    }

    pub fn render(&self) -> String {
        let end = if self.crlf { "\r\n" } else { "\n" };
        let mut s = String::new();
        for l in &self.lines {
            match l {
                Line::Entry { raw: Some(raw), .. } => s.push_str(raw),
                Line::Entry { key, value, raw: None } => {
                    s.push_str(key);
                    s.push('=');
                    s.push_str(value);
                }
                Line::Other(t) => s.push_str(t),
            }
            s.push_str(end);
        }
        s
    }

    /// A comment line at the top, if the file has none yet (a new file).
    pub fn ensure_header(&mut self, header: &[&str]) {
        if self.lines.is_empty() {
            self.lines.extend(header.iter().map(|h| Line::Other(format!("# {h}"))));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The launcher's choices kept in victory-settings.txt.

pub const MENU_CONSOLE: &str = "VICTORY_MENU_CONSOLE";
pub const MENU_RES: &str = "VICTORY_MENU_RES";
pub const MENU_DLSS: &str = "VICTORY_MENU_DLSS";
pub const MENU_FRAMEGEN: &str = "VICTORY_MENU_FRAMEGEN";
pub const MENU_FPS: &str = "VICTORY_MENU_FPS";
pub const PANEL: &str = "VICTORY_PANEL";
pub const TRIM_CACHE: &str = "K6_TRIM_DRIVER_CACHE_S";
pub const HARD_WS: &str = "K6_HARD_WORKING_SET";
pub const MNK: &str = "VICTORY_MNK";
pub const MOUSE_CAPTURE: &str = "VICTORY_MOUSE_CAPTURE";
pub const MNK_BINDINGS: &str = "VICTORY_MNK_BINDINGS";
/// The dev test preset: the speed-ups under test on the dev branch, and the
/// transfer numbers in the log (`K6_XFER_STATS`). On together or off together.
pub const DEV_PRESET: [&str; 4] = ["K6_DELTA", "K6_LINE_PACK", "VICTORY_SUBMIT_SPLIT", "K6_XFER_STATS"];

/// The names the Settings and Controls pages show on their own; every other
/// switch is listed under "extra switches".
pub const MANAGED: [&str; 15] = [
    MENU_CONSOLE, MENU_RES, MENU_DLSS, MENU_FRAMEGEN, MENU_FPS, PANEL, TRIM_CACHE, HARD_WS, MNK, MOUSE_CAPTURE, MNK_BINDINGS,
    DEV_PRESET[0], DEV_PRESET[1], DEV_PRESET[2], DEV_PRESET[3],
];

pub const HEADER: [&str; 3] = [
    "Kitty6 settings: the launcher and the in-game F1 menu both read and write this file.",
    "VICTORY_MENU_... lines are launcher choices; other VICTORY_... and K6_... lines are switches",
    "given to the run (an empty value takes a switch away). Other lines are kept as they are.",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    SeriesS,
    SeriesX,
}

/// The Series X picture: play-foxhound.ps1's `-Res`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res {
    /// 2560x1440 output and scene (the image patched); the tested one.
    R1440,
    /// A 1920x1080 scene upscaled to 2560x1440 by the title.
    R1080To1440,
    /// The stock Series X output, 3840x2160.
    R4k,
}

impl Res {
    pub const ALL: [Res; 3] = [Res::R1440, Res::R1080To1440, Res::R4k];
    pub fn key(self) -> &'static str {
        match self {
            Res::R1440 => "1440",
            Res::R1080To1440 => "1080to1440",
            Res::R4k => "4k",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Res::R1440 => "1440p (2560x1440)",
            Res::R1080To1440 => "1080p to 1440p",
            Res::R4k => "4K (3840x2160, stock)",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Res::R1440 => "1440p",
            Res::R1080To1440 => "1080p to 1440p",
            Res::R4k => "4K",
        }
    }
    fn from_key(k: &str) -> Option<Res> {
        Res::ALL.into_iter().find(|r| r.key() == k)
    }
}

pub const DLSS_MODES: [&str; 5] = ["off", "dlaa", "quality", "balanced", "performance"];

pub fn dlss_label(mode: &str) -> &'static str {
    match mode {
        "dlaa" => "DLAA",
        "quality" => "Quality",
        "balanced" => "Balanced",
        "performance" => "Performance",
        _ => "Off",
    }
}

/// The frame rate limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fps {
    /// No limit (Kitty6's default): the title's 30 fps setting patched to "no limit".
    None,
    /// The title's own 30 fps.
    Title30,
    /// Frames begin every 1/n s.
    Limit(u32),
}

impl Fps {
    /// What `VICTORY_MENU_FPS` holds: 1000 is "none", as the F1 menu writes it.
    fn key(self) -> String {
        match self {
            Fps::None => "1000".into(),
            Fps::Title30 => "30".into(),
            Fps::Limit(n) => n.to_string(),
        }
    }
    fn from_key(k: &str) -> Option<Fps> {
        let n = k.trim().parse::<u32>().ok()?;
        Some(match n {
            0 => return None,
            30 => Fps::Title30,
            n if n >= 1000 => Fps::None,
            n => Fps::Limit(n),
        })
    }
    pub fn label(self) -> String {
        match self {
            Fps::None => "No limit".into(),
            Fps::Title30 => "30 fps (the title's)".into(),
            Fps::Limit(n) => format!("{n} fps"),
        }
    }
}

/// What the Settings and Controls pages edit in victory-settings.txt.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub console: Console,
    pub res: Res,
    pub dlss: String,
    /// 0: off; 2: two frames shown for each one rendered (a higher number
    /// saved by another menu is kept as it is).
    pub framegen: u32,
    pub fps: Fps,
    /// The F3 stats panel shown from the start.
    pub panel: bool,
    /// `K6_TRIM_DRIVER_CACHE_S`: every that many seconds; `None`: off.
    pub trim_cache_s: Option<u32>,
    pub hard_working_set: bool,
    pub mnk: bool,
    pub mouse_capture: bool,
    /// [`DEV_PRESET`]'s switches on.
    pub dev_preset: bool,
}

impl Default for Choices {
    /// Kitty6's defaults (scripts\kitty6.ps1): Series S, no DLSS, no frame rate limit, panel on.
    fn default() -> Self {
        Choices {
            console: Console::SeriesS,
            res: Res::R1440,
            dlss: "off".into(),
            framegen: 0,
            fps: Fps::None,
            panel: true,
            trim_cache_s: None,
            hard_working_set: false,
            mnk: true,
            mouse_capture: false,
            dev_preset: false,
        }
    }
}

fn on(v: Option<&str>) -> Option<bool> {
    v.map(|v| !v.is_empty() && v != "0")
}

impl Choices {
    pub fn from_file(f: &SettingsFile) -> Choices {
        let d = Choices::default();
        Choices {
            console: match f.get(MENU_CONSOLE) {
                Some("series-x") => Console::SeriesX,
                Some("series-s") => Console::SeriesS,
                _ => d.console,
            },
            res: f.get(MENU_RES).and_then(Res::from_key).unwrap_or(d.res),
            dlss: f.get(MENU_DLSS).filter(|m| DLSS_MODES.contains(m)).map_or(d.dlss, str::to_owned),
            framegen: f.get(MENU_FRAMEGEN).and_then(|v| v.parse::<u32>().ok()).map_or(0, |n| match n {
                0 => 0,
                1 => 2,
                n => n.min(6),
            }),
            fps: f.get(MENU_FPS).and_then(Fps::from_key).unwrap_or(d.fps),
            panel: on(f.get(PANEL)).unwrap_or(d.panel),
            trim_cache_s: f.get(TRIM_CACHE).and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0),
            hard_working_set: f.get(HARD_WS) == Some("1"),
            mnk: on(f.get(MNK)).unwrap_or(true),
            mouse_capture: on(f.get(MOUSE_CAPTURE)).unwrap_or(false),
            dev_preset: DEV_PRESET.iter().all(|k| on(f.get(k)) == Some(true)),
        }
    }

    /// Written into `f`; lines of other names are left alone.
    pub fn apply(&self, f: &mut SettingsFile) {
        f.set(MENU_CONSOLE, if self.console == Console::SeriesX { "series-x" } else { "series-s" });
        f.set(MENU_RES, self.res.key());
        f.set(MENU_DLSS, &self.dlss);
        f.set(MENU_FRAMEGEN, &self.framegen.to_string());
        f.set(MENU_FPS, &self.fps.key());
        f.set(PANEL, if self.panel { "1" } else { "0" });
        f.put(TRIM_CACHE, self.trim_cache_s.map(|s| s.to_string()).as_deref());
        f.put(HARD_WS, self.hard_working_set.then_some("1"));
        f.put(MNK, (!self.mnk).then_some("0"));
        f.put(MOUSE_CAPTURE, self.mouse_capture.then_some("1"));
        for k in DEV_PRESET {
            f.put(k, self.dev_preset.then_some("1"));
        }
    }

    pub fn framegen_on(&self) -> bool {
        self.framegen >= 2 && self.dlss != "off"
    }
}

/// The switches of the file the pages do not show on their own (the
/// "extra switches" list), in file order.
pub fn extra_switches(f: &SettingsFile) -> Vec<(String, String)> {
    f.entries().into_iter().filter(|(k, _)| is_switch(k) && !k.starts_with("VICTORY_MENU_") && !MANAGED.contains(&k.as_str())).collect()
}

/// The extra switches replaced by `list` (rows with a name that is no switch are left out).
pub fn set_extra_switches(f: &mut SettingsFile, list: &[(String, String)]) {
    for (k, _) in extra_switches(f) {
        if !list.iter().any(|(n, _)| *n == k) {
            f.remove(&k);
        }
    }
    for (k, v) in list {
        let k = k.trim();
        if is_switch(k) && !k.starts_with("VICTORY_MENU_") && !MANAGED.contains(&k) {
            f.set(k, v.trim());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The launcher's own choices, in %LOCALAPPDATA%\victory\kitty6-launcher.txt.

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// The title's executable (or its folder); empty: found as kitty6.ps1 finds it.
    pub game_exe: String,
    /// "diag" or "release".
    pub build: String,
    /// The file names of mods\*.k6mod that are off.
    pub mods_off: Vec<String>,
    /// The run probe (one CSV row a second).
    pub probe: bool,
    /// The F3 panel's numbers written to the log once an update (the Logs page reads them).
    pub panel_log: bool,
    /// Lossless Scaling started with the game.
    pub lossless: bool,
    /// The Streamline folder (its bin\x64), when not the default one.
    pub streamline_dir: String,
    /// The first-run checklist was gone through.
    pub setup_done: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            game_exe: String::new(),
            build: "diag".into(),
            mods_off: Vec::new(),
            probe: true,
            panel_log: true,
            lossless: false,
            streamline_dir: String::new(),
            setup_done: false,
        }
    }
}

impl Prefs {
    pub fn from_file(f: &SettingsFile) -> Prefs {
        let d = Prefs::default();
        let flag = |k: &str, d: bool| f.get(k).map_or(d, |v| v == "1");
        Prefs {
            game_exe: f.get("GAME_EXE").unwrap_or("").to_owned(),
            build: f.get("BUILD").filter(|b| *b == "diag" || *b == "release").map_or(d.build, str::to_owned),
            mods_off: f
                .get("MODS_OFF")
                .unwrap_or("")
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            probe: flag("PROBE", d.probe),
            panel_log: flag("PANEL_LOG", d.panel_log),
            lossless: flag("LOSSLESS", d.lossless),
            streamline_dir: f.get("STREAMLINE_DIR").unwrap_or("").to_owned(),
            setup_done: flag("SETUP_DONE", false),
        }
    }

    pub fn apply(&self, f: &mut SettingsFile) {
        let b = |v: bool| if v { "1" } else { "0" };
        f.ensure_header(&["Kitty6 launcher: its own choices (the shared ones are in victory-settings.txt)."]);
        f.set("GAME_EXE", &self.game_exe);
        f.set("BUILD", &self.build);
        f.set("MODS_OFF", &self.mods_off.join(";"));
        f.set("PROBE", b(self.probe));
        f.set("PANEL_LOG", b(self.panel_log));
        f.set("LOSSLESS", b(self.lossless));
        f.set("STREAMLINE_DIR", &self.streamline_dir);
        f.set("SETUP_DONE", b(self.setup_done));
    }
}

/// The launcher window's place and size between runs, in the launcher's own file
/// (`WINDOW=x y width height`, in points).
pub const WINDOW: &str = "WINDOW";

pub fn window_of(f: &SettingsFile) -> Option<[f32; 4]> {
    let v: Vec<f32> = f.get(WINDOW)?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    match v[..] {
        [x, y, w, h] if w >= 100.0 && h >= 100.0 && x.is_finite() && y.is_finite() && w < 20000.0 && h < 20000.0 => Some([x, y, w, h]),
        _ => None,
    }
}

pub fn set_window(f: &mut SettingsFile, r: [f32; 4]) {
    f.set(WINDOW, &format!("{} {} {} {}", r[0].round(), r[1].round(), r[2].round(), r[3].round()));
}

/// Values for a `BTreeMap` of switches, for printing.
pub fn describe(map: &BTreeMap<String, String>) -> String {
    map.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const F1: &str = "# Saved by the F1 menu\r\nVICTORY_MENU_FRAMEGEN=2\r\nVICTORY_MENU_CONSOLE=series-x\r\n\
                      VICTORY_MENU_DLSS=performance\r\nVICTORY_MENU_FPS=60\r\nVICTORY_BVH_BUILDER=\r\n\
                      some text that is no setting\r\n  VICTORY_AMBIENT = 0.5 \r\nlower_case=kept\r\n";

    #[test]
    fn unknown_lines_survive_a_save_unchanged() {
        let f = SettingsFile::parse(F1);
        assert_eq!(f.render(), F1);
        let mut g = f.clone();
        Choices::from_file(&f).apply(&mut g);
        let out = g.render();
        assert!(out.starts_with("# Saved by the F1 menu\r\n"));
        assert!(out.contains("some text that is no setting\r\n"));
        assert!(out.contains("  VICTORY_AMBIENT = 0.5 \r\n"), "untouched lines keep their spacing");
        assert!(out.contains("lower_case=kept\r\n"));
        assert!(out.contains("VICTORY_BVH_BUILDER=\r\n"));
        assert!(out.contains("VICTORY_MENU_DLSS=performance\r\n"));
    }

    #[test]
    fn the_last_line_of_a_name_counts_and_set_keeps_one() {
        let mut f = SettingsFile::parse("A=1\nB=2\nA=3\n");
        assert_eq!(f.get("A"), Some("3"));
        f.set("A", "4");
        assert_eq!(f.render(), "B=2\nA=4\n");
        f.set("C", "5");
        assert_eq!(f.render(), "B=2\nA=4\nC=5\n");
        f.remove("B");
        assert_eq!(f.render(), "A=4\nC=5\n");
    }

    #[test]
    fn a_new_file_is_written_with_crlf_and_a_header() {
        let mut f = SettingsFile::parse("");
        f.ensure_header(&HEADER);
        Choices::default().apply(&mut f);
        let out = f.render();
        assert!(out.starts_with("# Kitty6 settings"));
        assert!(out.contains("VICTORY_MENU_CONSOLE=series-s\r\nVICTORY_MENU_RES=1440\r\n"));
        assert!(out.contains("VICTORY_MENU_FPS=1000\r\n"));
        assert!(!out.contains("K6_TRIM_DRIVER_CACHE_S"), "off switches are not written");
        assert_eq!(Choices::from_file(&SettingsFile::parse(&out)), Choices::default());
    }

    #[test]
    fn choices_read_back() {
        let c = Choices::from_file(&SettingsFile::parse(F1));
        assert_eq!(c.console, Console::SeriesX);
        assert_eq!(c.dlss, "performance");
        assert_eq!(c.framegen, 2);
        assert_eq!(c.fps, Fps::Limit(60));
        assert!(c.framegen_on());
        let c2 = Choices {
            fps: Fps::Title30,
            trim_cache_s: Some(30),
            hard_working_set: true,
            res: Res::R4k,
            ..c.clone()
        };
        let mut f = SettingsFile::parse(F1);
        c2.apply(&mut f);
        assert_eq!(f.get(MENU_FPS), Some("30"));
        assert_eq!(f.get(TRIM_CACHE), Some("30"));
        assert_eq!(f.get(HARD_WS), Some("1"));
        assert_eq!(Choices::from_file(&f), c2);
        // Odd values fall back to the defaults.
        let odd = Choices::from_file(&SettingsFile::parse("VICTORY_MENU_DLSS=ultra\nVICTORY_MENU_FPS=x\nVICTORY_MENU_RES=8k\n"));
        assert_eq!((odd.dlss.as_str(), odd.fps, odd.res), ("off", Fps::None, Res::R1440));
    }

    #[test]
    fn extra_switches_are_the_unmanaged_ones() {
        let mut f = SettingsFile::parse(F1);
        f.set(TRIM_CACHE, "30");
        f.set("K6_MAX_STEP_MS", "0");
        let extra = extra_switches(&f);
        assert_eq!(
            extra,
            vec![
                ("VICTORY_BVH_BUILDER".to_owned(), String::new()),
                ("VICTORY_AMBIENT".to_owned(), "0.5".to_owned()),
                ("K6_MAX_STEP_MS".to_owned(), "0".to_owned())
            ]
        );
        set_extra_switches(
            &mut f,
            &[("VICTORY_AMBIENT".into(), "1".into()), ("K6_NEW".into(), "2".into()), ("bad name".into(), "x".into())],
        );
        assert_eq!(f.get("VICTORY_BVH_BUILDER"), None);
        assert_eq!(f.get("VICTORY_AMBIENT"), Some("1"));
        assert_eq!(f.get("K6_NEW"), Some("2"));
        assert_eq!(f.get("K6_MAX_STEP_MS"), None);
        assert_eq!(f.get(TRIM_CACHE), Some("30"), "managed switches are not touched");
        assert!(f.render().contains("lower_case=kept"));
    }

    #[test]
    fn prefs_round_trip() {
        let p = Prefs {
            game_exe: r"D:\Games\fern\game_scarlett_master.exe".into(),
            build: "release".into(),
            mods_off: vec!["a.k6mod".into(), "b.k6mod".into()],
            probe: false,
            panel_log: true,
            lossless: true,
            streamline_dir: String::new(),
            setup_done: true,
        };
        let mut f = SettingsFile::default();
        p.apply(&mut f);
        assert_eq!(Prefs::from_file(&SettingsFile::parse(&f.render())), p);
        assert_eq!(Prefs::from_file(&SettingsFile::default()), Prefs::default());
    }

    #[test]
    fn window_place_round_trip() {
        let mut f = SettingsFile::default();
        assert_eq!(window_of(&f), None);
        set_window(&mut f, [-1200.4, 80.0, 1180.0, 700.6]);
        let again = SettingsFile::parse(&f.render());
        assert_eq!(window_of(&again), Some([-1200.0, 80.0, 1180.0, 701.0]));
        // Prefs leave it alone, and it leaves them alone.
        let p = Prefs { setup_done: true, ..Prefs::default() };
        let mut g = again.clone();
        p.apply(&mut g);
        assert_eq!(window_of(&g), Some([-1200.0, 80.0, 1180.0, 701.0]));
        assert_eq!(Prefs::from_file(&g), p);
        for bad in ["", "1 2 3", "0 0 50 50", "a b c d", "0 0 NaN 600"] {
            assert_eq!(window_of(&SettingsFile::parse(&format!("WINDOW={bad}\n"))), None, "{bad}");
        }
    }
}
