//! The mouse and keyboard bindings: `Name = Key, Key` lines and a
//! `Sensitivity = <n>` line, `#` comments (trustno1-coder/VIctory-NVIDIA's
//! `bindings.ini`, which its in-game F1 menu edits too). The file is the one
//! `VICTORY_MNK_BINDINGS` names in victory-settings.txt, else
//! `%LOCALAPPDATA%\victory\bindings.ini`, written with the defaults below
//! the first time.

use std::path::Path;

/// The defaults, as trustno1-coder/VIctory-NVIDIA ships them.
pub const DEFAULTS: &str = "\
# Kitty6 mouse and keyboard bindings. Edit in the launcher (Controls) or here while the game is closed.
# Multiple keys for one button are separated by commas. Mouse1 = left, Mouse2 = right, Mouse3 = middle.
# A-Z, 0-9, named keys below, or Windows virtual key codes such as 0xA2.
# Sensitivity is stick deflection per cursor pixel over an 8 ms polling interval.
Sensitivity = 0.135
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
RT = Mouse1
LT = Mouse2
A = Shift, Enter
B = R, Backspace
X = Space
Y = F
LB = Tab
RB = Q
LS = Ctrl
RS = Mouse3
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = Right
";

pub const SENSITIVITY: &str = "Sensitivity";
pub const DEFAULT_SENSITIVITY: f32 = 0.135;

/// The name in the file, the pad control it stands for, and what it does in the game where known.
pub const ROWS: [(&str, &str, &str); 20] = [
    ("MoveUp", "Left stick up", "Move forward"),
    ("MoveDown", "Left stick down", "Move back"),
    ("MoveLeft", "Left stick left", "Move left"),
    ("MoveRight", "Left stick right", "Move right"),
    ("RT", "RT", "Shoot, accelerate"),
    ("LT", "LT", "Aim, brake"),
    ("A", "A", "Confirm"),
    ("B", "B", "Back"),
    ("X", "X", ""),
    ("Y", "Y", "Get in or out of a car"),
    ("LB", "LB", ""),
    ("RB", "RB", ""),
    ("LS", "Left stick click", ""),
    ("RS", "Right stick click", ""),
    ("Menu", "Menu", "Pause menu"),
    ("View", "View", ""),
    ("DpadUp", "D-pad up", ""),
    ("DpadDown", "D-pad down", ""),
    ("DpadLeft", "D-pad left", ""),
    ("DpadRight", "D-pad right", ""),
];

/// The bindings file's text, edited line by line (comments and unknown lines kept).
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    text: String,
}

/// The value of a `name = value` line (case aside), comments cut.
fn setting<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (k, v) = line.split('#').next()?.split_once('=')?;
    k.trim().eq_ignore_ascii_case(name).then_some(v)
}

impl Bindings {
    pub fn parse(text: &str) -> Bindings {
        Bindings { text: text.to_owned() }
    }

    pub fn defaults() -> Bindings {
        Bindings::parse(&DEFAULTS.replace('\n', "\r\n"))
    }

    /// The file at `path`, or the defaults if there is none.
    pub fn load(path: &Path) -> Bindings {
        std::fs::read_to_string(path).map(|t| Bindings::parse(&t)).unwrap_or_else(|_| Bindings::defaults())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(path, &self.text)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The keys bound to `name`.
    pub fn keys(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for l in self.text.lines() {
            if let Some(v) = setting(l, name) {
                out.extend(v.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned));
            }
        }
        out
    }

    /// `name`'s keys replaced by `keys` (its first line rewritten, others of it dropped).
    pub fn set_keys(&mut self, name: &str, keys: &[String]) {
        self.set(name, &keys.join(", "));
    }

    pub fn sensitivity(&self) -> f32 {
        self.text
            .lines()
            .find_map(|l| setting(l, SENSITIVITY))
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(DEFAULT_SENSITIVITY)
    }

    pub fn set_sensitivity(&mut self, v: f32) {
        self.set(SENSITIVITY, &format!("{:.3}", v.clamp(0.005, 1.5)));
    }

    fn set(&mut self, name: &str, value: &str) {
        let end = if self.text.contains("\r\n") || self.text.is_empty() { "\r\n" } else { "\n" };
        let mut out: Vec<String> = Vec::new();
        let mut done = false;
        for line in self.text.lines() {
            if setting(line, name).is_some() {
                if !done {
                    out.push(format!("{name} = {value}"));
                    done = true;
                }
                continue;
            }
            out.push(line.to_owned());
        }
        if !done {
            out.push(format!("{name} = {value}"));
        }
        self.text = out.join(end) + end;
    }

    /// Which binding a key is on, if any (the first).
    pub fn action_of(&self, key: &str) -> Option<&'static str> {
        ROWS.iter().find(|(n, _, _)| self.keys(n).iter().any(|k| k.eq_ignore_ascii_case(key))).map(|(n, _, _)| *n)
    }
}

/// A key's name for the file (what the game's input module reads), from
/// what the launcher's window saw.
pub fn key_name(key: eframe::egui::Key) -> Option<String> {
    use eframe::egui::Key as K;
    let named = match key {
        K::Space => "Space",
        K::Enter => "Enter",
        K::Tab => "Tab",
        K::Backspace => "Backspace",
        K::Escape => "Esc",
        K::ArrowLeft => "Left",
        K::ArrowUp => "Up",
        K::ArrowRight => "Right",
        K::ArrowDown => "Down",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let n = key.name();
    if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(n.to_ascii_uppercase());
    }
    // Windows virtual key codes for the rest the game understands.
    let vk: u8 = match key {
        K::F1 => 112,
        K::F2 => 113,
        K::F3 => 114,
        K::F4 => 115,
        K::F5 => 116,
        K::F6 => 117,
        K::F7 => 118,
        K::F8 => 119,
        K::F9 => 120,
        K::F10 => 121,
        K::F11 => 122,
        K::F12 => 123,
        K::Insert => 45,
        K::Delete => 46,
        K::Home => 36,
        K::End => 35,
        K::PageUp => 33,
        K::PageDown => 34,
        K::Minus => 189,
        K::Equals => 187,
        K::Comma => 188,
        K::Period => 190,
        K::Semicolon => 186,
        K::Slash => 191,
        K::Backtick => 192,
        K::OpenBracket => 219,
        K::Backslash => 220,
        K::CloseBracket => 221,
        K::Quote => 222,
        _ => return None,
    };
    Some(format!("0x{vk:02X}"))
}

/// A key's name as people say it ("0x74" is F5).
pub fn pretty(key: &str) -> String {
    let k = key.trim();
    if let Some(hex) = k.strip_prefix("0x").or_else(|| k.strip_prefix("0X")) {
        if let Ok(vk) = u8::from_str_radix(hex, 16) {
            let s = match vk {
                112..=123 => return format!("F{}", vk - 111),
                45 => "Insert",
                46 => "Delete",
                36 => "Home",
                35 => "End",
                33 => "Page Up",
                34 => "Page Down",
                160 => "Left Shift",
                161 => "Right Shift",
                162 => "Left Ctrl",
                163 => "Right Ctrl",
                164 => "Left Alt",
                165 => "Right Alt",
                189 => "-",
                187 => "=",
                188 => ",",
                190 => ".",
                186 => ";",
                191 => "/",
                192 => "`",
                219 => "[",
                220 => "\\",
                221 => "]",
                222 => "'",
                _ => return k.to_owned(),
            };
            return s.to_owned();
        }
    }
    match k.to_ascii_uppercase().as_str() {
        "MOUSE1" => "Left click".into(),
        "MOUSE2" => "Right click".into(),
        "MOUSE3" => "Middle click".into(),
        "MOUSE4" => "Mouse back".into(),
        "MOUSE5" => "Mouse forward".into(),
        _ => k.to_owned(),
    }
}

/// The names one can pick from a list (keys a window cannot hear alone, or hard to press there).
pub const PICKABLE: [&str; 13] =
    ["Shift", "Ctrl", "Alt", "Esc", "Mouse1", "Mouse2", "Mouse3", "Mouse4", "Mouse5", "0xA0", "0xA2", "0xA4", "Tab"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_read() {
        let b = Bindings::defaults();
        assert_eq!(b.keys("A"), ["Shift", "Enter"]);
        assert_eq!(b.keys("moveup"), ["W"], "names are not case sensitive");
        assert!((b.sensitivity() - 0.135).abs() < 1e-6);
        assert_eq!(b.action_of("w"), Some("MoveUp"));
        assert_eq!(b.action_of("Mouse1"), Some("RT"));
        assert_eq!(b.action_of("Z"), None);
        for (n, _, _) in ROWS {
            assert!(!b.keys(n).is_empty(), "{n} has a default");
        }
    }

    #[test]
    fn edits_keep_the_rest() {
        let mut b = Bindings::parse("# mine\nMoveUp = W # forward\nX = Space\nMoveUp = Up\nOdd line\n");
        assert_eq!(b.keys("MoveUp"), ["W", "Up"]);
        b.set_keys("MoveUp", &["I".into(), "0x26".into()]);
        assert_eq!(b.text(), "# mine\nMoveUp = I, 0x26\nX = Space\nOdd line\n");
        b.set_sensitivity(0.2);
        assert!(b.text().ends_with("Sensitivity = 0.200\n"));
        assert!((b.sensitivity() - 0.2).abs() < 1e-6);
        b.set_keys("LB", &[]);
        assert!(b.text().contains("LB = \n"));
        assert!(b.keys("LB").is_empty());
    }

    #[test]
    fn key_names() {
        use eframe::egui::Key;
        assert_eq!(key_name(Key::W).as_deref(), Some("W"));
        assert_eq!(key_name(Key::Num7).as_deref(), Some("7"));
        assert_eq!(key_name(Key::Space).as_deref(), Some("Space"));
        assert_eq!(key_name(Key::F5).as_deref(), Some("0x74"));
        assert_eq!(pretty("0x74"), "F5");
        assert_eq!(pretty("0xA2"), "Left Ctrl");
        assert_eq!(pretty("Mouse2"), "Right click");
        assert_eq!(pretty("Q"), "Q");
    }
}
