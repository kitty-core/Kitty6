//! The mouse and keyboard bindings' names, keys and defaults
//! (docs/settings-file.md): the input module (`victory-hle`'s `mnk`) reads
//! them, the overlay's F1 settings (`settings.rs`) list and write them. A binding is the
//! switch `K6_BIND_<name>=<keys>`.

/// A binding: its name in `K6_BIND_<name>`, its line in the F1 menu, and its
/// keys by default.
pub struct Bind {
    pub name: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

/// Every binding, in the order the F1 menu lists them; the input module has
/// what each drives in the same order.
#[rustfmt::skip]
pub const BINDS: [Bind; 20] = [
    Bind { name: "MOVE_UP", label: "MOVE FORWARD", default: "W" },
    Bind { name: "MOVE_DOWN", label: "MOVE BACK", default: "S" },
    Bind { name: "MOVE_LEFT", label: "MOVE LEFT", default: "A" },
    Bind { name: "MOVE_RIGHT", label: "MOVE RIGHT", default: "D" },
    Bind { name: "RT", label: "RT (SHOOT, GAS)", default: "Mouse1" },
    Bind { name: "LT", label: "LT (AIM, BRAKE)", default: "Mouse2" },
    Bind { name: "A", label: "A (SPRINT, CONFIRM)", default: "Shift,Enter" },
    Bind { name: "B", label: "B (RELOAD, BACK)", default: "R,Backspace" },
    Bind { name: "X", label: "X (JUMP)", default: "Space" },
    Bind { name: "Y", label: "Y (CAR IN OR OUT)", default: "F" },
    Bind { name: "LB", label: "LB (WEAPON WHEEL)", default: "Tab" },
    Bind { name: "RB", label: "RB (COVER, HANDBRAKE)", default: "Q" },
    Bind { name: "LS", label: "LEFT STICK (CROUCH)", default: "Ctrl" },
    Bind { name: "RS", label: "RIGHT STICK (LOOK BACK)", default: "Mouse3,C" },
    Bind { name: "MENU", label: "MENU (PAUSE)", default: "Esc,P" },
    Bind { name: "VIEW", label: "VIEW (CAMERA)", default: "V" },
    Bind { name: "DPAD_UP", label: "D-PAD UP (PHONE)", default: "Up" },
    Bind { name: "DPAD_DOWN", label: "D-PAD DOWN", default: "Down" },
    Bind { name: "DPAD_LEFT", label: "D-PAD LEFT", default: "Left" },
    Bind { name: "DPAD_RIGHT", label: "D-PAD RIGHT (USE)", default: "Right,E" },
];

/// Right stick deflection per pixel the mouse moves in 8 ms, by default
/// (`K6_MOUSE_SENSITIVITY`).
pub const SENSITIVITY: f32 = 0.135;

/// The virtual key of a key's name; `None`: not a key, or one that is never
/// the title's (F1 opens the settings, F3 the stats panel, F4 the trainer).
pub fn key(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16).ok().filter(|v| *v > 0 && *v < 255 && !matches!(v, 0x70 | 0x72 | 0x73));
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return (2..=12).contains(&n).then_some(0x6F + n).filter(|v| !matches!(v, 0x72 | 0x73));
    }
    Some(match name.as_str() {
        "MOUSE1" => 0x01,
        "MOUSE2" => 0x02,
        "MOUSE3" => 0x04,
        "MOUSE4" => 0x05,
        "MOUSE5" => 0x06,
        "BACKSPACE" => 0x08,
        "TAB" => 0x09,
        "ENTER" | "RETURN" => 0x0D,
        "SHIFT" => 0x10,
        "CTRL" | "CONTROL" => 0x11,
        "ALT" => 0x12,
        "CAPSLOCK" => 0x14,
        "ESC" | "ESCAPE" => 0x1B,
        "SPACE" => 0x20,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        "LSHIFT" => 0xA0,
        "RSHIFT" => 0xA1,
        "LCTRL" => 0xA2,
        "RCTRL" => 0xA3,
        "LALT" => 0xA4,
        "RALT" => 0xA5,
        _ => return None,
    })
}

/// A key's name as [`key`] reads it.
pub fn name(vk: u8) -> String {
    match vk {
        b'A'..=b'Z' | b'0'..=b'9' => (vk as char).to_string(),
        0x01 => "Mouse1".into(),
        0x02 => "Mouse2".into(),
        0x04 => "Mouse3".into(),
        0x05 => "Mouse4".into(),
        0x06 => "Mouse5".into(),
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 => "Shift".into(),
        0x11 => "Ctrl".into(),
        0x12 => "Alt".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x71..=0x7B => format!("F{}", vk - 0x6F),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        _ => format!("0x{vk:02X}"),
    }
}

/// A list of keys (`Shift,Enter`; `NONE`: no key).
pub fn keys_of(list: &str) -> Result<Vec<u8>, String> {
    if list.trim().eq_ignore_ascii_case("NONE") {
        return Ok(Vec::new());
    }
    list.split(',').map(|k| key(k).ok_or_else(|| format!("not a key: {}", k.trim()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_go_both_ways() {
        for vk in 1..=254u8 {
            if let Some(again) = key(&name(vk)) {
                assert_eq!(again, vk, "{}", name(vk));
            }
        }
        for n in ["W", "mouse1", "Shift", "Esc", "space", "0xA2", "F12", "LCtrl"] {
            assert!(key(n).is_some(), "{n}");
        }
        // F1 is the settings', F3 the panel's and F4 the trainer's.
        for n in ["F1", "F3", "F4", "0x70", "0x72", "0x73", "F13", "", "Mouse9"] {
            assert_eq!(key(n), None, "{n}");
        }
        assert_eq!(keys_of("none"), Ok(Vec::new()));
        assert!(keys_of("A,,B").is_err());
        // Every default is a key, and is written back as it reads.
        for bind in &BINDS {
            let keys = keys_of(bind.default).unwrap();
            assert_eq!(keys.iter().map(|&k| name(k)).collect::<Vec<_>>().join(","), bind.default);
            assert!(bind.label.len() <= 27, "{}", bind.label);
        }
    }
}
