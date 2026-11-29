# Kitty6 log (k6-fox, on foxhound)

Newest first. Measured on one PC: RTX 4070 12 GB, 32 GB RAM, Windows 11; diagnostics build, Series S profile, no
DLSS unless said otherwise. "In world" in the tables below means 2,500 draws or more a frame, as the logged F3
panel counts them. The log of the earlier, VIctory-7900XTX-based Kitty6 is on the `legacy-dev` branch.

## 2026-11-29 (evening): launcher redesign, in-game overlay

- Launcher redesigned (Inter, the Kitty6 mark: a 6 drawn as one swoop with a cat's head in its bowl); fits every
  page from 960x600 to 1920x1080 at 100 to 150% scaling (checked with its `--screenshot` mode).
- In-game overlay merged (crates/victory-overlay, egui with a D3D12 painter): F1 settings, F4 trainer;
  `VICTORY_LOAD_DLLS` loads ScriptHook VI (modpapi/scripthook-vi) for the trainer's natives. A run to frame 8,192
  with it built in played normally; the window itself is not yet seen in game (saved frames leave it out).
  `scripts\kitty6.ps1` gives it SAVE AND RESTART (`VICTORY_MENU_PLAY`, `VICTORY_MENU_ARGS`) and loads
  `shvi\shvi_core.dll` beside the title's folder when present.

## 2026-11-29: launcher, mouse and keyboard

- The Kitty6 launcher (`tools/kitty6-launcher`, egui): setup checklist, settings, controls, play, logs; shares
  `victory-settings.txt` with the coming F1 menu, which `scripts\kitty6.ps1` now applies at every start.
  `--selftest` passes on this PC (title, build, Streamline, GPU, RAM found).
- Mouse and keyboard controls on by default and the window options (fullscreen, mouse capture, English IME),
  ported from trustno1-coder/VIctory-NVIDIA (ItsMK1, superboynick, wike1701). Not yet tried in game.
- Stopped early for the usage limit: the F1 menu, the transfer work (delta copies of title memory) and dynamic
  scaling; their branches are kept.

## 2026-11-28 (evening): DLSS Frame Generation runs, no frame rate limit

- **Frame generation on this PC** (run `fox-fg`, 18 minutes, played; DLSS Quality, 2x, no limit): DLSS Super
  Resolution, Frame Generation and Reflex load from Streamline 2.14.16 (driver 610.88, hardware GPU scheduling
  on); 12,027 presents with frame generation on, 19,911 frames shown by them (1.66 a present: 2 when it runs
  steadily, 1 after a stall). It is off in menus and loading screens (no upscaling there) and on from the first
  upscaled frame.
- Frames rendered with DLSS Quality on: under 2,500 draws 32.8 fps (past the old 30 cap), 2,500 to 4,500 draws
  21.8, 4,500 to 6,000 draws 18.7, 6,000 and more 17.6; card memory 8.7 to 9.4 of 10.8 GB, private RAM 22 to 25
  GB. Frame generation doubles what reaches the screen from those.
- **No frame rate limit** works: the menus ran at over 300 fps.
- The F3 panel and the window title now show the rate that reaches the screen when frame generation runs
  ("FPS n SHOWN (m RENDERED)"); before they counted our frames only. Streamline's count of frames shown includes
  ours, so the shown rate is ours times frames per present.
- `scripts
ecord.ps1`: footage of a run, grabbed and encoded on the card (ffmpeg's ddagrab, NVENC), frame
  generation's frames included.

## 2026-11-28: paired water shaders in game, a 4-minute prepare

- **Checked in game**: `926c46bab3b86bd6` and `a10179ab7eda0dc3` translate and build host pipelines; `926c46` is
  bound from frame 4,667. Frames saved on the first boat ride (wake, sun glint, far islands) show no faults.
  `6b82bc7d22016cb5` is still refused, as expected (see below).
- **Prepare after the build took 249 s** (3,412 pipelines), not the 20 minutes of before.
- That run's frame rate (21.3 fps at 4,038 draws) is not a measurement: a build ran beside it.
- **16 picture fixes ported from trustno1-coder/VIctory-NVIDIA** (each commit names its PR and author):
  #1197, #1264, #1183, #703, #938, #686, #656, #892, #902, #903, #932, #428 (reflections and the NaN scrub
  only), #534, #222, #865, #243, plus fxceless's refused-on-panic pipeline build. Two did not apply: foxhound
  has neither the volatile load nor the pooled upload chunk's card address they fix. #1197 makes every
  whole-cell window 2 MiB longer (`VICTORY_WINDOW_REACH_KB=0` turns it off): watched for RAM. #534 clamps
  pixel colour to +-65,024 (`VICTORY_HDR_CLAMP`). Tests: victory-gpu 477 pass (the 2 that fail on plain
  foxhound still do), victory-shader 302 pass. In-game check below when it is done.
- **The ports in game** (run `fox-t1`, 10 minutes, launch to the open world): frame rate per band of draws as
  before them (3,000s: 24.1 fps against 24.5; 4,000s: 22.4 against 23.6; 5,000s: 21.7 against 20.6), the busiest
  open world reached at 6,000 to 8,000 draws 16 to 19 fps; private RAM about 1.8 GB higher (24 GB), #1197's cost.
  Cutscene and boat-ride frames: no faults. Red specks on some clothing were seen while playing; not in the saved
  (half-size) frames, nor more red pixels than before the ports: open.
- `scripts\kitty6.ps1` runs without a frame rate limit by default (`VICTORY_FRAME_INTERVAL_MS=0`; `-Cap`,
  `-Fps <n>`); those switches no longer force a new prepare. NVIDIA's Streamline SDK 2.14.16 installed for DLSS
  Frame Generation; the RTX 4070 allows 2x (3x and 4x need RTX 50).
- README charts from `fox-t1`.
- `tools/charts/charts.py` redone for this base: one run second by second (fps over draws), memory, and fps by
  scene load against the old tree.

## 2026-11-27 (evening): paired wave64 form, prepare only when the translator changes

- **Vice-Tay's paired wave64 form ported** (TaynanGT/Vice-Tay PR #208, by way of the old Kitty6 tree), on by
  default for his 29 programs plus `a10179ab7eda0dc3`. Offline (`victory translate --validate`, 32-lane host)
  all 30 translate and validate. Of the three programs foxhound refused ("no wave32 lowering"):
  `926c46bab3b86bd6` (water, submerged) and `a10179ab7eda0dc3` (water volume portals) now translate;
  `6b82bc7d22016cb5` (`CS_CollectTriangles_Meshlets`, groups of 1024) does not: its shared memory is full, it
  uses a returning LDS atomic the paired form lacks, and its 16 console waves would all have to meet at its
  barriers. victory-shader tests: 300 pass (three GPU tests failed for card memory while the game ran and pass
  alone). **Not yet checked in game**: the capture run was paused.
- **Why every build cost a 20-minute prepare**, two causes:
  1. The translator's fingerprint (`crates/victory-gpu/build.rs`) hashed all of `Cargo.lock`, so a new
     dependency anywhere (our probe's) made every translation stale. It now hashes only the lock entries
     `victory-shader` is built from (20 of 100 packages).
  2. `victory warm` puts the 88,614 known pipelines in the driver's cache, which does not keep them: 300
     pipelines warmed hours before, by the same executable, compiled again (median 44 ms, 10% over 2.7 s).
     The pipelines runs use last in the layer's own library, keyed by what they hold.
  The launcher now reads the fingerprint (`victory warm --limit 0`, one second), prepares only when it changed,
  and then warms the pipelines runs drew with (3,571) instead of all; `-FullWarm` as before.
- **Graphics check** from frames the layer saved (`VICTORY_CAPTURE` with `VICTORY_CAPTURE_FRAMES`): opening
  cutscenes (faces close up, an interior) and the first boat ride (water, sky, bridge, HUD) show no faults. Dark
  streaks on the water by the mangroves are floating debris. Every dropped draw at those places is the
  ray-tracing structure builder, which foxhound leaves off on purpose.

## 2026-11-27 (afternoon): where foxhound's frame goes

Same place for every run below: the opening cutscene the scripted Enter keys reach (`VICTORY_KEYS='28:Enter,34:Enter'`),
3,400 to 4,100 draws.

| Run | fps | draws | submit busy | "GPU busy" | note |
|---|---|---|---|---|---|
| k6-fox, our layer on (probe, panel, mods) | 24.5 | 3,687 | 32.5 ms | 37.3 ms | plain foxhound did about 23 at 3,500 draws |
| card copies 3,072 MB, windows 1,536 MB | 22.8 | 4,013 | 39.0 ms | 37.8 ms | card and shared memory exactly as before: the caps were never reached |
| `VICTORY_BARRIER_TEST=groups` (674 full-card waits a frame left out) | 22.6 | 4,067 | 36.2 ms | 38.2 ms | no change: the waits are not the cost |
| `K6_TRIM_DRIVER_CACHE_S=60` | 22.1 | 4,074 | 36.0 ms | 39.3 ms | free RAM 1.1 to 3.4 GB, frame rate unchanged |

- Our ported pieces cost nothing measurable: none of them shows in a 30-second stack sample of every thread
  (`kitty6-prof`).
- **The panel's "GPU busy" overstates the card**: it is the frame minus the stretches a clock thread sees the
  queue empty, noted when that thread wakes; with 5 to 20 submissions a frame most idle time is missed. The card
  itself (`nvidia-smi`) shows 100% busy at 95 of 215 W, memory controller about 11%, PCIe in 4 to 6 GB/s.
- Per-command card time (`VICTORY_GPU_TIMING`) is spread over about 1,150 programs, none over 1.2 ms a frame: no
  single shader to cut.
- RAM in heavy scenes: the layer's private memory 19.8 GB, about 1 GB of the PC free; 3.3 GB of it is the NVIDIA
  shader cache file mapped into the process; copies of title memory 3.5 GB; host copies of title textures 3.9 GB.
- Frame timeline (`VICTORY_TIMELINE`): on the critical chain of a frame, "a copy's refresh" (the submitting
  thread bringing its copies of title memory up to date) is the largest part, 4 to 6 ms. That and RAM are next.

## 2026-11-27 (midday): foxhound becomes the base

- foxhound (readmet3xt-lab) in the open world on this PC: about 23 fps at 3,500 draws on a first start, against
  about 12 on the old Kitty6 tree; 20 fps average over a played open-world stretch, 12 to 18 at 7,200 draws.
- Kitty6's own layer moved onto it, keeping foxhound's version wherever both do something: `K6_MAX_STEP_MS`,
  `K6_LOG_FILE`, the RAM switches, the probe, `probe-report`, the overlay, `kitty6-prof`, charts, `K6_PANEL_LOG`,
  renderer mods (`VICTORY_MODS`), `scripts\kitty6.ps1`.
