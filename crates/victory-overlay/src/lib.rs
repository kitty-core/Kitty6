//! Kitty6's in-game overlay: the trainer (F4) and the settings (F1) in one
//! window drawn over the game's picture with egui, on the swap chain's back
//! buffer just before Present (docs/overlay.md).
//!
//! The layer calls in at four places, each a line or two:
//! - the present ([`frame`]): draws when the overlay is open, a notice
//!   shows or the frame is frozen; does nothing otherwise;
//! - the game window's procedure ([`window_message`]): keys, text and the
//!   mouse while open, F1 and F4 always;
//! - the input module: [`SETTINGS_MENU_OPEN`] keeps the game's keyboard,
//!   mouse and pads quiet while open, [`keys_to_hold`] adds the keys a
//!   cutscene skip holds, [`scripted_keys`] hands over test keys;
//! - [`hold_frame`]: the frame freeze shows the same frame again.

pub mod hooks;
mod input;
pub mod keynames;
mod rows;
mod settings;
mod shvi;
mod trainer;
mod game;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod ui;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub use input::{scripted_click, scripted_keys, window_message};

/// The overlay is open (the trainer or the settings): the game gets no
/// keyboard, mouse or pad meanwhile (read by the input module). The name is
/// the F1 menu's, which this overlay replaces.
pub static SETTINGS_MENU_OPEN: AtomicBool = AtomicBool::new(false);
/// Counts changes of the mouse and keyboard bindings (`K6_BIND_...`,
/// `K6_MOUSE_...`) made in the overlay: the input module reads them again
/// when it moves.
pub static MNK_BINDINGS_CHANGED: AtomicU32 = AtomicU32::new(0);

/// Draws the overlay over `back` (in `state`, left in it) in `list`, the
/// present's open command list. Call once per present; returns whether it
/// drew (then a saved frame should be read from the back buffer).
#[cfg(windows)]
pub fn frame(
    device: &windows::Win32::Graphics::Direct3D12::ID3D12Device,
    list: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList,
    back: &windows::Win32::Graphics::Direct3D12::ID3D12Resource,
    size: (u32, u32),
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    state: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
) -> bool {
    if !enabled() {
        return false;
    }
    static OVERLAY: Mutex<Option<ui::Overlay>> = Mutex::new(None);
    let mut guard = OVERLAY.lock().unwrap_or_else(|e| e.into_inner());
    let overlay = guard.get_or_insert_with(ui::Overlay::new);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| overlay.frame(device, list, back, size, format, state))) {
        Ok(drew) => drew,
        Err(_) => {
            tracing::error!("overlay: a frame panicked; the overlay is off for this run");
            DISABLED.store(true, Ordering::Relaxed);
            SETTINGS_MENU_OPEN.store(false, Ordering::Relaxed);
            false
        }
    }
}

static DISABLED: AtomicBool = AtomicBool::new(false);

/// `K6_OVERLAY=0` turns the overlay off (F1 and F4 then reach nothing).
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !DISABLED.load(Ordering::Relaxed) && *ON.get_or_init(|| std::env::var_os("K6_OVERLAY").is_none_or(|v| v != "0"))
}

/// Whether the overlay's window is on the screen (open or frozen): frame
/// generation stays off then, so the generated frames never smear it.
pub fn ui_on_screen() -> bool {
    SETTINGS_MENU_OPEN.load(Ordering::Relaxed) || paused()
}

// ------------------------------------------------------------ frame freeze

static PAUSED: AtomicBool = AtomicBool::new(false);
static PAUSED_AT: Mutex<Option<Instant>> = Mutex::new(None);
static STEPS: AtomicU32 = AtomicU32::new(0);
/// The longest freeze: the title's GPU watchdog gives up after 30 s.
const PAUSE_MAX: Duration = Duration::from_secs(20);

pub(crate) fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

pub(crate) fn set_paused(on: bool) {
    *PAUSED_AT.lock().unwrap_or_else(|e| e.into_inner()) = on.then(Instant::now);
    PAUSED.store(on, Ordering::Relaxed);
}

pub(crate) fn pause_left() -> Option<Duration> {
    PAUSED_AT.lock().unwrap_or_else(|e| e.into_inner()).map(|at| PAUSE_MAX.saturating_sub(at.elapsed()))
}

pub(crate) fn step() {
    if !paused() {
        set_paused(true);
    } else {
        STEPS.fetch_add(1, Ordering::Relaxed);
        // A step starts the time again.
        *PAUSED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// After a present: whether to show the same frame again (frozen). The
/// present calls this in a loop, presenting again (and drawing the overlay)
/// while it says so; it sleeps a little each time.
pub fn hold_frame() -> bool {
    if !paused() {
        return false;
    }
    if pause_left().is_some_and(|left| left.is_zero()) {
        set_paused(false);
        tracing::warn!("frame freeze ended by itself (20 s)");
        return false;
    }
    if STEPS.load(Ordering::Relaxed) > 0 {
        STEPS.fetch_sub(1, Ordering::Relaxed);
        return false;
    }
    std::thread::sleep(Duration::from_millis(15));
    true
}

// ------------------------------------------------------------ held keys

static HELD: Mutex<Vec<(u8, Instant)>> = Mutex::new(Vec::new());

/// Holds `vk` in the title for `hold` (the cutscene skip).
pub(crate) fn hold_key(vk: u8, hold: Duration) {
    HELD.lock().unwrap_or_else(|e| e.into_inner()).push((vk, Instant::now() + hold));
}

/// The keys the overlay holds in the title now (the input module adds them
/// to the scripted keys: keyboard and the first pad by the stand-in table).
pub fn keys_to_hold() -> Vec<u8> {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    held.retain(|(_, until)| *until > now);
    held.iter().map(|(vk, _)| *vk).collect()
}
