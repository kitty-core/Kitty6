//! Kitty6: refreshes of host copies that write, and send to the card, only
//! the 64-byte lines that title memory changed (`K6_DELTA`).
//!
//! A refresh copied title memory into a copy's CPU side whole, where the
//! write watch has nothing to say (memory that is not watched is taken whole
//! at every refresh) or by 64 KiB pages it reports written; for a copy in the
//! card's memory every byte so taken went up again before the next
//! submission. In the opening cutscene one buffer of 20 MB that is not
//! watched went whole into its copy twice a frame (4.4 ms of the submitting
//! thread, on that thread alone) and 21 of the 47 MB sent up a frame were it,
//! while its bytes were, nearly all, what its CPU side held already: what
//! shaders wrote there comes back into title memory and into the CPU side
//! (`Shadow::card_merge_relay`), and the next refresh took it again.
//!
//! With the switch such a range is read from title memory 64 KiB at a time
//! into a buffer of the thread's own, compared with the CPU side line by line
//! (AVX2 where the processor has it, SSE2 otherwise), and only the lines that
//! differ are stored and marked to go up; long ranges are cut into parts done
//! on the wide threads. What is sent goes up as before (`host::send`: runs of
//! up to 256 bytes as pairs of offset and word stored by one dispatch per
//! copy, longer ones as copies).
//!
//! What it rests on: after a refresh the CPU side holds title memory's bytes,
//! as before, so the bytes a later compare of shader writes or a send reads
//! are the same. The card's side gets only the lines that changed: that is
//! what a whole send gave it wherever the card's side held what the CPU side
//! does, which is the case for every range no shader is writing (refreshes
//! leave ranges declared written alone; what shaders wrote is merged into the
//! CPU side when it comes back). A page never taken into the copy goes whole
//! (a copy's buffers may be ones used before, whose two sides differ).
//!
//! `K6_XFER_STATS=1` measures the same without changing anything: every
//! range taken whole is compared first, and the frame-rate line says how
//! much of it changed, by lines of 64, 256 and 4096 bytes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// The line compared and sent.
pub(crate) const LINE: usize = 64;

/// Whether refreshes take only the lines that changed (`K6_DELTA=1`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("K6_DELTA").is_some_and(|v| v != "0");
        if on {
            tracing::info!(avx2 = avx2(), "refreshes take only the 64-byte lines title memory changed (K6_DELTA)");
        }
        on
    })
}

/// Whether ranges taken whole are compared, to be counted
/// (`K6_XFER_STATS=1`; [`on`] counts too).
pub(crate) fn measure() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("K6_XFER_STATS").is_some_and(|v| v != "0"))
}

/// Whether either compares.
pub(crate) fn compares() -> bool {
    on() || measure()
}

fn avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// What the refreshes were, since the last frame-rate line ([`Kind`]: each
/// kind's bytes taken, bytes in lines of 64 that differ, in blocks of 256
/// and of 4096 with a line that differs, and the runs of lines).
static STATS: [[AtomicU64; 5]; 3] = [const { [const { AtomicU64::new(0) }; 5] }; 3];
/// Microseconds the compares and stores took, all threads, and those of the
/// submitting thread waiting for parts done on others.
static TIME: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Which refresh took a range.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Memory the write watch does not cover, taken whole.
    Unwatched = 0,
    /// Pages the write watch reports written, of a copy with a card side.
    Carded = 1,
    /// The same, of a copy in the PC's memory alone.
    Single = 2,
}

/// Lines of `new` that differ from `old` (the same length), as runs of
/// offsets `[from, to)` pushed onto `out`, joined where they touch. Lines
/// start where `phase + offset` is a multiple of [`LINE`]: the first may be
/// shorter, as may the last.
pub(crate) fn line_runs(new: &[u8], old: &[u8], phase: usize, out: &mut Vec<(u32, u32)>) {
    debug_assert_eq!(new.len(), old.len());
    let n = new.len().min(old.len());
    let mut at = 0usize;
    let push = |a: usize, b: usize, out: &mut Vec<(u32, u32)>| match out.last_mut() {
        Some(last) if last.1 as usize == a => last.1 = b as u32,
        _ => out.push((a as u32, b as u32)),
    };
    // The first, short line.
    let head = (LINE - phase % LINE) % LINE;
    if head > 0 {
        let e = head.min(n);
        if new[..e] != old[..e] {
            push(0, e, out);
        }
        at = e;
    }
    #[cfg(target_arch = "x86_64")]
    let wide = avx2();
    while at + LINE <= n {
        // SAFETY: both slices hold `LINE` bytes from `at` on.
        #[cfg(target_arch = "x86_64")]
        let same = unsafe {
            if wide {
                same_avx2(new.as_ptr().add(at), old.as_ptr().add(at))
            } else {
                same_sse2(new.as_ptr().add(at), old.as_ptr().add(at))
            }
        };
        #[cfg(not(target_arch = "x86_64"))]
        let same = new[at..at + LINE] == old[at..at + LINE];
        if !same {
            push(at, at + LINE, out);
        }
        at += LINE;
    }
    if at < n && new[at..n] != old[at..n] {
        push(at, n, out);
    }
}

/// Whether the 64 bytes at `a` and at `b` are the same.
///
/// # Safety
/// 64 readable bytes at each; the processor has AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn same_avx2(a: *const u8, b: *const u8) -> bool {
    use std::arch::x86_64::*;
    // SAFETY: the caller's.
    unsafe {
        let x0 = _mm256_loadu_si256(a.cast());
        let x1 = _mm256_loadu_si256(a.add(32).cast());
        let y0 = _mm256_loadu_si256(b.cast());
        let y1 = _mm256_loadu_si256(b.add(32).cast());
        let d = _mm256_or_si256(_mm256_xor_si256(x0, y0), _mm256_xor_si256(x1, y1));
        _mm256_testz_si256(d, d) != 0
    }
}

/// [`same_avx2`] with SSE2, which every x86-64 processor has.
///
/// # Safety
/// 64 readable bytes at each.
#[cfg(target_arch = "x86_64")]
unsafe fn same_sse2(a: *const u8, b: *const u8) -> bool {
    use std::arch::x86_64::*;
    // SAFETY: the caller's.
    unsafe {
        let mut d = _mm_setzero_si128();
        for i in 0..4 {
            let x = _mm_loadu_si128(a.add(16 * i).cast());
            let y = _mm_loadu_si128(b.add(16 * i).cast());
            d = _mm_or_si128(d, _mm_xor_si128(x, y));
        }
        _mm_movemask_epi8(_mm_cmpeq_epi8(d, _mm_setzero_si128())) == 0xffff
    }
}

/// Counts runs `[from, to)` (offsets in a copy, in order) for `kind` out of
/// `taken` bytes.
pub(crate) fn count(kind: Kind, taken: usize, runs: &[(usize, usize)]) {
    let s = &STATS[kind as usize];
    s[0].fetch_add(taken as u64, Ordering::Relaxed);
    if runs.is_empty() {
        return;
    }
    let lines: usize = runs.iter().map(|r| r.1 - r.0).sum();
    let blocks = |size: usize| {
        let mut last = usize::MAX;
        let mut n = 0u64;
        for &(a, b) in runs {
            let (first, end) = (a / size, (b - 1) / size);
            n += (end - first + 1) as u64 - u64::from(first == last);
            last = end;
        }
        n * size as u64
    };
    s[1].fetch_add(lines as u64, Ordering::Relaxed);
    s[2].fetch_add(blocks(256), Ordering::Relaxed);
    s[3].fetch_add(blocks(4096), Ordering::Relaxed);
    s[4].fetch_add(runs.len() as u64, Ordering::Relaxed);
}

/// Time spent.
pub(crate) fn timed(us: u64, waited: u64) {
    TIME[0].fetch_add(us, Ordering::Relaxed);
    TIME[1].fetch_add(waited, Ordering::Relaxed);
}

/// Spare run lists, so that a steady frame allocates none.
static SPARE: Mutex<Vec<Vec<(usize, usize)>>> = Mutex::new(Vec::new());

/// A run list from the spares.
pub(crate) fn runs() -> Vec<(usize, usize)> {
    SPARE.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default()
}

/// A run list back to the spares.
pub(crate) fn give_back(mut runs: Vec<(usize, usize)>) {
    runs.clear();
    let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
    if spare.len() < 256 {
        spare.push(runs);
    }
}

/// Appends `run` to `runs`, joined with the last one where they touch.
pub(crate) fn push_run(runs: &mut Vec<(usize, usize)>, run: (usize, usize)) {
    match runs.last_mut() {
        Some(last) if last.1 == run.0 => last.1 = run.1,
        _ => runs.push(run),
    }
}

/// The frame-rate line's part (diagnostics).
pub(crate) fn line(frames: f64) {
    if !compares() || frames <= 0.0 {
        return;
    }
    let mb = |n: u64| n as f64 / frames / (1 << 20) as f64;
    let s: Vec<[u64; 5]> = STATS.iter().map(|k| [0, 1, 2, 3, 4].map(|i| k[i].swap(0, Ordering::Relaxed))).collect();
    let t = [0, 1].map(|i| TIME[i].swap(0, Ordering::Relaxed) as f64 / 1000.0 / frames);
    let part = |k: &[u64; 5]| {
        format!(
            "{:.2} MB taken, {:.2} MB in lines of 64 bytes that differ ({:.2} MB by 256, {:.2} MB by 4096) in {:.0} runs",
            mb(k[0]),
            mb(k[1]),
            mb(k[2]),
            mb(k[3]),
            k[4] as f64 / frames
        )
    };
    tracing::info!(
        "K6 transfer per frame ({}): memory not watched: {}; written pages of copies on the card: {}; of copies in the PC's memory: {}; \
         {:.2} ms comparing and storing on all threads, {:.2} ms of it waited for by the refreshing thread",
        if on() { "K6_DELTA: only changed lines taken and sent" } else { "K6_XFER_STATS: measured, all taken and sent as before" },
        part(&s[0]),
        part(&s[1]),
        part(&s[2]),
        t[0],
        t[1],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slow(new: &[u8], old: &[u8], phase: usize) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        let mut at = 0;
        while at < new.len() {
            let end = ((phase + at) / LINE * LINE + LINE - phase).min(new.len());
            if new[at..end] != old[at..end] {
                match out.last_mut() {
                    Some(l) if l.1 as usize == at => l.1 = end as u32,
                    _ => out.push((at as u32, end as u32)),
                }
            }
            at = end;
        }
        out
    }

    #[test]
    fn line_runs_find_every_changed_line_and_no_other() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for round in 0..400 {
            let n = (next() % 9000) as usize + 1;
            let phase = (next() % 64) as usize;
            let old: Vec<u8> = (0..n).map(|_| next() as u8).collect();
            let mut new = old.clone();
            let changes = next() % 12;
            for _ in 0..changes {
                let at = (next() as usize) % n;
                let len = ((next() % 200) as usize).min(n - at);
                for b in &mut new[at..at + len] {
                    *b = b.wrapping_add(1 + (round % 7) as u8);
                }
            }
            let mut fast = Vec::new();
            line_runs(&new, &old, phase, &mut fast);
            assert_eq!(fast, slow(&new, &old, phase), "n {n} phase {phase}");
            // Taking the runs makes the two the same.
            let mut taken = old.clone();
            for &(a, b) in &fast {
                taken[a as usize..b as usize].copy_from_slice(&new[a as usize..b as usize]);
            }
            assert_eq!(taken, new);
        }
    }

    #[test]
    fn a_change_in_the_last_byte_of_a_line_is_found() {
        let old = vec![0u8; 256];
        for at in [0, 63, 64, 127, 255] {
            let mut new = old.clone();
            new[at] = 1;
            let mut runs = Vec::new();
            line_runs(&new, &old, 0, &mut runs);
            let line = (at / 64 * 64) as u32;
            assert_eq!(runs, vec![(line, line + 64)]);
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn sse2_and_avx2_agree() {
        let a = [7u8; 64];
        for i in 0..64 {
            let mut b = a;
            b[i] ^= 0x80;
            // SAFETY: 64 bytes each.
            unsafe {
                assert!(!same_sse2(a.as_ptr(), b.as_ptr()));
                assert!(same_sse2(a.as_ptr(), a.as_ptr()));
                if avx2() {
                    assert!(!same_avx2(a.as_ptr(), b.as_ptr()));
                    assert!(same_avx2(a.as_ptr(), a.as_ptr()));
                }
            }
        }
    }

    #[test]
    fn blocks_are_counted_once_where_runs_share_them() {
        // Two runs in one block of 256: 256 bytes, not 512.
        count(Kind::Single, 1024, &[(0, 64), (128, 192)]);
        let s = &STATS[Kind::Single as usize];
        assert_eq!(s[1].load(Ordering::Relaxed), 128);
        assert_eq!(s[2].load(Ordering::Relaxed), 256);
    }
}
