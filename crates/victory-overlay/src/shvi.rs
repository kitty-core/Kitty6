//! ScriptHook VI as the trainer's way to the title's script natives.
//!
//! ScriptHook VI (github.com/modpapi/scripthook-vi, by modpapi) is a separate
//! project: a script hook and NativeDB for this title's build 1.0.2.1. Its
//! code has no licence, so none of it is here: the player puts its
//! `shvi_core.dll` beside the game (`scripts\kitty6.ps1` passes it in
//! `VICTORY_LOAD_DLLS`, which the loader loads before the title runs), and we
//! talk to it through the C table it exports (`shvi_get_api`, its stable ABI
//! 1.x, `sdk/include/shvi/shvi.h`): a tick callback on the game's script
//! thread, and natives called by name hash (`native_init`, `native_push64`,
//! `native_call`, the ScriptHookV way). Which natives exist and how their
//! arguments are laid out comes from its NativeDB (CC BY 4.0) and its
//! trainer's notes (`docs/TRAINER.md`).
//!
//! Natives run only inside our tick ([`tick`]), which ScriptHook VI calls on
//! the game thread once a frame while the story mode is up; the overlay only
//! queues commands for it ([`crate::game`]).

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// `shvi_api` as `shvi.h` (ABI 1.7) lays it out; fields are append-only and
/// `size` says which exist.
#[repr(C)]
struct Api {
    size: u32,
    abi_major: u16,
    abi_minor: u16,
    log: unsafe extern "C" fn(*const u8),
    game_name: unsafe extern "C" fn() -> *const u8,
    game_build: unsafe extern "C" fn() -> u32,
    is_blocked: unsafe extern "C" fn() -> i32,
    script_register: *const c_void,
    module_unregister: unsafe extern "C" fn(*mut c_void),
    script_wait: *const c_void,
    native_init: unsafe extern "C" fn(u64),
    native_push64: unsafe extern "C" fn(u64),
    native_call: unsafe extern "C" fn() -> *mut u64,
    global_ptr: *const c_void,
    keyboard_register: *const c_void,
    // 1.1
    tick_register: unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(*mut c_void), *mut c_void) -> i32,
    // 1.2
    world_get_all: *const c_void,
    entity_ptr: *const c_void,
    // 1.3
    static_ptr: *const c_void,
    // 1.4
    present_register: *const c_void,
    present_unregister: *const c_void,
    // 1.5
    native_exists: unsafe extern "C" fn(u64) -> i32,
}

const ABI_MAJOR: u16 = 1;
/// The table must reach `native_exists` (ABI 1.5).
const NEEDED: usize = std::mem::offset_of!(Api, native_exists) + std::mem::size_of::<usize>();

static API: AtomicPtr<Api> = AtomicPtr::new(std::ptr::null_mut());

/// Where ScriptHook VI stands, for the rows' "why not".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// No `shvi_core.dll` in this process.
    NotLoaded,
    /// Loaded; its table is too old (below ABI 1.5) or another major.
    TooOld,
    /// Loaded; our tick is not registered yet (it starts with the title).
    Starting,
    /// Registered; no tick lately (the title screen, a load, the game not ready).
    Waiting,
    /// Ticking: natives can be called.
    Ready,
    /// It stopped itself (an online session was detected).
    Blocked,
}

static STATE: AtomicU8 = AtomicU8::new(0);
/// When our tick last ran (ms since [`epoch`]), 0 never.
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

pub(crate) fn status() -> Status {
    let api = API.load(Ordering::Acquire);
    match STATE.load(Ordering::Relaxed) {
        0 => Status::NotLoaded,
        1 => Status::TooOld,
        2 => Status::Starting,
        _ => {
            // SAFETY: a table ScriptHook VI keeps for the process's life.
            if !api.is_null() && unsafe { ((*api).is_blocked)() } != 0 {
                return Status::Blocked;
            }
            let last = LAST_TICK_MS.load(Ordering::Relaxed);
            let now = epoch().elapsed().as_millis() as u64;
            if last != 0 && now.saturating_sub(last) < 1500 { Status::Ready } else { Status::Waiting }
        }
    }
}

/// The plain-words reason a native feature cannot run now, `None` when it can.
pub(crate) fn why_not() -> Option<String> {
    Some(
        match status() {
            Status::Ready => return None,
            Status::NotLoaded => "needs ScriptHook VI: not loaded (put shvi_core.dll in the shvi folder beside the game; docs/overlay.md)",
            Status::TooOld => "needs ScriptHook VI with ABI 1.5 or later: the loaded one is older",
            Status::Starting => "ScriptHook VI is loaded and still starting",
            Status::Waiting => "ScriptHook VI is waiting for the story mode (title screen or loading)",
            Status::Blocked => "ScriptHook VI stopped itself (it saw an online session)",
        }
        .to_owned(),
    )
}

/// Ticks so far (the status chip shows it).
pub(crate) fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

/// Starts looking for ScriptHook VI in the background (once): the DLLs of
/// `VICTORY_LOAD_DLLS` that export `shvi_get_api`, then our tick registered
/// as soon as its core takes it.
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        epoch();
        let Ok(list) = std::env::var("VICTORY_LOAD_DLLS") else { return };
        let paths: Vec<String> = list.split(';').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect();
        if paths.is_empty() {
            return;
        }
        let _ = std::thread::Builder::new().name("k6-overlay-shvi".into()).spawn(move || attach(&paths));
    });
}

#[cfg(windows)]
fn attach(paths: &[String]) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let deadline = Instant::now() + Duration::from_secs(600);
    let mut said = false;
    while Instant::now() < deadline {
        for path in paths {
            let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            // SAFETY: a terminated path; the module, if loaded, stays loaded.
            let module = unsafe { GetModuleHandleW(wide.as_ptr()) };
            if module.is_null() {
                continue;
            }
            // SAFETY: a terminated name in a loaded module.
            let Some(get) = (unsafe { GetProcAddress(module, c"shvi_get_api".as_ptr().cast()) }) else { continue };
            // SAFETY: `shvi_get_api(uint32_t abiMajor) -> const shvi_api*`, as shvi.h declares it.
            let get: unsafe extern "C" fn(u32) -> *const Api = unsafe { std::mem::transmute(get) };
            // SAFETY: as above.
            let api = unsafe { get(u32::from(ABI_MAJOR)) }.cast_mut();
            if api.is_null() {
                STATE.store(1, Ordering::Relaxed);
                continue;
            }
            // SAFETY: the table's header, then fields its size says exist.
            let (size, major, minor) = unsafe { ((*api).size as usize, (*api).abi_major, (*api).abi_minor) };
            if major != ABI_MAJOR || size < NEEDED {
                STATE.store(1, Ordering::Relaxed);
                tracing::warn!(path, major, minor, size, "ScriptHook VI's table is too old for the trainer (needs ABI 1.5)");
                return;
            }
            if STATE.load(Ordering::Relaxed) < 2 {
                STATE.store(2, Ordering::Relaxed);
                tracing::warn!(path, major, minor, "ScriptHook VI found; the trainer registers its tick when the core is up");
            }
            API.store(api, Ordering::Release);
            // Any address inside our exe names us as the owner.
            static ANCHOR: u8 = 0;
            // SAFETY: a function of ours with the callback's signature, for the process's life.
            let rc = unsafe { ((*api).tick_register)((&raw const ANCHOR).cast_mut().cast(), tick, std::ptr::null_mut()) };
            if rc == 0 {
                STATE.store(3, Ordering::Relaxed);
                tracing::warn!(path, "trainer: tick registered with ScriptHook VI");
                // SAFETY: a terminated message.
                unsafe { ((*api).log)(c"Kitty6 overlay: trainer tick registered".as_ptr().cast()) };
                return;
            }
            if !said {
                said = true;
                tracing::info!(rc, "ScriptHook VI's core is not up yet; retrying");
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(not(windows))]
fn attach(_: &[String]) {}

/// Our tick: on the game thread, inside ScriptHook VI's tick callbacks, so
/// natives are allowed (waits are not). A panic stops at this frame.
unsafe extern "C" fn tick(_: *mut c_void) {
    LAST_TICK_MS.store(epoch().elapsed().as_millis().max(1) as u64, Ordering::Relaxed);
    TICKS.fetch_add(1, Ordering::Relaxed);
    let api = API.load(Ordering::Acquire);
    if api.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| crate::game::tick(&Natives { _private: () }));
}

/// The atStringHash ScriptHook VI binds names under, with its tag:
/// `SHVI_ENGINE_HASH_TAG | atStringHash(name)` (`shvi.h`, `shvi_engine_hash`).
pub(crate) fn engine_hash(name: &str) -> u64 {
    const TAG: u64 = 0x5649_0000_0000_0000;
    TAG | u64::from(joaat(name))
}

/// Jenkins one-at-a-time over the lower-cased name, `\` as `/` (the
/// title's model, weapon and weather names hash the same way).
pub(crate) fn joaat(name: &str) -> u32 {
    let mut h: u32 = 0;
    for c in name.bytes() {
        let c = match c {
            b'A'..=b'Z' => c + 32,
            b'\\' => b'/',
            c => c,
        };
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Whether ScriptHook VI's table binds `name` (any thread). Cached a second.
pub(crate) fn exists(name: &str) -> bool {
    let api = API.load(Ordering::Acquire);
    if api.is_null() || STATE.load(Ordering::Relaxed) < 3 {
        return false;
    }
    static CACHE: Mutex<Option<(Instant, std::collections::HashMap<String, bool>)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let (at, map) = cache.get_or_insert_with(|| (Instant::now(), Default::default()));
    if at.elapsed() > Duration::from_secs(2) {
        map.clear();
        *at = Instant::now();
    }
    *map.entry(name.to_owned()).or_insert_with(|| {
        // SAFETY: any thread may ask (shvi.h, ABI 1.5).
        unsafe { ((*api).native_exists)(engine_hash(name)) != 0 }
    })
}

/// A script entity reference (16 bytes: two cells).
pub(crate) type Ent = [u64; 2];

/// The handle the tick hands to game code: natives are only callable through it.
pub(crate) struct Natives {
    _private: (),
}

/// One argument cell.
#[derive(Clone, Copy)]
pub(crate) enum A {
    I(i32),
    U(u32),
    F(f32),
    B(bool),
    E(Ent),
    V([f32; 3]),
    P(*const c_void),
}

impl Natives {
    /// Calls `name` with `args`; the return cells (zeros when it is not bound).
    pub(crate) fn call(&self, name: &str, args: &[A]) -> [u64; 3] {
        let api = API.load(Ordering::Acquire);
        if api.is_null() {
            return [0; 3];
        }
        // SAFETY: inside our tick callback (the only place a `Natives` exists).
        unsafe {
            let a = &*api;
            (a.native_init)(engine_hash(name));
            for arg in args {
                match *arg {
                    A::I(v) => (a.native_push64)(v as i64 as u64),
                    A::U(v) => (a.native_push64)(u64::from(v)),
                    A::F(v) => (a.native_push64)(u64::from(v.to_bits())),
                    A::B(v) => (a.native_push64)(u64::from(v)),
                    A::E([lo, hi]) => {
                        (a.native_push64)(lo);
                        (a.native_push64)(hi);
                    }
                    A::V([x, y, z]) => {
                        (a.native_push64)(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32));
                        (a.native_push64)(u64::from(z.to_bits()));
                    }
                    A::P(p) => (a.native_push64)(p as u64),
                }
            }
            let r = (a.native_call)();
            if r.is_null() { [0; 3] } else { [*r, *r.add(1), *r.add(2)] }
        }
    }

    pub(crate) fn void(&self, name: &str, args: &[A]) {
        self.call(name, args);
    }

    pub(crate) fn int(&self, name: &str, args: &[A]) -> i32 {
        self.call(name, args)[0] as u32 as i32
    }

    pub(crate) fn float(&self, name: &str, args: &[A]) -> f32 {
        f32::from_bits(self.call(name, args)[0] as u32)
    }

    pub(crate) fn boolean(&self, name: &str, args: &[A]) -> bool {
        self.call(name, args)[0] & 0xFF != 0
    }

    pub(crate) fn vec3(&self, name: &str, args: &[A]) -> [f32; 3] {
        let r = self.call(name, args);
        [f32::from_bits(r[0] as u32), f32::from_bits((r[0] >> 32) as u32), f32::from_bits(r[1] as u32)]
    }

    pub(crate) fn ent(&self, name: &str, args: &[A]) -> Ent {
        let r = self.call(name, args);
        [r[0], r[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hash_as_the_title_does() {
        // Weather names whose hashes the title's scripts pass (ScriptHook VI's trainer data).
        assert_eq!(joaat("SUNNY"), 0x614A_1F91);
        assert_eq!(joaat("overcast"), 0xBB89_8D2D);
        assert_eq!(joaat("THUNDERSTORM"), 0x7C1C_4A13);
        assert_eq!(engine_hash("FOG") >> 48, 0x5649);
    }

    #[test]
    fn the_table_reaches_native_exists() {
        // 8 bytes of header, then one pointer a field up to native_exists (the 19th).
        assert_eq!(NEEDED, 8 + 19 * 8);
    }
}
