//! The run's log (`%LOCALAPPDATA%\victory\logs\foxhound-*.log`, written by
//! scripts\play-foxhound.ps1): its last lines without colour codes, and the
//! F3 panel's numbers from its newest `panel: FPS ...` line (`K6_PANEL_LOG`).

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Text without ANSI escape sequences (`ESC [ ... letter`) and stray control characters.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// The newest `foxhound-*.log` in `dir`.
pub fn newest_log(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("foxhound-") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// The F3 panel's numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    /// Frames shown a second (with frame generation, its frames too).
    pub fps: f32,
    /// Frames rendered a second, when frame generation adds some.
    pub rendered: Option<f32>,
    pub frame_ms: f32,
    pub draws: u32,
    /// The layer's private memory, GB.
    pub ram_gb: f32,
    pub vram_gb: f32,
    pub vram_budget_gb: f32,
    /// The log line's time stamp, as written.
    pub at: String,
}

/// The number after `word` in `s` (`"DRAWS 1291"` -> 1291).
fn after(s: &str, word: &str) -> Option<f32> {
    let i = s.find(word)? + word.len();
    let rest = s[i..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// A `panel: FPS ...` line (colour codes taken out first).
pub fn parse_panel(line: &str) -> Option<Panel> {
    let i = line.find("panel: FPS")?;
    let body = &line[i + "panel: ".len()..];
    let fps = after(body, "FPS")?;
    let rendered = body.find("SHOWN (").and_then(|j| after(&body[j..], "SHOWN ("));
    let vram = body.find("VRAM ").map(|j| &body[j + 5..]).and_then(|v| {
        let (used, rest) = v.split_once('/')?;
        let budget = rest.split_whitespace().next()?;
        Some((used.trim().parse::<f32>().ok()?, budget.parse::<f32>().ok()?))
    });
    Some(Panel {
        fps,
        rendered,
        frame_ms: after(body, "FRAME").unwrap_or(0.0),
        draws: after(body, "DRAWS").unwrap_or(0.0) as u32,
        ram_gb: after(body, "| RAM").unwrap_or(0.0),
        vram_gb: vram.map_or(0.0, |v| v.0),
        vram_budget_gb: vram.map_or(0.0, |v| v.1),
        at: line.split_whitespace().next().filter(|t| t.len() >= 19 && t.as_bytes()[4] == b'-').map_or(String::new(), |t| {
            // 2026-11-29T00:06:15.619010Z -> 00:06:15 (UTC)
            t.get(11..19).unwrap_or("").to_owned()
        }),
    })
}

/// The end of a log, read again when it grows.
pub struct Tail {
    pub path: Option<PathBuf>,
    pub lines: Vec<String>,
    pub panel: Option<Panel>,
    pub size: u64,
    stamp: Option<(u64, SystemTime)>,
}

/// How much of the end of the file is read.
const TAIL_BYTES: u64 = 512 * 1024;
const MAX_LINES: usize = 3000;

impl Tail {
    pub fn new() -> Tail {
        Tail { path: None, lines: Vec::new(), panel: None, size: 0, stamp: None }
    }

    /// Follows `path` (a new file starts over). True when something changed.
    pub fn refresh(&mut self, path: Option<PathBuf>) -> bool {
        if path != self.path {
            *self = Tail::new();
            self.path = path;
        }
        let Some(p) = &self.path else { return false };
        let Ok(meta) = std::fs::metadata(p) else { return false };
        let stamp = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        if self.stamp == Some(stamp) {
            return false;
        }
        self.stamp = Some(stamp);
        self.size = meta.len();
        let Ok(mut f) = std::fs::File::open(p) else { return false };
        let from = meta.len().saturating_sub(TAIL_BYTES);
        if f.seek(SeekFrom::Start(from)).is_err() {
            return false;
        }
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() {
            return false;
        }
        let text = String::from_utf8_lossy(&buf);
        let mut lines: Vec<String> = text.lines().map(strip_ansi).collect();
        if from > 0 && !lines.is_empty() {
            lines.remove(0); // cut in the middle
        }
        if lines.len() > MAX_LINES {
            lines.drain(..lines.len() - MAX_LINES);
        }
        if let Some(p) = lines.iter().rev().find_map(|l| parse_panel(l)) {
            self.panel = Some(p);
        }
        self.lines = lines;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "\u{1b}[2m2026-11-29T00:06:15.619010Z\u{1b}[0m \u{1b}[33m WARN\u{1b}[0m \u{1b}[2mvictory_gpu::host::panel\u{1b}[0m\u{1b}[2m:\u{1b}[0m panel: FPS 32.1  FRAME 31.1 MS  LONGEST 34 | DRAWS 1291  DROPPED 166 | SUBMIT BUSY 26.9  WAITS FOR GPU 0.0 | GPU BUSY 27.9  IDLE BEHIND US 3.2 | RECORDING 80 MS  COPY BACK 4.2 | MB UP 13  TEXTURES 27  BACK 0 | RAM 23.4 GB  IN MEMORY 16.9 | VRAM 8.7/10.8 GB  SHARED 7.4 | THIS PANEL 24 US A FRAME";

    #[test]
    fn colour_codes_go() {
        let s = strip_ansi(LINE);
        assert!(s.starts_with("2026-11-29T00:06:15.619010Z  WARN victory_gpu::host::panel: panel: FPS 32.1"));
        assert_eq!(strip_ansi("a\u{1b}[1;31mb\u{1b}[0m\r"), "ab");
    }

    #[test]
    fn panel_numbers() {
        let p = parse_panel(&strip_ansi(LINE)).unwrap();
        assert_eq!(p.fps, 32.1);
        assert_eq!(p.rendered, None);
        assert_eq!(p.frame_ms, 31.1);
        assert_eq!(p.draws, 1291);
        assert_eq!(p.ram_gb, 23.4);
        assert_eq!((p.vram_gb, p.vram_budget_gb), (8.7, 10.8));
        assert_eq!(p.at, "00:06:15");
        let fg = "panel: FPS 58.0 SHOWN (29.0 RENDERED)  FRAME 34.5 MS  LONGEST 50 | DRAWS 4000  DROPPED 1 | RAM 24.0 GB  IN MEMORY 17.0 | VRAM 9.1/10.8 GB  SHARED 1.0";
        let p = parse_panel(fg).unwrap();
        assert_eq!((p.fps, p.rendered, p.draws), (58.0, Some(29.0), 4000));
        assert!(parse_panel("panel: something else").is_none());
    }

    #[test]
    fn tail_follows_a_growing_file() {
        let dir = std::env::temp_dir().join(format!("kitty6-launcher-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("foxhound-20261128-120000.log");
        std::fs::write(&log, "# console=series-s\r\nfirst\r\n").unwrap();
        assert_eq!(newest_log(&dir).as_deref(), Some(log.as_path()));
        let mut t = Tail::new();
        assert!(t.refresh(Some(log.clone())));
        assert_eq!(t.lines, ["# console=series-s", "first"]);
        assert!(!t.refresh(Some(log.clone())));
        std::fs::write(&log, format!("# console=series-s\r\nfirst\r\n{LINE}\r\n")).unwrap();
        assert!(t.refresh(Some(log.clone())));
        assert_eq!(t.panel.as_ref().map(|p| p.draws), Some(1291));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
