//! NVIDIA's Streamline SDK (DLSS and DLSS Frame Generation), fetched only
//! when the user presses the button: the release archive from
//! github.com/NVIDIA-RTX/Streamline with Windows' own curl.exe, unpacked with
//! Windows' own tar.exe, and the SDK's folder moved to where
//! play-foxhound.ps1 looks (`C:\dev\sdk\streamline-sdk-v2.14.16`). The files
//! are NVIDIA's, under NVIDIA's licences, and are never part of this
//! repository.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::system::{self, hidden};

/// The archive's size, for the progress bar until the server says.
pub const APPROX_BYTES: u64 = 263 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Asking,
    Downloading { got: u64, total: u64 },
    Unpacking,
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

pub struct Download {
    pub stage: Arc<Mutex<Stage>>,
    child: Arc<Mutex<Option<Child>>>,
    cancel: Arc<Mutex<bool>>,
}

fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join("System32").join(name)
}

/// The archive's length, from the server (after its redirects).
fn content_length(url: &str) -> Option<u64> {
    let out = hidden(Command::new(system_tool("curl.exe")).args(["-sIL", url])).output().ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<u64>().ok()).flatten()
        })
        .filter(|n| *n > 1_000_000)
        .last()
}

impl Download {
    /// Starts fetching into `bin` (the folder that is to hold sl.interposer.dll).
    pub fn start(bin: PathBuf) -> Download {
        let d = Download {
            stage: Arc::new(Mutex::new(Stage::Asking)),
            child: Arc::new(Mutex::new(None)),
            cancel: Arc::new(Mutex::new(false)),
        };
        let (stage, child, cancel) = (d.stage.clone(), d.child.clone(), d.cancel.clone());
        std::thread::spawn(move || {
            let r = run(&bin, &stage, &child, &cancel);
            let mut s = stage.lock().unwrap();
            *s = match r {
                Ok(()) => Stage::Done(bin),
                Err(_) if *cancel.lock().unwrap() => Stage::Cancelled,
                Err(e) => Stage::Failed(e),
            };
        });
        d
    }

    pub fn stage(&self) -> Stage {
        self.stage.lock().unwrap().clone()
    }

    pub fn busy(&self) -> bool {
        matches!(self.stage(), Stage::Asking | Stage::Downloading { .. } | Stage::Unpacking)
    }

    pub fn cancel(&self) {
        *self.cancel.lock().unwrap() = true;
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

/// Where the SDK's own folder goes for `bin`: `<root>\bin\x64` is `bin`.
fn sdk_root(bin: &Path) -> Option<PathBuf> {
    let x64 = bin.file_name()?.to_string_lossy().eq_ignore_ascii_case("x64");
    let b = bin.parent()?;
    let is_bin = b.file_name()?.to_string_lossy().eq_ignore_ascii_case("bin");
    (x64 && is_bin).then(|| b.parent().map(Path::to_path_buf)).flatten()
}

fn run(bin: &Path, stage: &Mutex<Stage>, child: &Mutex<Option<Child>>, cancel: &Mutex<bool>) -> Result<(), String> {
    let root = sdk_root(bin);
    // A folder of its own beside where the SDK goes (same drive: the folder is moved, not copied).
    let base = root.as_deref().and_then(Path::parent).map_or_else(|| bin.to_path_buf(), Path::to_path_buf);
    let work = base.join(format!("streamline-download-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| format!("could not make {}: {e}", work.display()))?;
    let result = (|| {
        let zip = work.join(format!("streamline-sdk-{}.zip", system::STREAMLINE_TAG));
        let total = content_length(system::STREAMLINE_URL).unwrap_or(APPROX_BYTES);
        *stage.lock().unwrap() = Stage::Downloading { got: 0, total };
        let c = hidden(Command::new(system_tool("curl.exe")).args(["-L", "--fail", "-s", "-S", "-o"]))
            .arg(&zip)
            .arg(system::STREAMLINE_URL)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start curl.exe: {e}"))?;
        *child.lock().unwrap() = Some(c);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let got = std::fs::metadata(&zip).map_or(0, |m| m.len());
            *stage.lock().unwrap() = Stage::Downloading { got, total: total.max(got) };
            let mut guard = child.lock().unwrap();
            let c = guard.as_mut().unwrap();
            if let Some(status) = c.try_wait().map_err(|e| e.to_string())? {
                let mut err = String::new();
                if let Some(mut e) = c.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut e, &mut err);
                }
                *guard = None;
                if *cancel.lock().unwrap() {
                    return Err("cancelled".into());
                }
                if !status.success() {
                    return Err(format!("the download failed: {}", err.trim()));
                }
                break;
            }
        }
        *stage.lock().unwrap() = Stage::Unpacking;
        let into = work.join("unpacked");
        std::fs::create_dir_all(&into).map_err(|e| e.to_string())?;
        let out = hidden(Command::new(system_tool("tar.exe")).arg("-xf").arg(&zip).arg("-C").arg(&into))
            .output()
            .map_err(|e| format!("could not start tar.exe: {e}"))?;
        if !out.status.success() {
            return Err(format!("unpacking failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        // The SDK's top folder: the one whose bin\x64 holds the interposer (not the development one).
        let dll = find(&into, "sl.interposer.dll", 6)
            .into_iter()
            .find(|p| {
                let s = p.to_string_lossy().to_ascii_lowercase();
                s.ends_with(r"\bin\x64\sl.interposer.dll") && !s.contains(r"\development\")
            })
            .ok_or("the archive has no bin\\x64\\sl.interposer.dll")?;
        let top = dll.parent().and_then(Path::parent).and_then(Path::parent).ok_or("odd archive layout")?.to_path_buf();
        match &root {
            Some(r) if !r.exists() => {
                std::fs::rename(&top, r).map_err(|e| format!("could not move the SDK to {}: {e}", r.display()))?;
            }
            _ => {
                // The folder exists already, or is no bin\x64: the files of bin\x64 copied into it.
                std::fs::create_dir_all(bin).map_err(|e| e.to_string())?;
                for e in std::fs::read_dir(top.join("bin").join("x64")).map_err(|e| e.to_string())?.flatten() {
                    if e.path().is_file() {
                        std::fs::copy(e.path(), bin.join(e.file_name())).map_err(|e| e.to_string())?;
                    }
                }
                if let Some(r) = &root {
                    let _ = std::fs::copy(top.join("license.txt"), r.join("license.txt"));
                }
            }
        }
        if system::has_streamline(bin) { Ok(()) } else { Err(format!("no sl.interposer.dll in {} after all", bin.display())) }
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Files named `name` under `dir`, `depth` folders deep at most.
fn find(dir: &Path, name: &str, depth: u32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() && depth > 0 {
            out.extend(find(&p, name, depth - 1));
        } else if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sdk_root_of_a_bin_folder() {
        assert_eq!(
            sdk_root(Path::new(system::STREAMLINE_DEFAULT)),
            Some(PathBuf::from(r"C:\dev\sdk\streamline-sdk-v2.14.16"))
        );
        assert_eq!(sdk_root(Path::new(r"D:\nvidia")), None);
    }
}
