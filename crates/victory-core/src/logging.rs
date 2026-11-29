//! One tracing setup for every binary.
//!
//! Filter with `VICTORY_LOG` (falls back to `RUST_LOG`), e.g.
//! `VICTORY_LOG=victory_loader=trace,info`. Debug and trace output exist
//! only in builds with the `diagnostics` feature; a plain release build
//! logs info and above whatever the filter asks for. `K6_LOG_FILE=<path>`
//! sends it to a file instead of the console.
//!
//! The dev menu can lower the level at run time ([`set_ceiling`]): a ceiling
//! under the filter, so a run started with a busy filter can be quieted
//! without a restart. It never raises the level past what the filter lets
//! through.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The run-time ceiling: 0 as started (no ceiling), 1 warn, 2 error, 3 off.
static CEILING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The ceilings' names, by [`ceiling`].
pub const CEILINGS: [&str; 4] = ["as-started", "warn", "error", "off"];

/// Sets the run-time ceiling (an index into [`CEILINGS`]; larger is quieter).
pub fn set_ceiling(level: u8) {
    CEILING.store(level.min(CEILINGS.len() as u8 - 1), std::sync::atomic::Ordering::Relaxed);
}

/// The run-time ceiling now (an index into [`CEILINGS`]).
pub fn ceiling() -> u8 {
    CEILING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether an event of `level` passes the ceiling.
fn under_ceiling(level: LevelFilter) -> bool {
    match ceiling() {
        0 => true,
        1 => level <= LevelFilter::WARN,
        2 => level <= LevelFilter::ERROR,
        _ => false,
    }
}

pub fn init(default_level: &str) {
    let filter = std::env::var("VICTORY_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(default_level));
    // `K6_LOG_FILE=<path>`: the log goes to that file, not the console. A
    // flood of warnings to a Windows console costs real time on the threads
    // that print; a file written line by line costs next to nothing.
    let to_file = std::env::var_os("K6_LOG_FILE")
        .filter(|p| !p.is_empty())
        .and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
    let (writer, ansi) = match to_file {
        Some(file) => (
            tracing_subscriber::fmt::writer::BoxMakeWriter::new(std::sync::Mutex::new(std::io::LineWriter::new(file))),
            false,
        ),
        None => (tracing_subscriber::fmt::writer::BoxMakeWriter::new(std::io::stderr), true),
    };
    let _ = tracing_subscriber::registry()
        .with(CAP)
        // (Under the filter: what the filter turns away stays off for good,
        // so only events the filter lets through look at the ceiling.)
        .with(tracing_subscriber::filter::filter_fn(|m| under_ceiling(LevelFilter::from_level(*m.level()))).with_max_level_hint(CAP))
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(true).with_ansi(ansi).with_writer(writer))
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ceiling_only_lowers() {
        set_ceiling(0);
        assert!(under_ceiling(LevelFilter::TRACE));
        set_ceiling(1);
        assert!(under_ceiling(LevelFilter::WARN) && !under_ceiling(LevelFilter::INFO));
        set_ceiling(2);
        assert!(under_ceiling(LevelFilter::ERROR) && !under_ceiling(LevelFilter::WARN));
        set_ceiling(9);
        assert_eq!(ceiling(), 3);
        assert!(!under_ceiling(LevelFilter::ERROR));
        set_ceiling(0);
    }
}
