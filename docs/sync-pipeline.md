# Kitty6 sync pipeline (plan)

The layer keeps a copy of title memory for the card. Each submission it finds what the title's CPU
changed, sends that up, and copies back what shaders wrote. In heavy scenes that work, on the
submitting thread, is what holds the frame rate down. It is not the card and not recording draws:
the card shows 100% busy at 95 of 215 W, and the list recorders are 72% idle. Profiling puts 24.8% in
`Host::submit` and 10.3% in `shadow::wide` (write-watch asks, `safe_copy`, event waits). Streaming
loads ("hotloads") make it worse: a burst of new data goes up in one frame and the frame stalls.

Goal: **the same data reaches the card, in less work per frame and smaller pieces at a time**, with the
submitting thread doing as little of it as possible.

## Today's pieces

Already on k6-fox, which the pipeline builds on:

| Piece | Switch | State |
|---|---|---|
| 64-byte line compare, only changed lines sent | `K6_DELTA` | on in settings; suspected cause of the noisy-face corruption |
| Changed lines packed, one dispatch per copy | `K6_LINE_PACK` | on with `K6_DELTA` |
| Next submission prepared while one is sent | `VICTORY_SUBMIT_SPLIT` | foxhound port; +2-5 fps in cutscenes |
| Nearby changed page pieces copied as one | (trustno1 #2971) | on |
| Small copies by SSE2 | `VICTORY_SMALL_COPY` | on |
| Copies split across threads from 256 KiB | `VICTORY_PARALLEL_COPY` | on |
| Skip copy-back into title memory | `K6_NO_COPYBACK` | experiment, unsafe; +1-2 fps only |

## Stages

```
 title CPU writes ──► 1 journal ──► 2 diff ──► 3 pack ──► 4 transport ──► card
                                                                   │
 card writes ◄──────────────────── 6 copy-back (only what is read) ◄┘
                         5 budget: what must go this frame, what can wait
```

### 1. Journal: one change list per frame, not per submission

- One write-watch ask per frame over **sorted, merged** ranges, instead of asking per submission.
  `watch::ask_rest` tests every range against every earlier one, which is O(n²); a sort and sweep
  fixes it.
- Our own writes (`watch::wrote`, the title's buffer copies done by us) go in directly, as today.
- Card copies are taken from a list of touched copies, not by walking all of them. That is the idea
  in fayberr `f7bdf34be` and voidopcode `765d4dada`: port it first.
- Output: per copy, a sorted list of dirty 4 KiB page runs. It is built on a helper thread, one frame
  ahead (`SUBMIT_SPLIT`'s split point).

### 2. Diff: find the changed lines, off the submitting thread

- `delta.rs`'s AVX2 compare of 64-byte lines over the journal's pages only, on the wide threads.
- **Fix correctness first.** Add `K6_SYNC_VERIFY=N`: every N frames, hash the card side against the
  CPU side for a few copies and log the first differing line, with its copy and offset. The suspect is
  a line the CPU side already matched because a shader's write was merged into it, while the card side
  was older (or the reverse). Verify must be clean before `K6_DELTA` is on by default.

### 3. Pack

- Today's line packs, plus runs of more than 4 KiB going as plain copies (as now).
- A **persistent upload ring**: one mapped upload heap, fence-recycled, in place of `shared_buffer`
  growing in 16 MiB steps and never shrinking. That growth is also a memory-leak suspect (see below).

### 4. Transport

- **Small and hot** (under ~64 KiB a copy, changing most frames): written straight into CPU-visible
  card memory (ReBAR, write-combined). There is no staging copy at all. See brothernog
  `VICTORY_BAR_SMART_MB` (`a76bfa5c6`) and our existing `VICTORY_WC_BAR`.
- **Lines**: the pack's scatter dispatch on the direct queue, as now.
- **Bulk and hotloads**: copy queue, async, fenced against the first submission that reads them.

### 5. Budget: hotloads in pieces

The core of "transfer less at once, same data":

- Each submission declares the ranges its draws read. Dirty data a submission **reads** goes now.
  Dirty data it **doesn't** read (streamed-in buffers and textures not drawn yet) goes into a
  backlog queue.
- The backlog drains on the copy queue under a per-frame byte budget (`K6_SYNC_BUDGET_MB`, default
  from measurement: start at 64 MB/frame), oldest first. A range is pulled forward the moment a
  submission reads it.
- A backlog entry that the CPU writes again before it goes up is sent once, with the newer bytes.
- Result: a 300 MB streaming burst becomes several frames of 64 MB instead of one 300 MB stall. The
  card never draws stale data, because anything read goes first.

### 6. Copy-back: only what the title reads

From the Reddit report: of 105 watched buffers, 64 were never touched by the CPU after startup, and
those carry most of the copy-back.

- `K6_READ_DETECT=1`: trim the pages of copy-back buffers from the working set, then check twice a
  second which have come back (`QueryWorkingSetEx`). A page that is back was touched. This changes no
  protections and moves no data.
- Buffers not touched for N seconds stop being copied back. **Re-arm** on a touch: a buffer marked
  "not read" keeps its pages out of the working set; when one comes back, copy-back resumes for that
  buffer. One late frame of stale data is the worst case.
- This replaces `K6_NO_COPYBACK` (all or nothing) with a per-buffer decision.

## Order of work

1. `K6_SYNC_VERIFY`; find and fix the `K6_DELTA` corruption.
2. Journal: sort/merge in `ask_rest`, touched-copy list (fayberr/voidopcode port), once per frame.
3. Copy-back read detector and per-buffer skip (biggest single gap, by the Reddit numbers).
4. Upload ring (also closes a leak suspect).
5. Budgeted backlog for hotloads.
6. ReBAR direct writes for small, hot copies.

Measure every step with a fixed route (boat scene, then the city), with `K6_XFER_STATS=1` and the
probe CSV: MB sent per frame, submit-thread ms, fps by draw band, private RAM.

## Memory leak (to confirm)

A report from elsewhere; not yet confirmed. To check from the monitored run's probe CSV:
`private_mb` over time in the same scene should be flat. A steady climb points at one of these:

- `shared_buffer` fetch and send buffers that grow in 16 MiB steps and are never given back.
- Copy-back fetch buffers (`f.buffer`, `work.fetched`) that grow the same way.
- Texture pool pieces kept as "resting".
- Host copies of title memory that is freed and reused at other addresses, if the old copy is never
  dropped.

The choppy audio after about 20 minutes, and slowdown in long sessions, fit a leak or growing
per-frame work. Foxhound 0.2.0-pre.4 fixed a "long-session slowdown", worth checking for a port.

## Run 2026-11-29 (25 min, launcher, K6_DELTA + LINE_PACK + SUBMIT_SPLIT)

In the world (1,000+ draws), medians per frame, p90 in brackets:

- 20.0 fps (26.2) at 4,870 draws; lowest 3-8 fps around 21 and 25 min (the first mission, 5,000-10,800 draws).
- **Preparing (submitting thread): 28.9 ms (37.3).**
  - Copies: 12.9 ms for 40.9 MB (about 3 GB/s).
  - Copy-back: 6.5 ms for 1.2 MB. That is waiting, not bytes.
  - Textures: 1.4 ms for 33.7 MB.
- `K6_DELTA` works where it applies: of 8.7 MB of written pages of card copies, 0.8 MB differed. The 41 MB
  of "copies" are not that refresh, so the next win is finding what they are and moving them to the card
  or into the delta path.
- **Leak**: private RAM 23.1 GB → 28.9 GB over 17 min. Host copies of title memory stayed 4.5-6.3 GB, so
  about 4.7 GB of growth is elsewhere. The log also says "private bytes grew 2113 MB while lists were
  made", which points at pipelines or the driver's cache. Free RAM fell to 1.7 GB.

## Run 2026-11-29 evening (45 min: first mission, drive to the city, police shootout)

All foxhound ports in, dev test preset, `VICTORY_FRAMEGEN_MARKERS=0`, frame generation set to 2x.

- In the world: **18.1 fps** median (13.8 at p10, 25.3 at p90) at 5,420 draws.
- Frame time **55 ms**, of which preparing takes 28 ms:
  - copies 12.6 ms for 53 MB
  - copy-back 6.8 ms
  - present about 12 ms
  - The rest is waits.
- **Card memory full**: textures grew to the budget (10,970 of 11,011 MB). DLSS failed 3,513 times "out of
  VRAM" (the output keeps the old picture), and frame generation stayed off (0 presents with it on).
  - Fixed: the texture line now keeps 1 GB free for DLSS, 1.5 GB with frame generation
    (`K6_DLSS_RESERVE_MB`).
- **Memory**: private RAM 25.6 → 30.0 GB in 40 minutes, about 110 MB a minute, half the earlier rate.
  - Host copies grew 4.8 → 7.0 GB of that.
  - Free RAM sat at 1.8–3 GB.
- No errors. Warnings, other than DLSS's:
  - 200 "texture picked by index changed after its upload with nothing to tell of it"
  - 29 pipeline creation methods not implemented

## Run 2026-11-30 (40 min, open world, crimes; crashed)

With the DLSS reserve and the frame-generation markers off by default:

- **DLSS works now**: 0 failed upscalings (28,409 done), against 3,513 "out of VRAM" failures before.
  Frame generation engaged: 2 frames shown for each one rendered.
- In the world: **18.2 fps rendered** (about 36 shown) at 6,140 draws. Frame time 55 ms:
  - preparing 32 ms
  - copies 14.4 ms for 59 MB
  - present about 9.6 ms
- **Memory**: private RAM 25.0 → 29.0 GB in 26 minutes; host copies grew 5.1 → 6.9 GB of that. Free RAM
  went as low as 574 MB. 8.4 GB of commit was still left at the end, so the crash was not Windows refusing
  memory.
- **Crash**: unhandled `0xc0000005` in the title's own code (`victory-image+0x23cf683`, a write to address
  0), on one of its threads (started at `+0x2215c35`).
  - It came after about 24 seconds with no frames logged: the game stalled first.
  - It is the first crash at this address in the logs.
  - Next step: find which call gave the title a null pointer, from the code at that address and what
    the thread called last. The suspects are an allocation or an HLE call that returned nothing
    while free RAM was under 1 GB.

## Run 2026-11-30 night (2 h 23 min, open world; crashed changing trainer settings)

- **The leak is gone.** Private RAM held at 27.4–29.4 GB for the whole run, with no climb after the first
  10 minutes. Host copies stayed at 6.3–7.5 GB.
- **No slowdown over time.** Rendered fps by 10-minute block went from 16.2 to 19.9 and stayed in that band
  through the second hour. Medians in the world: 17.5 fps rendered, frame 57 ms, preparing 31 ms, copies
  13.8 ms for 56 MB, present 7–16 ms, at 5,400 draws.
- **Crash: from the trainer, not the renderer.**
  - The sequence, within 12 seconds: "Pedestrian density 2.0x", "Clock set to 12:25", "Weather held: ON",
    then "Time frozen".
  - Half a second after the weather hold, a native the trainer called through ScriptHook VI faulted inside
    the title (`victory-image+0x29974e8`, reading `0x123`). The stack ran from our tick to `shvi_core`
    to the native handler at `+0x3cd53ec`.
  - ScriptHook caught that exception, but the game stopped drawing and ended 33 seconds later.
  - Not yet known which native it was. The weather call is the same form and hash ScriptHook's own trainer
    uses. A pedestrian density above 1.0 is the other suspect.
  - Next step: keep the last few natives the tick called (a breadcrumb), and print them with the crash.

## Copy census (phase 1, from the 2 h 23 min run's own log)

The diagnostics build already logs the census every second (`copystat`, `traffic`, the blame lines);
no new switch was needed. Medians over 1,556 seconds with 1,000+ draws:

- **One buffer is the traffic.** The title's 174 MB heap at `0x3d80000` is 20.1 of the 22.6 MB sent
  up a frame (89%), in about 744 pieces. It is refreshed whole about 15 times a frame (once per
  submission), so the write watch checks 11.1 GB of its pages a frame to find the 20 MB that changed:
  476 askings, 20 ms on all threads, plus 11 ms of page moves.
- **The submitting thread waits 11.2 ms a frame for the submission lock.** The holder is a settle:
  about once every 5 frames, a fill of upload memory reads bytes that flights in the air may still
  write, and the whole line waits for the card (10 ms a frame on average).
- **What those waits are for, summed over the run** (ms a frame, from the "waited for flights" lines):
  - 17.3: a fill reading `0xf0` bytes at `0x98fc54280`, refused for card steps with "a copy at its
    place in a list writes what it reads"
  - 7.6: fills in the 174 MB heap (its ring of constants), same refusal
  - 2.6 blocking fence waits, 1.8 presents and syncs, 1.4 another fill with the same refusal
- **Other named time:** 10 ms a frame mirroring descriptor records the title copied into its heaps;
  17 ms of guards and 27 ms of waits for the guards' lock (all threads); 13.9 ms from a present to the
  title's first list call (the title's own work).

**First test:** `VICTORY_PLACED_READS=1` (foxhound, off by default) does those fills on the card from
the bytes the placed copy reads, instead of refusing and waiting. Upstream measured 9–14 ms a frame
back in the boat scene; the skin-noise bug it caused once is guarded since (`PLACED_READER`). If the
picture holds, the next test is `VICTORY_FILL_TITLE=1` for the heap's ring of constants. After that
comes asking about the 174 MB heap once a frame instead of once per submission.

## A/B and profile in the city (2026-12-05, 7,000 draws, standing still)

`VICTORY_AB=20,VICTORY_PLACED_READS,VICTORY_ASK_FIRST,VICTORY_FILL_TITLE`, 19 phases (about 6 minutes) after
reaching the spot:

| switch | mean frame on | off | |
|---|---|---|---|
| `VICTORY_PLACED_READS` | 60.5 ms | 59.3 | +1.1 |
| `VICTORY_ASK_FIRST` | 58.7 | 61.0 | −2.3 (its phases had fewer draws) |
| `VICTORY_FILL_TITLE` | 59.5 | 60.3 | −0.8 |

None of these is clearly better here. Waits for flights in this spot were only 0.2–0.4 ms a frame with or
without them, so the 17 ms fill waits of the 2 h 23 min run belong to other scenes (missions, cutscenes).
`PLACED_READS` did take effect (9–11 fills a frame read by source).

**`kitty6-prof` (30 s, 50 Hz) of the submitting thread (`victory-submit`):**
- running 42%
- **waiting on a card fence inside frame generation's present (Streamline DLSS-G → nvapi), 34%**
- waiting for the wide threads 8%; the guards' lock 4%; `AskedFirst::wait` 3%

The present goes "into the line" of the queues (`queue::behind`), so it runs on the submitting thread. Each
DLSS-G present takes 11–17 ms (longest 22 ms), and nothing of the next frame is prepared meanwhile. The card
shows 100% busy at 78 of 215 W, and the relay thread idles about 40 ms a frame waiting for flights: the card's
queue timeline is long, but not with heavy work.

Next: the same spot with frame generation off, to see what the present costs. After that, a run with
`VICTORY_GPU_TIMING=1` to see what fills the card's timeline.

**Follow-ups the same day:**
- Frame generation off: 19.1 fps rendered against about 17.5 with it on. The card's timeline is the limit,
  so frame generation stays on.
- `VICTORY_GPU_TIMING=1` turns off the late wait and times every list on its own (8 fps), so it can't show
  where a normal frame's time goes.

## Barriers and upstream ports at the house (2026-12-05)

`VICTORY_AB=20,K6_BARRIER_GROUPS,K6_BARRIER_INDIRECT` (timing only: leaving the waits out can show wrong
pictures):

| phase | mean | median | draws |
|---|---|---|---|
| baseline | 55.1 ms | 53.5 | 7,953 |
| groups' waits left out | 50.4 | 48.7 | 7,392 |
| indirect waits left out | 54.9 | | |
| both left out | 50.0 | | 6,658 |

Most of the difference follows the draw count, so barriers aren't the big lever.

Seven upstream speed changes were ported (trustno1 #3818 `VICTORY_RANGE_MEMO` and #3480, foxhound v0.8.2
`VICTORY_CARD_BATCH`, `VICTORY_GUARD_BATCH` and the refresh helper count, LowSpec-Hound's in-place range merge
and per-pipeline wakes). Together they cut about 18% of the time per draw.

A second `kitty6-prof` of the submitting thread, with the ports in:
- running 58%
- the DLSS-G present fence 15% (was 34%); the guards' lock 0.5% (was 4.1%)
- waits for the wide threads and for events in `Host::submit`, about 10% each

The house now runs 22 fps at 10,000 draws. Five minutes there with the ports on showed no runaway exposure;
the sun-glare runaway seen earlier did not come back in a run with `VICTORY_WALLS_TRACE=1`.

Screenshots asked for by a `shot` file are now read back in the present list sent ahead and saved once it has
run. Reading them back at once, on the present's synchronous list, removed the device in the world twice.

## Where the frame waits now (2026-12-05, the house, about 5,500-10,000 draws)

- `VICTORY_CARD_SPANS=1`: per frame, 19 submissions; the card works about 36 ms and sits idle about
  36 ms between them (the longest submission is 13-15 ms). The card is not busy all frame: it waits for us.
- The indirect bench (`indirect::bench`, now with merged and direct cases) on the RTX 4070: one-record
  executions in clamped windows cost 0.25 us a draw, the same as one execution of many records or direct
  draws. 10,000 executions are about 2.5 ms, so joining them is not a lever. Only the executions clamped by
  a pass of their own (about 23 a frame) cost 6.5 us each.
- `K6_PRESENT_ASIDE=1` (off by default): the frame-generation present runs on the sender thread. Preparing
  fell from 25 to 19 ms a frame, but the waits for the card grew as much (0-4 to 14-22 ms "on the GPU"),
  with the same 22 fps. With the present out of the way, the line's thread waits for the card's results of
  the submission before.

So the frame is a chain: prepare, the card runs, the next submission waits for what it wrote (the
copy-back, the flights), and so on. Next: split the card's 36 ms by submission (what each one holds: our
copies, the compare and rehash passes, the title's draws), and cut the waits on results the title doesn't
read (phase 3, `K6_READ_DETECT`).
