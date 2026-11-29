//! Mouse and keyboard controls, on by default (`VICTORY_MNK=0`: the old
//! stand-in pad of `FALLBACK_BUTTONS`). The keyboard and the mouse buttons
//! drive the stand-in pad by bindings, and the mouse turns its right stick:
//! the title reads a pad, so a pad it gets. With `VICTORY_ONE_PAD` (the
//! default) every host pad drives the same pad as well.
//!
//! From ItsMK1/VIctory-MnK-patches (GPL-3.0) as trustno1-coder/VIctory-NVIDIA
//! has it (4715a428, f4608f0c): the mouse's speed, sampled every 8 ms on the
//! input thread, filtered (20 ms) and put on the stick past its dead zone.
//! Kitty6: the bindings are switches (`K6_BIND_<BUTTON>=<keys>`, written by
//! the F1 menu into the settings file, docs/settings-file.md) over built-in
//! defaults and over ItsMK1's `bindings.ini` (`VICTORY_MNK_BINDINGS`), read
//! again whenever the menu changes them (`victory_gpu::MNK_BINDINGS_CHANGED`);
//! letters are keys by their place on a US keyboard; the pointer is kept in
//! the window while the mouse turns the stick; `K6_MOUSE_SENSITIVITY`,
//! `K6_MOUSE_INVERT_Y`. With `VICTORY_MOUSE_CAPTURE=1` the title gets a mouse
//! device of its own instead and the mouse leaves the stick alone.

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, UP, VIEW, X, Y,
};
use std::sync::atomic::Ordering::Relaxed;
use victory_gpu::keynames::{BINDS, SENSITIVITY, keys_of};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// What a binding drives: a pad button, or one of [`AXES`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    Button(u32),
    Axis(usize),
}

/// The axes keys push all the way: triggers, then the left stick's four ways.
const LT: usize = 0;
const RT: usize = 1;
const MOVE_LEFT: usize = 2;
const MOVE_RIGHT: usize = 3;
const MOVE_DOWN: usize = 4;
const MOVE_UP: usize = 5;
const AXES: usize = 6;

/// What each binding of [`BINDS`] drives, in its order, and its name in
/// ItsMK1's `bindings.ini`.
#[rustfmt::skip]
const OUTS: [(&str, Out); BINDS.len()] = [
    ("MoveUp", Out::Axis(MOVE_UP)),
    ("MoveDown", Out::Axis(MOVE_DOWN)),
    ("MoveLeft", Out::Axis(MOVE_LEFT)),
    ("MoveRight", Out::Axis(MOVE_RIGHT)),
    ("RT", Out::Axis(RT)),
    ("LT", Out::Axis(LT)),
    ("A", Out::Button(A)),
    ("B", Out::Button(B)),
    ("X", Out::Button(X)),
    ("Y", Out::Button(Y)),
    ("LB", Out::Button(LEFT_SHOULDER)),
    ("RB", Out::Button(RIGHT_SHOULDER)),
    ("LS", Out::Button(LEFT_STICK)),
    ("RS", Out::Button(RIGHT_STICK)),
    ("Menu", Out::Button(MENU)),
    ("View", Out::Button(VIEW)),
    ("DpadUp", Out::Button(UP)),
    ("DpadDown", Out::Button(DOWN)),
    ("DpadLeft", Out::Button(LEFT)),
    ("DpadRight", Out::Button(RIGHT)),
];

/// The keys of every binding (virtual keys; a letter is the key where a US
/// keyboard has it), the sensitivity, and whether mouse up looks down.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bindings {
    keys: [Vec<u8>; BINDS.len()],
    sensitivity: f32,
    invert_y: bool,
}

impl Bindings {
    pub(super) fn defaults() -> Bindings {
        Bindings {
            keys: BINDS.each_ref().map(|b| keys_of(b.default).expect("the defaults are keys")),
            sensitivity: SENSITIVITY,
            invert_y: false,
        }
    }

    /// ItsMK1's `bindings.ini` over these: `RT = Mouse1`, `Sensitivity =
    /// 0.135`, `#` comments. A line that does not read is told and left out.
    fn read_file(&mut self, file: &str) {
        for (i, line) in file.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((out, input)) = line.split_once('=') else {
                tracing::warn!(line = i + 1, "VICTORY_MNK_BINDINGS: not a binding");
                continue;
            };
            let out = out.trim();
            if out.eq_ignore_ascii_case("Sensitivity") {
                match input.trim().parse::<f32>() {
                    Ok(s) if s.is_finite() && s > 0.0 => self.sensitivity = s,
                    _ => tracing::warn!(line = i + 1, "VICTORY_MNK_BINDINGS: not a sensitivity"),
                }
                continue;
            }
            let Some(at) = OUTS.iter().position(|(file, _)| file.eq_ignore_ascii_case(out)) else {
                tracing::warn!(line = i + 1, out, "VICTORY_MNK_BINDINGS: no such button");
                continue;
            };
            match keys_of(input) {
                // A file names a button on several lines: their keys add up.
                Ok(keys) => self.keys[at].extend(keys),
                Err(error) => tracing::warn!(line = i + 1, error, "VICTORY_MNK_BINDINGS"),
            }
        }
    }

    /// The defaults, `bindings.ini` over them, then the switches over that
    /// (`get` reads a switch; an empty one is not set).
    pub(super) fn from(get: impl Fn(&str) -> Option<String>) -> Bindings {
        let mut b = Bindings::defaults();
        if let Some(path) = get("VICTORY_MNK_BINDINGS").filter(|p| !p.is_empty()) {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    // Its buttons start empty: the file says all their keys.
                    let mut from_file = Bindings { keys: Default::default(), ..b.clone() };
                    from_file.read_file(&text);
                    for (keys, file) in b.keys.iter_mut().zip(from_file.keys) {
                        if !file.is_empty() {
                            *keys = file;
                        }
                    }
                    b.sensitivity = from_file.sensitivity;
                }
                Err(error) => tracing::warn!(path, %error, "VICTORY_MNK_BINDINGS: not read"),
            }
        }
        for (keys, bind) in b.keys.iter_mut().zip(&BINDS) {
            let Some(list) = get(&format!("K6_BIND_{}", bind.name)).filter(|v| !v.trim().is_empty()) else { continue };
            match keys_of(&list) {
                Ok(list) => *keys = list,
                Err(error) => tracing::warn!(bind = bind.name, error, "K6_BIND_...: kept the default"),
            }
        }
        if let Some(s) = get("K6_MOUSE_SENSITIVITY").and_then(|s| s.trim().parse::<f32>().ok()) {
            if s.is_finite() && s > 0.0 {
                b.sensitivity = s.min(10.0);
            }
        }
        b.invert_y = get("K6_MOUSE_INVERT_Y").is_some_and(|v| v.trim() == "1");
        b
    }

    /// The pad the keys held make (`held`: whether the title is to see a
    /// key held), with `stick` for the right stick.
    pub(super) fn pad(&self, held: impl Fn(u8) -> bool, stick: [f32; 2]) -> PadState {
        let mut buttons = 0;
        let mut axes = [0.0f32; AXES];
        for (keys, (_, out)) in self.keys.iter().zip(&OUTS) {
            if !keys.iter().any(|&k| held(k)) {
                continue;
            }
            match *out {
                Out::Button(bit) => buttons |= bit,
                Out::Axis(axis) => axes[axis] = 1.0,
            }
        }
        PadState {
            buttons,
            left_trigger: axes[LT],
            right_trigger: axes[RT],
            left_x: axes[MOVE_RIGHT] - axes[MOVE_LEFT],
            left_y: axes[MOVE_UP] - axes[MOVE_DOWN],
            right_x: stick[0],
            right_y: stick[1],
        }
    }
}

/// Whether mouse and keyboard drive the stand-in pad (`VICTORY_MNK`, on
/// unless `0`; read at each use, so the F1 menu turns it on and off live).
pub(crate) fn enabled() -> bool {
    std::env::var_os("VICTORY_MNK").is_none_or(|v| v != "0")
}

/// The bindings, read again each time the F1 menu changed them.
fn config() -> Arc<Bindings> {
    static CONFIG: Mutex<Option<(u32, Arc<Bindings>)>> = Mutex::new(None);
    let changed = victory_gpu::MNK_BINDINGS_CHANGED.load(Relaxed);
    let mut c = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    match &*c {
        Some((seen, b)) if *seen == changed => Arc::clone(b),
        _ => {
            let b = Arc::new(Bindings::from(|name| std::env::var(name).ok()));
            *c = Some((changed, Arc::clone(&b)));
            b
        }
    }
}

/// The mouse's part: its speed filtered into the right stick.
#[derive(Default)]
pub(super) struct Look {
    velocity: [f32; 2],
    pub(super) stick: [f32; 2],
    last_motion: Option<Instant>,
}

impl Look {
    /// One sample: `delta` pixels in `elapsed`. No acceleration: the stick
    /// follows the speed in a straight line from the end of the pad's dead
    /// zone (a quarter) to full at `1 / sensitivity` pixels per 8 ms; the
    /// title's own response curve for the stick still applies.
    pub(super) fn update(&mut self, delta: [i32; 2], now: Instant, elapsed: Duration, sensitivity: f32) {
        if delta != [0, 0] {
            self.last_motion = Some(now);
        }
        if self.last_motion.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40)) {
            self.velocity = [0.0; 2];
            self.stick = [0.0; 2];
            return;
        }
        let seconds = elapsed.as_secs_f32().max(0.001);
        let weight = 1.0 - (-seconds / 0.020).exp();
        // Filter velocity before limiting it. Clamping bursts first loses motion at low FPS.
        for (v, d) in self.velocity.iter_mut().zip([delta[0] as f32, -(delta[1] as f32)]) {
            let target = d * sensitivity * 0.008 / seconds;
            *v += weight * (target - *v);
        }
        let length = self.velocity[0].hypot(self.velocity[1]);
        if length <= 0.001 {
            self.stick = [0.0; 2];
        } else {
            // Map small movements beyond the controller dead zone, retaining direction.
            let gain = (0.24 + 0.76 * length.min(1.0)) / length;
            self.stick = self.velocity.map(|v| v * gain);
        }
    }
}

#[cfg(windows)]
pub(super) use host::sample;

#[cfg(windows)]
mod host {
    use super::*;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MAPVK_VSC_TO_VK, MapVirtualKeyExW};
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    /// Where a US keyboard has each letter (set 1 scan codes, A to Z).
    const LETTER_SCANS: [u32; 26] = [
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10,
        0x13, 0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    ];

    #[derive(Default)]
    struct Mouse {
        window: usize,
        look: Look,
        last: Option<Instant>,
        centered: bool,
        /// The pointer is kept in the window (`ClipCursor`), since when.
        clipped: Option<Instant>,
        /// The window's letters, by place: refreshed now and then (the
        /// layout can change while playing).
        letters: Option<(Instant, [u8; 26])>,
    }

    fn mouse() -> std::sync::MutexGuard<'static, Mouse> {
        static STATE: OnceLock<Mutex<Mouse>> = OnceLock::new();
        STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
    }

    impl Mouse {
        /// The pointer is free again.
        fn free(&mut self) {
            if self.clipped.take().is_some() {
                // SAFETY: a plain call; null frees the pointer.
                unsafe { wm::ClipCursor(std::ptr::null()) };
            }
        }

        /// Keeps the pointer in the window's client area, again every half
        /// second (Windows lets it go on some changes of the focus).
        fn clip(&mut self, hwnd: HWND) {
            let now = Instant::now();
            if self.clipped.is_some_and(|t| now.duration_since(t) < Duration::from_millis(500)) {
                return;
            }
            let mut rect = RECT::default();
            let mut origin = POINT::default();
            // SAFETY: plain queries and a rectangle in screen pixels.
            unsafe {
                if wm::GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
                    return;
                }
                let screen = RECT {
                    left: origin.x + rect.left,
                    top: origin.y + rect.top,
                    right: origin.x + rect.right,
                    bottom: origin.y + rect.bottom,
                };
                if wm::ClipCursor(&screen) != 0 {
                    self.clipped = Some(now);
                }
            }
        }

        /// The virtual key the window's layout has where a US keyboard has
        /// `vk` (for a letter; other keys are the same everywhere).
        fn placed(&mut self, hwnd: HWND, vk: u8) -> u8 {
            if !vk.is_ascii_uppercase() {
                return vk;
            }
            let now = Instant::now();
            if self.letters.is_none_or(|(t, _)| now.duration_since(t) > Duration::from_secs(1)) {
                // SAFETY: plain queries.
                let layout = unsafe { GetKeyboardLayout(wm::GetWindowThreadProcessId(hwnd, std::ptr::null_mut())) };
                let letters = std::array::from_fn(|i| {
                    // SAFETY: a plain query.
                    let to = unsafe { MapVirtualKeyExW(LETTER_SCANS[i], MAPVK_VSC_TO_VK, layout) };
                    if to == 0 || to > 0xFE { b'A' + i as u8 } else { to as u8 }
                });
                self.letters = Some((now, letters));
            }
            self.letters.map_or(vk, |(_, l)| l[usize::from(vk - b'A')])
        }
    }

    /// Sample cursor displacement on the input polling thread, independently of frame delivery.
    fn recenter(hwnd: HWND) -> Option<[i32; 2]> {
        let mut rect = RECT::default();
        let mut cursor = POINT::default();
        // SAFETY: plain queries on our window, and a move of the pointer.
        unsafe {
            if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right <= 0 || rect.bottom <= 0 {
                return None;
            }
            let mut center = POINT { x: rect.right / 2, y: rect.bottom / 2 };
            if ClientToScreen(hwnd, &mut center) == 0 || wm::GetCursorPos(&mut cursor) == 0 {
                return None;
            }
            let delta = [cursor.x - center.x, cursor.y - center.y];
            if delta != [0, 0] && wm::SetCursorPos(center.x, center.y) == 0 {
                return None;
            }
            Some(delta)
        }
    }

    /// The stand-in pad from mouse and keyboard, `None` with them off.
    /// `held`: whether the title is to see a key held (the input module's
    /// filter: nothing while the F1 menu is open, nor a key held when it
    /// closed until it is let go).
    pub(in super::super) fn sample(held: impl Fn(u8) -> bool) -> Option<PadState> {
        if !enabled() {
            let mut m = mouse();
            m.free();
            return None;
        }
        let b = config();
        let mut m = mouse();
        // F1 open: the mouse is left free and no key reaches the game.
        if victory_gpu::SETTINGS_MENU_OPEN.load(Relaxed) {
            m.free();
            let letters = m.letters;
            *m = Mouse { letters, ..Default::default() };
            return Some(PadState::default());
        }
        // SAFETY: plain queries.
        let hwnd = unsafe { wm::GetForegroundWindow() };
        let mut pid = 0;
        // SAFETY: as above.
        unsafe { wm::GetWindowThreadProcessId(hwnd, &mut pid) };
        if hwnd.is_null() || pid != std::process::id() {
            m.free();
            *m = Mouse::default();
            return Some(PadState::default());
        }
        if m.window != hwnd as usize {
            m.free();
            *m = Mouse { window: hwnd as usize, ..Default::default() };
        }
        // The game's own mouse device has the mouse (`VICTORY_MOUSE_CAPTURE`): keys only.
        let stick = if crate::modules::lifecycle::enabled("VICTORY_MOUSE_CAPTURE") {
            [0.0; 2]
        } else {
            let now = Instant::now();
            let elapsed = m.last.map_or(Duration::from_millis(8), |last| now.duration_since(last));
            if elapsed >= Duration::from_millis(8) {
                let displacement = recenter(hwnd);
                // The first sample after the pointer was free (focus, the menu) is no motion.
                let mut delta = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
                if b.invert_y {
                    delta[1] = -delta[1];
                }
                m.centered = displacement.is_some();
                m.look.update(delta, now, elapsed, b.sensitivity);
                m.last = Some(now);
            }
            m.clip(hwnd);
            m.look.stick
        };
        let placed: [u8; 256] = std::array::from_fn(|vk| m.placed(hwnd, vk as u8));
        drop(m);
        Some(b.pad(|vk| held(placed[usize::from(vk)]), stick))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_motion_and_release() {
        let mut m = Look::default();
        let start = Instant::now();
        let dt = Duration::from_millis(8);
        m.update([1, 0], start, dt, 0.135);
        assert!(m.stick[0] > 0.24);
        for i in 1..12 {
            m.update([20, -20], start + dt * i, dt, 0.135);
        }
        assert!((m.stick[0] - m.stick[1]).abs() < 0.001);
        assert!((m.stick[0].hypot(m.stick[1]) - 1.0).abs() < 0.001);
        m.update([0, 0], start + dt * 12, dt, 0.135);
        assert!(m.stick[0] > 0.0);
        m.update([0, 0], start + dt * 17, dt, 0.135);
        assert_eq!(m.stick, [0.0; 2]);
    }

    /// Twice the speed, twice the push (until the stick is full): no curve of ours.
    #[test]
    fn the_stick_follows_the_speed_in_a_straight_line() {
        let settle = |pixels: i32| {
            let mut m = Look::default();
            let start = Instant::now();
            let dt = Duration::from_millis(8);
            for i in 0..30 {
                m.update([pixels, 0], start + dt * i, dt, 0.01);
            }
            m.stick[0] - 0.24
        };
        let (one, two) = (settle(10), settle(20));
        assert!((two / one - 2.0).abs() < 0.01, "{one} {two}");
    }

    #[test]
    fn the_defaults_drive_a_pc_layout() {
        let b = Bindings::defaults();
        let held = |keys: &'static [u8]| move |vk: u8| keys.contains(&vk);
        let pad = b.pad(held(b"WD"), [0.0; 2]);
        assert_eq!((pad.left_x, pad.left_y), (1.0, 1.0));
        let pad = b.pad(held(&[0x01, 0x02]), [0.5, -0.5]);
        assert_eq!((pad.right_trigger, pad.left_trigger, pad.right_x, pad.right_y), (1.0, 1.0, 0.5, -0.5));
        assert_eq!(b.pad(held(b" "), [0.0; 2]).buttons, X);
        assert_eq!(b.pad(held(&[0x10]), [0.0; 2]).buttons, A);
        assert_eq!(b.pad(held(b"F"), [0.0; 2]).buttons, Y);
        assert_eq!(b.pad(held(b"E"), [0.0; 2]).buttons, RIGHT);
        assert_eq!(b.pad(held(&[0x1B]), [0.0; 2]).buttons, MENU);
        assert_eq!(b.pad(held(&[0x09]), [0.0; 2]).buttons, LEFT_SHOULDER);
        assert_eq!(b.pad(held(b"QRCV"), [0.0; 2]).buttons, RIGHT_SHOULDER | B | RIGHT_STICK | VIEW);
        assert_eq!(b.pad(held(b""), [0.0; 2]), PadState::default());
    }

    #[test]
    fn switches_go_over_the_file_and_the_file_over_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bindings.ini");
        std::fs::write(&file, "# ItsMK1's\r\nSensitivity = 0.2\r\nRT = Mouse1\r\nRT = Space # and\r\nY = G\r\nNotAButton = A\r\n").unwrap();
        let file = file.to_string_lossy().into_owned();
        let switches = [
            ("VICTORY_MNK_BINDINGS", file.as_str()),
            ("K6_BIND_Y", "H, Mouse4"),
            ("K6_BIND_LB", "NONE"),
            ("K6_BIND_X", "NotAKey"),
            ("K6_BIND_RB", ""),
            ("K6_MOUSE_INVERT_Y", "1"),
        ];
        let get = |name: &str| switches.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned());
        let b = Bindings::from(get);
        let at = |name: &str| BINDS.iter().position(|b| b.name == name).unwrap();
        assert_eq!(OUTS[at("DPAD_RIGHT")].0, "DpadRight");
        assert_eq!(b.keys[at("RT")], [0x01, 0x20]);
        assert_eq!(b.keys[at("Y")], [b'H', 0x05]);
        assert!(b.keys[at("LB")].is_empty());
        // A switch that does not read, and an empty one, keep what was there.
        assert_eq!(b.keys[at("X")], [0x20]);
        assert_eq!(b.keys[at("RB")], [b'Q']);
        assert_eq!(b.keys[at("MOVE_UP")], [b'W']);
        assert_eq!((b.sensitivity, b.invert_y), (0.2, true));
        let b = Bindings::from(|name| (name == "K6_MOUSE_SENSITIVITY").then(|| "0.3".to_owned()));
        assert_eq!(b.sensitivity, 0.3);
        assert_eq!(Bindings::from(|_| None), Bindings::defaults());
    }
}
