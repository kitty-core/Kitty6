//! What the overlay asks of the rest of the layer. The crates that own a
//! control register it here once (the GPU crate: the F3 panel, the renderer
//! mods, the frame cap; the input module: nothing yet), so this crate needs
//! none of them. A control nobody registered shows as unavailable.

use std::sync::OnceLock;
use std::time::Duration;

macro_rules! hook {
    ($store:ident, $set:ident, $get:ident, $ty:ty, $what:literal) => {
        static $store: OnceLock<$ty> = OnceLock::new();
        #[doc = concat!("Registers ", $what, " (once; later calls are ignored).")]
        pub fn $set(f: $ty) {
            let _ = $store.set(f);
        }
        pub(crate) fn $get() -> Option<$ty> {
            $store.get().copied()
        }
    };
}

hook!(PANEL, set_panel, panel, (fn() -> bool, fn(bool)), "the F3 stats panel: whether it is shown, and show or hide it");
hook!(MODS, set_mods, mods, (fn() -> bool, fn() -> bool), "the renderer mods (`VICTORY_MODS`): whether they are on, and toggle them");
hook!(FRAME_CAP, set_frame_cap, frame_cap, fn(Option<Duration>), "the run-time frame cap (`None`: no cap)");
hook!(FRAMEGEN_LIVE, set_framegen_live, framegen_live, fn() -> bool, "whether DLSS Frame Generation runs in this start");
