//! Input for the overlay: the game window's messages (keys, typed text,
//! the mouse) queued from the window's thread, a pad polled each frame, and
//! the keys `VICTORY_KEYS`/`VICTORY_KEYS_FILE` press (test drives).

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

/// One thing that happened, in window-client pixels for the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum In {
    Key { vk: u8, down: bool, repeat: bool },
    Char(char),
    Move(f32, f32),
    /// Button 0 left, 1 right, 2 middle.
    Button { b: u8, down: bool, x: f32, y: f32 },
    Wheel(f32),
    /// The mouse left the window.
    Gone,
    /// A pointer position in back-buffer pixels (a test drive's click).
    ClickAt(f32, f32),
}

static QUEUE: Mutex<Vec<In>> = Mutex::new(Vec::new());
/// The game window (for the client size and the focus).
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn push(e: In) {
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() < 512 {
        q.push(e);
    }
}

pub(crate) fn take() -> Vec<In> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn window() -> isize {
    WINDOW.load(Ordering::Relaxed)
}

const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MBUTTONDOWN: u32 = 0x0207;
const WM_MBUTTONUP: u32 = 0x0208;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_XBUTTONDOWN: u32 = 0x020B;
const WM_XBUTTONUP: u32 = 0x020C;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// The game window's procedure hands us each message first. `true`: the
/// overlay took it (the title's procedure doesn't see it).
pub fn window_message(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> bool {
    WINDOW.store(hwnd, Ordering::Relaxed);
    let open = crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed);
    let xy = || ((lparam & 0xFFFF) as i16 as f32, ((lparam >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let vk = wparam as u8;
            let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
            let repeat = down && (lparam >> 30) & 1 == 1;
            // F1 and F4 are always ours; everything else while open.
            let ours = matches!(vk, 0x70 | 0x73) || (vk == 0x13 && crate::paused()) || open;
            if ours {
                push(In::Key { vk, down, repeat });
            }
            // A key-up is let through so the title never sees a key stuck.
            ours && down
        }
        WM_CHAR if open => {
            if let Some(c) = char::from_u32(wparam as u32).filter(|c| !c.is_control()) {
                push(In::Char(c));
            }
            true
        }
        WM_MOUSEMOVE if open => {
            let (x, y) = xy();
            push(In::Move(x, y));
            true
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP if open => {
            let (x, y) = xy();
            let (b, down) = match msg {
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => (0, true),
                WM_LBUTTONUP => (0, false),
                WM_RBUTTONDOWN => (1, true),
                WM_RBUTTONUP => (1, false),
                WM_MBUTTONDOWN => (2, true),
                _ => (2, false),
            };
            push(In::Button { b, down, x, y });
            true
        }
        WM_XBUTTONDOWN | WM_XBUTTONUP if open => {
            // Side buttons bind as Mouse4 and Mouse5.
            if msg == WM_XBUTTONDOWN {
                let vk = if (wparam >> 16) & 0xFFFF == 1 { 0x05 } else { 0x06 };
                push(In::Key { vk, down: true, repeat: false });
            }
            true
        }
        WM_MOUSEWHEEL if open => {
            push(In::Wheel(((wparam >> 16) & 0xFFFF) as i16 as f32 / 120.0));
            true
        }
        WM_MOUSELEAVE if open => {
            push(In::Gone);
            false
        }
        _ => false,
    }
}

/// The keys `VICTORY_KEYS` and `VICTORY_KEYS_FILE` hold now (the input
/// module hands them over each poll): their presses drive the overlay in a
/// test run as real keys would. Lines `Click <x> <y>` of the keys file
/// arrive through [`scripted_click`].
pub fn scripted_keys(down: &[u8]) {
    static HELD: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    for &vk in down {
        if !held.contains(&vk) {
            push(In::Key { vk, down: true, repeat: false });
        }
    }
    for &vk in held.iter() {
        if !down.contains(&vk) {
            push(In::Key { vk, down: false, repeat: false });
        }
    }
    *held = down.to_vec();
}

/// A test drive's click at back-buffer pixel (`x`, `y`).
pub fn scripted_click(x: f32, y: f32) {
    push(In::ClickAt(x, y));
}

/// Whether one of our windows is in front.
#[cfg(windows)]
pub(crate) fn focused() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: plain queries.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

#[cfg(not(windows))]
pub(crate) fn focused() -> bool {
    false
}

#[cfg(windows)]
pub(crate) fn key_down(vk: u8) -> bool {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(vk)) < 0 }
}

#[cfg(not(windows))]
pub(crate) fn key_down(_: u8) -> bool {
    false
}

/// The window's client size in pixels.
#[cfg(windows)]
pub(crate) fn client_size() -> Option<(f32, f32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
    let hwnd = window();
    if hwnd == 0 {
        return None;
    }
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a window handle the procedure saw; room for the answer.
    (unsafe { GetClientRect(hwnd as _, &mut r) } != 0 && r.right > 0 && r.bottom > 0).then(|| (r.right as f32, r.bottom as f32))
}

#[cfg(not(windows))]
pub(crate) fn client_size() -> Option<(f32, f32)> {
    None
}

/// The first connected pad's buttons and sticks (XInput), `None` without one.
#[cfg(windows)]
pub(crate) fn pad() -> Option<(u16, [i16; 2])> {
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    static EMPTY_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
    let mut until = EMPTY_UNTIL.lock().unwrap_or_else(|e| e.into_inner());
    if until.is_some_and(|t| Instant::now() < t) {
        return None;
    }
    for slot in 0..4 {
        // SAFETY: zero is an empty state.
        let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
        // SAFETY: room for the state.
        if unsafe { XInputGetState(slot, &mut state) } == 0 {
            *until = None;
            return Some((state.Gamepad.wButtons, [state.Gamepad.sThumbLX, state.Gamepad.sThumbLY]));
        }
    }
    // Asking empty slots is slow: again in two seconds.
    *until = Some(Instant::now() + Duration::from_secs(2));
    None
}

#[cfg(not(windows))]
pub(crate) fn pad() -> Option<(u16, [i16; 2])> {
    None
}

/// Whether a pad button (XInput bit) is held (for the game side's super jump).
pub(crate) fn pad_button(bit: u16) -> bool {
    !crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed) && focused() && pad().is_some_and(|(b, _)| b & bit != 0)
}

pub(crate) const PAD_UP: u16 = 0x0001;
pub(crate) const PAD_DOWN: u16 = 0x0002;
pub(crate) const PAD_LEFT: u16 = 0x0004;
pub(crate) const PAD_RIGHT: u16 = 0x0008;
pub(crate) const PAD_MENU: u16 = 0x0010;
pub(crate) const PAD_VIEW: u16 = 0x0020;
pub(crate) const PAD_LB: u16 = 0x0100;
pub(crate) const PAD_RB: u16 = 0x0200;
pub(crate) const PAD_A: u16 = 0x1000;
pub(crate) const PAD_B: u16 = 0x2000;
pub(crate) const PAD_X: u16 = 0x4000;
pub(crate) const PAD_Y: u16 = 0x8000;

/// A pad turned into the overlay's moves: View+Menu held opens and closes
/// it; the D-pad (or left stick) moves with repeat, A runs, B goes back,
/// LB/RB change the category, X (or Y) marks a favourite.
#[derive(Default)]
pub(crate) struct Pad {
    last: u16,
    combo_since: Option<Instant>,
    combo_done: bool,
    /// The direction held and when it repeats next.
    repeat: Option<(u16, Instant)>,
}

/// What the pad asked for this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PadMove {
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Activate,
    Back,
    PrevCat,
    NextCat,
    Fav,
}

impl Pad {
    pub(crate) fn poll(&mut self, open: bool) -> Vec<PadMove> {
        let Some((buttons, stick)) = pad() else {
            self.last = 0;
            return Vec::new();
        };
        let mut out = Vec::new();
        // View + Menu held 0.4 s.
        let combo = buttons & (PAD_VIEW | PAD_MENU) == PAD_VIEW | PAD_MENU;
        if combo {
            let since = *self.combo_since.get_or_insert_with(Instant::now);
            if !self.combo_done && since.elapsed() >= Duration::from_millis(400) {
                self.combo_done = true;
                out.push(PadMove::Toggle);
            }
        } else {
            self.combo_since = None;
            self.combo_done = false;
        }
        if open && !combo {
            let mut dirs = buttons & (PAD_UP | PAD_DOWN | PAD_LEFT | PAD_RIGHT);
            const DEAD: i16 = 16000;
            if stick[1] > DEAD {
                dirs |= PAD_UP;
            } else if stick[1] < -DEAD {
                dirs |= PAD_DOWN;
            }
            if stick[0] > DEAD {
                dirs |= PAD_RIGHT;
            } else if stick[0] < -DEAD {
                dirs |= PAD_LEFT;
            }
            let dir = [PAD_UP, PAD_DOWN, PAD_LEFT, PAD_RIGHT].into_iter().find(|d| dirs & d != 0);
            let fire = match (dir, self.repeat) {
                (Some(d), Some((held, next))) if held == d => {
                    if Instant::now() >= next {
                        self.repeat = Some((d, Instant::now() + Duration::from_millis(70)));
                        true
                    } else {
                        false
                    }
                }
                (Some(d), _) => {
                    self.repeat = Some((d, Instant::now() + Duration::from_millis(350)));
                    true
                }
                (None, _) => {
                    self.repeat = None;
                    false
                }
            };
            if fire {
                out.push(match dir {
                    Some(PAD_UP) => PadMove::Up,
                    Some(PAD_DOWN) => PadMove::Down,
                    Some(PAD_LEFT) => PadMove::Left,
                    _ => PadMove::Right,
                });
            }
            let pressed = buttons & !self.last;
            for (bit, m) in [(PAD_A, PadMove::Activate), (PAD_B, PadMove::Back), (PAD_LB, PadMove::PrevCat), (PAD_RB, PadMove::NextCat), (PAD_X, PadMove::Fav), (PAD_Y, PadMove::Fav)] {
                if pressed & bit != 0 {
                    out.push(m);
                }
            }
        }
        self.last = buttons;
        out
    }
}
