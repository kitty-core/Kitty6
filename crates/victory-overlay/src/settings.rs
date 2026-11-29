//! The F1 settings: the launcher's choices and the player's switches,
//! written to `victory-settings.txt` (docs/settings-file.md), which
//! `scripts\kitty6.ps1` and the Kitty6 launcher read at every start.
//!
//! Ported in spirit from trustno1-coder/VIctory-NVIDIA's F1 menu
//! (`crates/victory-gpu/src/host/menu.rs`): its settings file rules, its
//! restart through a new console (`new_console`) and its input hand-over;
//! drawn by our overlay instead of its bitmap text.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::keynames::{BINDS, SENSITIVITY};
use crate::rows::{Act, Avail, Outcome, Row, Value};

/// A setting stepped through fixed values.
struct Item {
    var: &'static str,
    label: &'static str,
    group: &'static str,
    /// (value written, value shown); the first is the default.
    values: &'static [(&'static str, &'static str)],
    restart: bool,
    help: &'static str,
}

const ON_OFF: &[(&str, &str)] = &[("", "Off"), ("1", "On")];

#[rustfmt::skip]
const ITEMS: &[Item] = &[
    Item { var: "VICTORY_MENU_CONSOLE", label: "Console", group: "Picture", values: &[("series-s", "Series S (faster)"), ("series-x", "Series X")], restart: true, help: "Which console the game thinks it runs on: Series S renders less and runs faster here." },
    Item { var: "VICTORY_MENU_RES", label: "Series X picture", group: "Picture", values: &[("1440", "2560x1440"), ("1080to1440", "1080p to 1440p"), ("4k", "3840x2160")], restart: true, help: "Series X only: the size the game renders and shows." },
    Item { var: "VICTORY_MENU_DLSS", label: "DLSS", group: "Picture", values: &[("off", "Off"), ("dlaa", "DLAA (native)"), ("quality", "Quality"), ("balanced", "Balanced"), ("performance", "Performance"), ("ultraperformance", "Ultra performance")], restart: true, help: "NVIDIA DLSS in place of the game's upscaling (needs NVIDIA Streamline set up)." },
    Item { var: "VICTORY_DLSS_PRESET", label: "DLSS model", group: "Picture", values: &[("", "Default"), ("k", "K"), ("j", "J"), ("l", "L"), ("m", "M")], restart: true, help: "Which DLSS model. Default: NVIDIA's for the mode." },
    Item { var: "VICTORY_MENU_FRAMEGEN", label: "Frame generation", group: "Picture", values: &[("0", "Off"), ("2", "2x")], restart: true, help: "DLSS Frame Generation: two frames shown for each rendered (RTX 40 makes 2x at most). Needs DLSS on." },
    Item { var: "VICTORY_FULLSCREEN", label: "Fullscreen", group: "Picture", values: &[("", "Off (window)"), ("1", "On (keep shape)"), ("stretch", "On (stretch)")], restart: true, help: "Borderless fullscreen." },
    Item { var: "VICTORY_PANEL", label: "Stats panel (F3)", group: "Picture", values: &[("1", "On"), ("0", "Off")], restart: false, help: "The numbers panel in the corner (diagnostics builds). Changes at once." },
    Item { var: "VICTORY_MNK", label: "Mouse and keyboard", group: "Controls", values: &[("", "On"), ("0", "Off (old stand-in pad)")], restart: true, help: "Mouse and keyboard controls. Off: WASD, IJKL camera, Z/C triggers." },
    Item { var: "K6_MOUSE_INVERT_Y", label: "Invert mouse Y", group: "Controls", values: ON_OFF, restart: false, help: "Mouse up looks down. Changes at once." },
    Item { var: "VICTORY_IME_ENGLISH", label: "English keyboard layout", group: "Controls", values: ON_OFF, restart: true, help: "The window switches to US English while it has the focus." },
];

/// `VICTORY_MENU_FPS` presets (0: no limit).
const FPS: &[u32] = &[0, 30, 45, 60, 90, 120, 144];
const FPS_VAR: &str = "VICTORY_MENU_FPS";
const SENS_VAR: &str = "K6_MOUSE_SENSITIVITY";

/// Where the settings are saved: `VICTORY_MENU_FILE` (the scripts and the
/// launcher set it), else `victory-settings.txt` in the repository the
/// running exe was built in (`<repo>\target\<build>\victory.exe`).
pub(crate) fn settings_file() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("VICTORY_MENU_FILE").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(f));
    }
    let exe = std::env::current_exe().ok()?;
    let repo = exe.parent()?.parent()?.parent()?;
    Some(repo.join("victory-settings.txt"))
}

/// `NAME=value` lines of a settings file (the last of a name counts).
pub(crate) fn parse(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let k = k.trim();
            if is_name(k) {
                out.insert(k.to_owned(), v.trim().to_owned());
            }
        }
    }
    out
}

fn is_name(k: &str) -> bool {
    (k.starts_with("VICTORY_") || k.starts_with("K6_")) && k.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}

const HEADER: &[&str] = &[
    "# Kitty6 settings (docs/settings-file.md): NAME=value lines, '#' starts a comment line.",
    "# VICTORY_MENU_... lines are launcher choices; other VICTORY_... and K6_... lines are switches.",
    "# Written by the F1 menu and the launcher; an empty value means not set.",
];

/// The file's text with `changes` made: the comment block at the top
/// rewritten, changed names updated where they are (their last line), new
/// ones added at the end, every other line kept.
pub(crate) fn rewrite(old: &str, changes: &[(String, String)]) -> String {
    let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
    let top = lines.iter().take_while(|l| l.trim().is_empty() || l.trim_start().starts_with('#')).count();
    lines.drain(..top);
    for (k, v) in changes {
        let at = lines.iter().rposition(|l| l.split_once('=').is_some_and(|(n, _)| n.trim() == k) && !l.trim_start().starts_with('#'));
        match at {
            Some(i) => lines[i] = format!("{k}={v}"),
            None => lines.push(format!("{k}={v}")),
        }
    }
    let mut out = String::new();
    for l in HEADER.iter().map(|s| s.to_string()).chain(lines) {
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out
}

/// Starts `command_line` in a console window of its own (trustno1-coder's
/// `new_console`: a child given our handles wrote into the old launcher's pipe).
#[cfg(windows)]
fn new_console(command_line: &str) -> std::io::Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    let mut line: Vec<u16> = command_line.encode_utf16().chain(Some(0)).collect();
    // SAFETY: plain structs, zero is their empty value.
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    // SAFETY: as above.
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a writable terminated line; no handles inherited.
    let made = unsafe {
        CreateProcessW(
            std::ptr::null(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_NEW_CONSOLE,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut process,
        )
    };
    if made == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the handles CreateProcessW gave, closed once.
    unsafe {
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    Ok(())
}

#[cfg(not(windows))]
fn new_console(_: &str) -> std::io::Result<()> {
    Err(std::io::Error::other("Windows only"))
}

/// Sets a switch in this process (the input module reads the mouse and
/// keyboard ones again when [`crate::MNK_BINDINGS_CHANGED`] moves).
fn set_env(var: &str, value: &str) {
    // SAFETY: the environment is changed from the present thread only;
    // readers take it whole (`std::env::var`), as the F1 menu always did.
    unsafe {
        if value.is_empty() { std::env::remove_var(var) } else { std::env::set_var(var, value) }
    }
}

pub(crate) struct Settings {
    /// What each name holds now (as the menu shows it).
    values: HashMap<String, String>,
    /// What this start runs with.
    started: HashMap<String, String>,
    /// A key binding waiting for its key (index into `BINDS`).
    pub capture: Option<usize>,
    /// SAVE AND RESTART: when to start again.
    pub restart_at: Option<Instant>,
}

impl Settings {
    pub(crate) fn new() -> Settings {
        let file = settings_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default();
        let mut values = HashMap::new();
        let names = ITEMS.iter().map(|i| i.var).chain([FPS_VAR, SENS_VAR]).map(str::to_owned).chain(BINDS.iter().map(|b| format!("K6_BIND_{}", b.name)));
        for var in names {
            // The start's own value first (the scripts set the launcher's choices), then the file's.
            let v = std::env::var(&var).ok().or_else(|| file.get(&var).cloned()).unwrap_or_else(|| default(&var));
            values.insert(var, v);
        }
        Settings { started: values.clone(), values, capture: None, restart_at: None }
    }

    fn get(&self, var: &str) -> &str {
        self.values.get(var).map_or("", String::as_str)
    }

    fn changes(&self) -> Vec<(String, String)> {
        let mut c: Vec<(String, String)> =
            self.values.iter().filter(|(k, v)| self.started.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        c.sort();
        c
    }

    fn restart_changes(&self) -> usize {
        self.changes().iter().filter(|(k, _)| needs_restart(k)).count()
    }

    pub(crate) fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let streamline = std::env::var("K6_STREAMLINE_FOUND").ok();
        let series_x = self.get("VICTORY_MENU_CONSOLE") == "series-x";
        let dlss_on = !matches!(self.get("VICTORY_MENU_DLSS"), "" | "off");
        for item in ITEMS {
            if item.var == "VICTORY_MENU_RES" && !series_x {
                continue;
            }
            let v = self.get(item.var);
            let shown = item.values.iter().find(|(x, _)| *x == v).map_or_else(|| format!("{v} (custom)"), |(_, s)| (*s).to_owned());
            let mut row = Row::new(item.var, item.group, item.label, Value::Pick(shown)).help(item.help);
            row.restart = item.restart;
            row.changed = self.started.get(item.var).map(String::as_str) != Some(v);
            if item.var == "VICTORY_MENU_DLSS" && streamline.as_deref() == Some("0") && dlss_on {
                row.avail = Avail::Experimental("NVIDIA Streamline was not found at this start: DLSS stays off until it is set up".into());
            }
            if item.var == "VICTORY_MENU_FRAMEGEN" && self.get(item.var) == "2" && !dlss_on {
                row.avail = Avail::Experimental("frame generation needs DLSS on".into());
            }
            rows.push(row);
            if item.var == "VICTORY_FULLSCREEN" {
                rows.push(self.fps_row());
            }
            if item.var == "VICTORY_MNK" {
                let s = self.get(SENS_VAR).parse::<f32>().unwrap_or(SENSITIVITY);
                let mut row = Row::new(SENS_VAR, "Controls", "Mouse sensitivity", Value::Pick(format!("{s:.3}")))
                    .help("How far the camera turns per pixel the mouse moves. Changes at once. Shift steps ten times as far.");
                row.changed = self.started.get(SENS_VAR) != self.values.get(SENS_VAR);
                rows.push(row);
            }
        }
        for (i, b) in BINDS.iter().enumerate() {
            let var = format!("K6_BIND_{}", b.name);
            let v = self.get(&var);
            let shown = if self.capture == Some(i) {
                "press a key...".to_owned()
            } else if v.is_empty() {
                b.default.replace(',', "  ")
            } else if v.eq_ignore_ascii_case("NONE") {
                "none".to_owned()
            } else {
                v.replace(',', "  ")
            };
            let mut row = Row::new(var.clone(), "Key bindings", sentence(b.label), Value::Keys(shown))
                .help("Enter, then the key or mouse button to add (Enter again replaces the list). Delete puts the default back. Changes at once.");
            row.changed = self.started.get(&var).map(String::as_str) != Some(v);
            rows.push(row);
        }
        let changes = self.changes().len();
        let restart = self.restart_changes();
        let save = |id: &str, label: &str, button: &'static str, help: String| Row::new(id, "Save", label, Value::Button(button)).help(help);
        rows.push(save(
            "save",
            "Save",
            "Save",
            match changes {
                0 => "Nothing changed yet.".to_owned(),
                n => format!("{n} change(s) to save{}.", if restart > 0 { format!(", {restart} apply at the next start") } else { String::new() }),
            },
        ));
        rows.push(save(
            "restart",
            "Save and restart",
            "Restart",
            if std::env::var_os("VICTORY_MENU_PLAY").is_some() {
                "Saves, then starts the game again with the same options (a new window) and ends this run.".to_owned()
            } else {
                "Started without scripts\\kitty6.ps1: saves, and the game has to be started again by hand.".to_owned()
            },
        ));
        rows.push(save("undo", "Undo changes", "Undo", "Back to what this start runs with.".into()));
        rows.push(save("defaults", "Kitty6 defaults", "Defaults", "Every setting here to Kitty6's default (save to keep).".into()));
        rows.push(
            Row::new("file", "Save", "Settings file", Value::Info(settings_file().map_or("none".into(), |p| p.display().to_string())))
                .help("Shared with the Kitty6 launcher; docs/settings-file.md."),
        );
        rows
    }

    fn fps_row(&self) -> Row {
        let v: u32 = self.get(FPS_VAR).parse().unwrap_or(0);
        let shown = match v {
            0 | 1000 => "No limit".to_owned(),
            30 => "30 (the game's)".to_owned(),
            n if FPS.contains(&n) => n.to_string(),
            n => format!("{n} (custom)"),
        };
        let mut row = Row::new(FPS_VAR, "Picture", "Frame rate limit", Value::Pick(shown))
            .help("Frames a second at most (VICTORY_FRAME_INTERVAL_MS). Left and right step presets; Shift steps by 5 for a custom limit.");
        row.restart = true;
        row.changed = self.started.get(FPS_VAR) != self.values.get(FPS_VAR);
        row
    }

    /// Does `act` on a row; what it did.
    pub(crate) fn act(&mut self, id: &str, act: Act) -> Outcome {
        match (id, &act) {
            ("save", Act::Activate) => return self.save().map(|n| if n == 0 { "Nothing to save".into() } else { format!("Saved {n} change(s)") }),
            ("restart", Act::Activate) => return self.save_and_restart(),
            ("undo", Act::Activate) => {
                for (k, v) in self.started.clone() {
                    if self.values.get(&k) != Some(&v) {
                        self.set(&k, v);
                    }
                }
                return Ok("Changes undone".into());
            }
            ("defaults", Act::Activate) => {
                for k in self.values.keys().cloned().collect::<Vec<_>>() {
                    self.set(&k, default(&k));
                }
                return Ok("Kitty6 defaults (not saved yet)".into());
            }
            ("file", _) => return Err("this line only shows where the settings are saved".into()),
            _ => {}
        }
        if let Some(i) = BINDS.iter().position(|b| id == format!("K6_BIND_{}", b.name)) {
            return match act {
                Act::Activate => {
                    self.capture = Some(i);
                    Ok(format!("{}: press a key or mouse button (Esc cancels)", sentence(BINDS[i].label)))
                }
                Act::Delete => {
                    self.set(id, String::new());
                    Ok(format!("{}: default keys ({})", sentence(BINDS[i].label), BINDS[i].default))
                }
                _ => Err("Enter to bind a key, Delete for the default".into()),
            };
        }
        let step = match act {
            Act::Step(d, big) => (d, big),
            Act::Activate => (1, false),
            _ => return Err("left and right change it".into()),
        };
        if id == SENS_VAR {
            let s = self.get(SENS_VAR).parse::<f32>().unwrap_or(SENSITIVITY);
            let s = (s + step.0 as f32 * if step.1 { 0.05 } else { 0.005 }).clamp(0.01, 2.0);
            self.set(SENS_VAR, format!("{s:.3}"));
            return Ok(format!("Mouse sensitivity {s:.3}"));
        }
        if id == FPS_VAR {
            let v: u32 = self.get(FPS_VAR).parse().unwrap_or(0);
            let v = if v == 1000 { 0 } else { v };
            let next = if step.1 {
                (v as i32 + 5 * step.0).clamp(0, 500) as u32
            } else {
                let i = FPS.iter().position(|f| *f >= v).unwrap_or(0) as i32;
                let i = if FPS.get(i as usize) != Some(&v) && step.0 < 0 { i } else { i + step.0 };
                FPS[i.rem_euclid(FPS.len() as i32) as usize]
            };
            self.set(FPS_VAR, next.to_string());
            return Ok(format!("Frame rate limit: {} (at the next start)", if next == 0 { "none".into() } else { next.to_string() }));
        }
        let Some(item) = ITEMS.iter().find(|i| i.var == id) else { return Err("not a setting".into()) };
        let cur = item.values.iter().position(|(v, _)| *v == self.get(id)).map_or(-1, |i| i as i32);
        let next = (cur + step.0).rem_euclid(item.values.len() as i32) as usize;
        let (v, shown) = item.values[next];
        self.set(id, v.to_owned());
        Ok(format!("{}: {shown}{}", item.label, if item.restart { " (at the next start)" } else { "" }))
    }

    /// A binding's key, heard while [`Self::capture`] waits; Esc cancels.
    pub(crate) fn heard(&mut self, vk: u8) -> Option<Outcome> {
        let i = self.capture.take()?;
        let b = &BINDS[i];
        if vk == 0x1B {
            return Some(Ok(format!("{}: unchanged", sentence(b.label))));
        }
        let name = crate::keynames::name(vk);
        if crate::keynames::key(&name).is_none() {
            return Some(Err(format!("{name} can't be bound (F1, F3 and F4 are the overlay's and the panel's)")));
        }
        let var = format!("K6_BIND_{}", b.name);
        let cur = self.get(&var).to_owned();
        let cur = if cur.is_empty() { b.default.to_owned() } else { cur };
        let mut keys: Vec<String> = cur.split(',').map(|k| k.trim().to_owned()).filter(|k| !k.is_empty() && !k.eq_ignore_ascii_case("NONE")).collect();
        // A key already there: it becomes the only one.
        if keys.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            keys = vec![name.clone()];
        } else {
            keys.push(name.clone());
        }
        self.set(&var, keys.join(","));
        Some(Ok(format!("{}: {}", sentence(b.label), keys.join(", "))))
    }

    /// Sets a value, applying it at once where it can be.
    fn set(&mut self, var: &str, value: String) {
        let live = !needs_restart(var);
        if live {
            match var {
                "VICTORY_PANEL" => {
                    if let Some((_, show)) = crate::hooks::panel() {
                        show(value != "0");
                    }
                }
                _ if var.starts_with("K6_") => {
                    set_env(var, &value);
                    crate::MNK_BINDINGS_CHANGED.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
        }
        self.values.insert(var.to_owned(), value);
    }

    /// Writes the changes; how many.
    fn save(&mut self) -> Result<usize, String> {
        let changes = self.changes();
        let Some(path) = settings_file() else { return Err("no folder for the settings file".into()) };
        if changes.is_empty() && path.exists() {
            return Ok(0);
        }
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        match std::fs::write(&path, rewrite(&old, &changes)) {
            Ok(()) => {
                tracing::warn!(path = %path.display(), changes = changes.len(), "overlay: settings saved");
                // What is saved is what counts as "this start's" for the change marks, except restart ones.
                for (k, v) in &changes {
                    if !needs_restart(k) {
                        self.started.insert(k.clone(), v.clone());
                    }
                }
                Ok(changes.len())
            }
            Err(e) => Err(format!("could not write {}: {e}", path.display())),
        }
    }

    fn save_and_restart(&mut self) -> Outcome {
        let n = self.save()?;
        if std::env::var_os("VICTORY_MENU_PLAY").is_none() {
            return Err(format!("saved {n} change(s); started without scripts\\kitty6.ps1, so start the game again yourself"));
        }
        self.restart_at = Some(Instant::now() + Duration::from_millis(1500));
        Ok(format!("Saved {n} change(s). Restarting the game..."))
    }

    /// Runs a restart that is due: a new console starts the script again,
    /// then this process ends. An error if the console could not start.
    pub(crate) fn restart_if_due(&mut self) -> Option<Outcome> {
        let at = self.restart_at?;
        if Instant::now() < at {
            return None;
        }
        self.restart_at = None;
        let play = std::env::var("VICTORY_MENU_PLAY").unwrap_or_default().replace('\'', "''");
        let args = std::env::var("VICTORY_MENU_ARGS").unwrap_or_default();
        let command = format!(
            "Start-Sleep 3; & '{play}' {args}; if ($LASTEXITCODE) {{ Read-Host 'The start failed (see above). Press Enter to close this window' }}"
        );
        match new_console(&format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -Command \"{}\"", command.replace('"', "\\\""))) {
            Ok(()) => {
                tracing::warn!(command, "overlay: restarting");
                // Ended at once: an exit that unloads DLLs did not come back with
                // Streamline loaded (trustno1-coder's finding).
                #[cfg(windows)]
                // SAFETY: this process, nothing of ours left to save.
                unsafe {
                    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                    TerminateProcess(GetCurrentProcess(), 0);
                }
                std::process::exit(0);
            }
            Err(e) => Some(Err(format!("saved, but the restart failed: {e}"))),
        }
    }
}

fn needs_restart(var: &str) -> bool {
    !(var == "VICTORY_PANEL" || var == SENS_VAR || var == "K6_MOUSE_INVERT_Y" || var.starts_with("K6_BIND_"))
}

/// Kitty6's default for a name (scripts\kitty6.ps1).
fn default(var: &str) -> String {
    match var {
        FPS_VAR => "0".into(),
        SENS_VAR => format!("{SENSITIVITY}"),
        _ => ITEMS.iter().find(|i| i.var == var).map_or(String::new(), |i| i.values[0].0.to_owned()),
    }
}

/// "LT (AIM, BRAKE)" as "Lt (aim, brake)" reads badly: capitals kept for
/// the pad's button names, the rest in lower case after the first letter.
fn sentence(label: &str) -> String {
    let mut out = String::new();
    for (i, word) in label.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        let keep = matches!(bare, "RT" | "LT" | "A" | "B" | "X" | "Y" | "LB" | "RB" | "D-PAD") || (i == 0 && bare.len() <= 2);
        if keep {
            out.push_str(word);
        } else if i == 0 {
            let mut c = word.chars();
            if let Some(f) = c.next() {
                out.push(f);
                out.push_str(&c.as_str().to_lowercase());
            }
        } else {
            out.push_str(&word.to_lowercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_keeps_other_lines_and_updates_in_place() {
        let old = "# old header\r\n# more\r\nVICTORY_MENU_DLSS=off\r\nK6_X=1\r\n# a note\r\nVICTORY_MENU_DLSS=balanced\r\n";
        let new = rewrite(old, &[("VICTORY_MENU_DLSS".into(), "quality".into()), ("K6_MOUSE_SENSITIVITY".into(), "0.2".into())]);
        let lines: Vec<&str> = new.split("\r\n").collect();
        assert_eq!(lines[0], HEADER[0]);
        assert!(!new.contains("old header"));
        assert_eq!(&lines[HEADER.len()..], ["VICTORY_MENU_DLSS=off", "K6_X=1", "# a note", "VICTORY_MENU_DLSS=quality", "K6_MOUSE_SENSITIVITY=0.2", ""]);
        // And it reads back as the menu means it.
        let read = parse(&new);
        assert_eq!(read["VICTORY_MENU_DLSS"], "quality");
        assert_eq!(read["K6_X"], "1");
    }

    #[test]
    fn labels_read_as_sentences() {
        assert_eq!(sentence("MOVE FORWARD"), "Move forward");
        assert_eq!(sentence("LT (AIM, BRAKE)"), "LT (aim, brake)");
        assert_eq!(sentence("D-PAD UP (PHONE)"), "D-PAD up (phone)");
    }
}
