//! Programs the launcher starts (the script, cargo), their output read line
//! by line as it comes, and a stop that ends exactly what was started here:
//! the process and its children (`taskkill /PID <its id> /T`), nothing else.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::logs::strip_ansi;
use crate::system::hidden;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Running,
    /// Ended, with its exit code (none if it was ended from outside).
    Exited(Option<i32>),
    /// Could not start.
    Failed(String),
}

#[derive(Default)]
struct Shared {
    lines: Vec<String>,
    status: Option<Status>,
}

pub struct Task {
    pub what: String,
    pub pid: u32,
    pub started: Instant,
    pub stopped_by_user: bool,
    shared: Arc<Mutex<Shared>>,
}

const MAX_LINES: usize = 4000;

impl Task {
    /// Starts `program` with `args` in `dir`, `env` added, no window of its own.
    pub fn spawn(what: &str, program: &str, args: &[String], dir: &Path, env: &[(String, String)]) -> Task {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut cmd = Command::new(program);
        cmd.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd.env("CARGO_TERM_COLOR", "never").env("NO_COLOR", "1");
        for (k, v) in env {
            cmd.env(k, v);
        }
        hidden(&mut cmd);
        let mut task = Task { what: what.to_owned(), pid: 0, started: Instant::now(), stopped_by_user: false, shared: shared.clone() };
        match cmd.spawn() {
            Ok(mut child) => {
                task.pid = child.id();
                let readers: Vec<Box<dyn Read + Send>> = [
                    child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
                    child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
                ]
                .into_iter()
                .flatten()
                .collect();
                let mut handles = Vec::new();
                for r in readers {
                    let sh = shared.clone();
                    handles.push(std::thread::spawn(move || {
                        let mut reader = BufReader::new(r);
                        let mut buf = Vec::new();
                        loop {
                            buf.clear();
                            match reader.read_until(b'\n', &mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(_) => {
                                    let text = String::from_utf8_lossy(&buf);
                                    // A progress line redrawn with \r: its last state.
                                    let last = text.trim_end_matches(['\r', '\n']).rsplit('\r').next().unwrap_or("");
                                    let line = strip_ansi(last);
                                    let mut s = sh.lock().unwrap();
                                    s.lines.push(line);
                                    if s.lines.len() > MAX_LINES {
                                        let extra = s.lines.len() - MAX_LINES;
                                        s.lines.drain(..extra);
                                    }
                                }
                            }
                        }
                    }));
                }
                let sh = shared.clone();
                std::thread::spawn(move || {
                    let code = child.wait().ok().and_then(|s| s.code());
                    for h in handles {
                        let _ = h.join();
                    }
                    sh.lock().unwrap().status = Some(Status::Exited(code));
                });
                shared.lock().unwrap().status = Some(Status::Running);
            }
            Err(e) => shared.lock().unwrap().status = Some(Status::Failed(format!("could not start {program}: {e}"))),
        }
        task
    }

    pub fn status(&self) -> Status {
        self.shared.lock().unwrap().status.clone().unwrap_or(Status::Running)
    }

    pub fn running(&self) -> bool {
        self.status() == Status::Running
    }

    /// A copy of the output so far.
    pub fn lines(&self) -> Vec<String> {
        self.shared.lock().unwrap().lines.clone()
    }

    pub fn line_count(&self) -> usize {
        self.shared.lock().unwrap().lines.len()
    }

    /// The last `n` lines.
    pub fn last_lines(&self, n: usize) -> Vec<String> {
        let s = self.shared.lock().unwrap();
        s.lines[s.lines.len().saturating_sub(n)..].to_vec()
    }

    /// Adds a line of the launcher's own (shown with the output).
    pub fn note(&self, line: String) {
        self.shared.lock().unwrap().lines.push(line);
    }

    /// Ends this task's process and the processes it started (only those).
    pub fn stop(&mut self) {
        if self.pid == 0 || !self.running() {
            return;
        }
        self.stopped_by_user = true;
        let _ = hidden(Command::new("taskkill").args(["/PID", &self.pid.to_string(), "/T", "/F"]))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// What a run of kitty6.ps1 is doing, read from its output.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Starting,
    Translating,
    Compiling,
    /// The game runs; its log.
    Running(Option<String>),
    /// The script stopped before the run, with its reason.
    Refused(String),
}

/// The phase after `lines` (the script's output so far).
pub fn phase(lines: &[String]) -> Phase {
    let mut p = Phase::Starting;
    for l in lines {
        let t = l.trim();
        if t.starts_with("Translating the title") {
            p = Phase::Translating;
        } else if t.starts_with("Compiling the pipelines") {
            p = Phase::Compiling;
        } else if let Some(log) = t.strip_prefix("Log: ") {
            p = Phase::Running(Some(log.trim().to_owned()));
        } else if t.starts_with("Give the title's .exe")
            || (t.starts_with("No ") && t.contains("Build it first"))
            || t.ends_with("give the title's .exe.")
        {
            p = Phase::Refused(t.to_owned());
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn phases_from_the_scripts_output() {
        assert_eq!(phase(&[]), Phase::Starting);
        assert_eq!(phase(&v(&["Translating the title's shaders (a few minutes, once per build)..."])), Phase::Translating);
        let run = v(&[
            "Translating the title's shaders (a few minutes, once per build)...",
            "Compiling the pipelines earlier runs drew with (seconds, or minutes after a translator or driver change)...",
            "warmed 3600",
            r"Log: C:\fern\AppData\Local\victory\logs\foxhound-20261128-180442.log",
        ]);
        assert_eq!(phase(&run[..2]), Phase::Compiling);
        assert_eq!(
            phase(&run),
            Phase::Running(Some(r"C:\fern\AppData\Local\victory\logs\foxhound-20261128-180442.log".into()))
        );
        assert!(matches!(phase(&v(&[r"No C:\x\target\diag\victory.exe. Build it first (README)."])), Phase::Refused(_)));
        assert!(matches!(
            phase(&v(&["Give the title's .exe with -Exe (none, or several, in the folder above this repository)."])),
            Phase::Refused(_)
        ));
    }

    #[test]
    fn output_is_read_and_the_exit_code_kept() {
        let dir = std::env::temp_dir();
        let t = Task::spawn("test", "cmd", &["/C".into(), "echo one& echo two& exit 3".into()], &dir, &[]);
        let started = Instant::now();
        while t.running() && started.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(t.status(), Status::Exited(Some(3)));
        assert_eq!(t.lines(), ["one", "two"]);
    }
}
