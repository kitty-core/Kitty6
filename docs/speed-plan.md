# Kitty6 speed plan (December 2026)

Most forks we ported from are gone (DMCA or deleted), and the one active fork (LNX-victory) is built on code
that has diverged from ours. From here, speed comes from our own work. This plan orders that work by what
the measurements say costs the most.

## Where a frame goes today

From the 2 h 23 min run on 2026-11-30: RTX 4070, Series S profile, DLSS Performance, frame generation 2x.

| | ms a frame (median, 5,400 draws) |
|---|---|
| **frame** | **57** (17.5 fps rendered, about 35 shown) |
| preparing (the submitting thread) | 31 |
| ↳ copies of title memory to the card | 13.8 (56 MB) |
| ↳ copy-back (shaders' writes back into title memory) | about 6.5 (about 1 MB: waiting, not bytes) |
| ↳ textures | about 1.5 |
| ↳ the rest of preparing (write watch, planning, recording) | about 9 |
| present (frame generation) | 7–16 |
| other waits | about 10 |

What is already fixed, for comparison:
- memory stays flat over 2+ hours (the placed-view leak)
- DLSS and frame generation have card memory reserved
- the frame-generation markers are off

**Goal:** a steady 30 fps rendered in the city (33 ms a frame). That means about 24 ms has to go, and
most of it is in preparing.

## Rules for every step

- One change at a time, behind a `K6_…` switch, **off by default** until a run shows it helps.
- Measure on the same route each time: opening boat scene, drive into the city, 10 minutes of open
  world. Use the launcher's Dev test preset, plus `K6_XFER_STATS=1`.
- A step is done when it is on by default, the picture is unchanged, and the gain is written in
  `docs/sync-pipeline.md`.
- Never lose correctness for speed. Copy-back shortcuts already broke faces here and in LNX-victory.

## Phase 1: measure what the copies are (about a day)

There's no point speeding up 56 MB a frame without knowing what it is.

1. **`K6_COPY_CENSUS=1`**: every 5 seconds, log the top 20 copies by bytes sent, with:
   - size
   - kind: card copy or PC copy, buffer or view window
   - how often it changes
   - how much of each send was really different (`K6_DELTA`'s line compare)
2. Check LNX-victory's finding on our side: is a single big buffer (theirs was 174 MB, 43% of refreshes)
   most of the cost?
3. **Split the "rest of preparing" 9 ms and the "other waits" 10 ms** into named parts in the frame line:
   write-watch asks, planning, recording, the waits for the card, the waits for the sender.

**Output:** a table in `docs/sync-pipeline.md` saying where the 56 MB and the 20 ms of unnamed time go.
Every later phase is ordered by it.

## Phase 2: send less (target −8 ms)

Depending on what phase 1 finds:

- **One or a few big buffers dominate:**
  - Give them their own path: compare and send only changed lines (`K6_DELTA`) on a helper thread,
    one frame ahead.
  - If the CPU only writes small parts of them, track those writes (the write watch already knows the
    pages) instead of re-reading the whole buffer.
- **Many small copies:**
  - Send them in one packed upload (`K6_LINE_PACK` already does this for lines) through one reused upload
    ring, instead of buffers that only grow.
- **Buffer-to-buffer copies the game makes on the CPU:**
  - Do them on the card when both sides already live there.
- **Fix the `K6_DELTA` face corruption first**, with a `K6_SYNC_VERIFY=N` check:
  - Every N frames, compare the card's side against the CPU's side for a few copies.
  - Log the first line that differs.
  - `K6_DELTA` can't be on by default until this is clean.

## Phase 3: copy back only what the game reads (target −5 ms)

- **`K6_READ_DETECT=1`**: the community's detector, done per buffer.
  - Trim the copy-back buffers' pages from the working set.
  - Check twice a second which pages came back (`QueryWorkingSetEx`).
  - A buffer whose pages never come back isn't read by the game.
- **Stop copying back buffers that aren't read.**
  - Re-arm one the moment any of its pages comes back.
  - The worst case is one frame of stale data in that buffer.
- **Never skip by memory type alone.** That broke faces in LNX-victory (`VICTORY_UNIFIED_BACK`).
- **The copy-back is mostly waiting for the card:**
  - With fewer buffers copied back, also wait on a per-buffer fence instead of the whole submission.

## Phase 4: take work off the submitting thread (target −5 ms)

- **Ask which pages changed once per frame, not per submission.**
  - Sort and merge the ranges first: `watch::ask_rest` compares every range against every earlier one.
- **Keep a list of touched card copies** instead of walking all of them each submission.
  - This is the idea from fayberr and voidopcode. Re-implement it, since those repos are gone.
- **`VICTORY_SUBMIT_SPLIT` is in, and `VICTORY_ASK_FIRST` is in but off.**
  - Measure `ASK_FIRST` on the route.
  - LNX-victory saw the split move 4.5 ms off the submitting thread, while the refreshes grew by as much.
  - So pair it with phase 2.

## Phase 5: present and frame pacing (target −3 ms, smoother)

- Measure `VICTORY_TEARING=0` against the default.
- Find why the present takes 7–16 ms with frame generation:
  - Streamline's "Frame rate over 100 ms, resetting frame timer" warnings.
  - The backbuffer-extent warning (`sanitizeResourceExtent`): pass the extent.
- Test NVIDIA driver 617.42 against 621.xx. LNX-victory reports that 621 stutters.

## Phase 6: hotloads in pieces (smoother, fewer spikes)

When the game streams in a burst of new data:
- Data the current frame draws goes now.
- The rest waits in a queue that drains on the card's copy queue under a per-frame limit
  (`K6_SYNC_BUDGET_MB`).
- Anything that's about to be drawn jumps the queue.

This turns 300 MB spikes into several smaller frames. It targets the 3–8 fps drops in missions, not the
median.

## Alongside: stability and the trainer

- **Crash breadcrumb:** keep the last 16 natives the trainer called and print them with any crash.
  - The 2 h 23 min run died in a trainer native: weather hold, clock, pedestrian density 2.0x.
  - Clamp pedestrian and traffic density to 1.0 until shown safe.
- **The open-world crash at `+0x23cf683`** (a null write after a 24-second stall, free RAM under 1 GB):
  - Watch for a repeat.
  - If it repeats, read the title code there.
- **Choppy audio after 20+ minutes:** check again now that memory is flat.

## Order and checkpoints

| # | Step | Expected | Checkpoint |
|---|---|---|---|
| 1 | Copy census, split of unnamed time | knowledge | table in sync-pipeline.md |
| 2 | `K6_SYNC_VERIFY`, fix face corruption | correctness | verify clean on the route |
| 3 | Phase 2 path for the biggest copies | −8 ms | copies under 6 ms |
| 4 | Read detector and per-buffer copy-back | −5 ms | copy-back under 2 ms |
| 5 | Once-per-frame asks, touched list | −5 ms | preparing under 20 ms |
| 6 | Present: tearing, extent, driver | −3 ms | present under 5 ms |
| 7 | Hotload queue | fewer spikes | p10 fps over 20 |

After steps 3–5, preparing should be around 15–18 ms. With the present fixed, that puts the city at 28–32
fps rendered (about 60 shown with frame generation).

## Status (2026-12-05)

Phase 1 is done from the existing logs (see "Copy census" in `docs/sync-pipeline.md`). On the submitting
thread's 50 ms a frame (median, waits included):

| | ms |
|---|---|
| refreshes (9,000 a frame in 45 flushes, 88% known to copy nothing) | 12 |
| waiting for flights (fills refused for card steps) | 10 |
| copies and fills | 2 |
| planning steps done on the card | 4.5 |
| asking the write watch | 4.1 |
| putting the title's bytes under flights' writes | 4.1 |
| copies in the card's memory | 3.1 |

Checked and ruled out: the 174 MB heap's own refresh is about 0.17 ms each time (2.5 ms a frame in total), so
the refresh time is per-flush overhead, not one big copy. The low-fps seconds (11 of 1,556) look like the
median with more draws, not transfer spikes.

Test queue (one run each, existing switches first):
1. `VICTORY_PLACED_READS=1` + `VICTORY_ASK_FIRST=1`. They show on separate log lines: the waits for flights,
   and the asking.
2. `VICTORY_FILL_TITLE=1` (the heap's ring of constants).
3. Code, decided by a `kitty6-prof` sample of the city: the refresh flush's per-entry cost.
