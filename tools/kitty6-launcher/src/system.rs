//! What the Setup page checks: the repository, the title's executable, the
//! layer's builds, NVIDIA Streamline, the graphics card, memory, Windows'
//! GPU scheduling and page file, Lossless Scaling. Reading only: nothing
//! here changes the PC.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Started processes get no console window of their own.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The repository: the folder with `scripts\kitty6.ps1`, looked for from
/// this program's folder up (it is built into target\kitty6-launcher\...),
/// then from the current folder up.
pub fn find_repo(given: Option<&Path>) -> Option<PathBuf> {
    if let Some(g) = given {
        return is_repo(g).then(|| g.to_path_buf());
    }
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.push(exe);
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    starts.into_iter().find_map(|s| s.ancestors().find(|a| is_repo(a)).map(Path::to_path_buf))
}

fn is_repo(p: &Path) -> bool {
    p.join("scripts").join("kitty6.ps1").is_file()
}

pub fn local_victory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("victory")
}

pub fn settings_path(repo: &Path) -> PathBuf {
    repo.join("victory-settings.txt")
}

pub fn prefs_path() -> PathBuf {
    local_victory().join("kitty6-launcher.txt")
}

pub fn default_bindings_path() -> PathBuf {
    local_victory().join("bindings.ini")
}

/// The title's executables in the folder above the repository (`game*.exe`), as kitty6.ps1 finds them.
pub fn games_beside(repo: &Path) -> Vec<PathBuf> {
    let Some(up) = repo.parent() else { return Vec::new() };
    let mut v: Vec<PathBuf> = std::fs::read_dir(up)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy().to_ascii_lowercase();
                    n.starts_with("game") && n.ends_with(".exe")
                })
        })
        .collect();
    v.sort();
    v
}

/// The title's executable in a folder the user picked: the one .exe in it
/// (of several, the one whose name begins with "game"), as play-foxhound.ps1 takes it.
pub fn game_in(dir: &Path) -> Option<PathBuf> {
    if dir.is_file() {
        return Some(dir.to_path_buf());
    }
    let exes: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .collect();
    if exes.len() == 1 {
        return exes.into_iter().next();
    }
    let games: Vec<PathBuf> = exes
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("game")))
        .collect();
    (games.len() == 1).then(|| games.into_iter().next()).flatten()
}

/// The game to run: the one remembered, else the one beside the repository.
#[derive(Clone, Debug, PartialEq)]
pub enum Game {
    Found(PathBuf),
    /// Several `game*.exe` beside the repository: one must be picked.
    Several(Vec<PathBuf>),
    Missing,
}

pub fn find_game(repo: &Path, remembered: &str) -> Game {
    if !remembered.is_empty() {
        if let Some(g) = game_in(Path::new(remembered)) {
            return Game::Found(g);
        }
    }
    let beside = games_beside(repo);
    match beside.len() {
        0 => Game::Missing,
        1 => Game::Found(beside.into_iter().next().unwrap()),
        _ => Game::Several(beside),
    }
}

/// target\<build>\victory.exe and when it was built.
pub fn victory_build(repo: &Path, build: &str) -> Option<(PathBuf, SystemTime)> {
    let p = repo.join("target").join(build).join("victory.exe");
    let t = std::fs::metadata(&p).ok()?.modified().ok()?;
    Some((p, t))
}

/// The cargo command that builds `build`, as the README gives it.
pub fn build_command(build: &str) -> Vec<&'static str> {
    if build == "release" {
        vec!["build", "--release", "--locked", "-p", "victory"]
    } else {
        vec!["build", "--locked", "--profile", "diag", "-p", "victory", "--features", "diagnostics"]
    }
}

/// `cargo --version`, if cargo is there.
pub fn cargo_version() -> Option<String> {
    let out = hidden(Command::new("cargo").arg("--version")).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub const STREAMLINE_TAG: &str = "v2.14.16";
pub const STREAMLINE_DEFAULT: &str = r"C:\dev\sdk\streamline-sdk-v2.14.16\bin\x64";
pub const STREAMLINE_URL: &str =
    "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip";

/// Where play-foxhound.ps1 looks for Streamline: the launcher's own choice
/// (given to the run as VICTORY_STREAMLINE_DIR), VICTORY_STREAMLINE_DIR, else the default.
pub fn streamline_dir(chosen: &str) -> PathBuf {
    if !chosen.is_empty() {
        return PathBuf::from(chosen);
    }
    match std::env::var_os("VICTORY_STREAMLINE_DIR").filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => PathBuf::from(STREAMLINE_DEFAULT),
    }
}

pub fn has_streamline(dir: &Path) -> bool {
    dir.join("sl.interposer.dll").is_file()
}

/// When the shaders of `build` were last prepared (play-foxhound.ps1's stamp file).
pub fn prepared_at(build: &str) -> Option<SystemTime> {
    std::fs::metadata(local_victory().join(format!("prepared-{build}.txt"))).ok()?.modified().ok()
}

/// The repository's mods\*.k6mod file names, and each one's first comment line.
pub fn mods(repo: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(repo.join("mods"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("k6mod")))
        .map(|p| {
            let about = std::fs::read_to_string(&p)
                .ok()
                .and_then(|t| {
                    t.lines().find_map(|l| l.trim().strip_prefix('#').map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()))
                })
                .unwrap_or_default();
            (p.file_name().unwrap().to_string_lossy().into_owned(), about)
        })
        .collect();
    v.sort();
    v
}

// ---------------------------------------------------------------------------------------------
// The PC.

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub driver: String,
    pub vram_mb: u64,
    /// Where the numbers came from (nvidia-smi or Windows).
    pub source: &'static str,
}

/// The graphics cards: NVIDIA's own tool first (it knows the memory size),
/// else what Windows says (whose memory size stops at 4 GB).
pub fn gpus() -> Vec<Gpu> {
    let smi = hidden(
        Command::new("nvidia-smi").args(["--query-gpu=name,driver_version,memory.total", "--format=csv,noheader,nounits"]),
    )
    .output();
    if let Ok(out) = smi {
        if out.status.success() {
            let v: Vec<Gpu> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    let mut it = l.split(',').map(str::trim);
                    Some(Gpu {
                        name: it.next()?.to_owned(),
                        driver: it.next()?.to_owned(),
                        vram_mb: it.next()?.parse().unwrap_or(0),
                        source: "nvidia-smi",
                    })
                })
                .collect();
            if !v.is_empty() {
                return v;
            }
        }
    }
    let ps = hidden(Command::new("powershell").args([
        "-NoProfile",
        "-Command",
        "Get-CimInstance Win32_VideoController | ForEach-Object { '{0}|{1}|{2}' -f $_.Name, $_.DriverVersion, $_.AdapterRAM }",
    ]))
    .output();
    let Ok(out) = ps else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split('|').map(str::trim);
            Some(Gpu {
                name: it.next().filter(|n| !n.is_empty())?.to_owned(),
                driver: it.next().unwrap_or("").to_owned(),
                vram_mb: it.next().and_then(|b| b.parse::<u64>().ok()).unwrap_or(0) >> 20,
                source: "Windows",
            })
        })
        .collect()
}

/// Physical memory: total and available, bytes.
pub fn memory() -> (u64, u64) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: plain data the call fills in.
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: a sized structure.
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
            return (m.ullTotalPhys, m.ullAvailPhys);
        }
    }
    (0, 0)
}

#[cfg(windows)]
mod reg {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn dword(machine: bool, key: &str, value: &str) -> Option<u32> {
        let root: HKEY = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
        let (k, v) = (wide(key), wide(value));
        let mut data: u32 = 0;
        let mut size = 4u32;
        // SAFETY: the buffers outlive the call; sizes are given.
        let r = unsafe {
            RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut data).cast(), &mut size)
        };
        (r == 0).then_some(data)
    }

    /// A string or multi-string value, its strings.
    pub fn strings(machine: bool, key: &str, value: &str) -> Option<Vec<String>> {
        let root: HKEY = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
        let (k, v) = (wide(key), wide(value));
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_MULTI_SZ;
        let mut size = 0u32;
        // SAFETY: asks only for the size.
        let r = unsafe {
            RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size)
        };
        if r != 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: the buffer is `size` bytes.
        let r = unsafe {
            RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
        };
        if r != 0 {
            return None;
        }
        buf.truncate(size as usize / 2);
        Some(String::from_utf16_lossy(&buf).split('\0').filter(|s| !s.is_empty()).map(str::to_owned).collect())
    }
}

/// Hardware-accelerated GPU scheduling (DLSS Frame Generation needs it on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hags {
    On,
    Off,
    /// HwSchMode not set: Windows' default for the card and driver.
    Default,
}

pub fn hags() -> Hags {
    #[cfg(windows)]
    match reg::dword(true, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode") {
        Some(2) => return Hags::On,
        Some(_) => return Hags::Off,
        None => {}
    }
    Hags::Default
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageFile {
    /// Windows manages its size.
    SystemManaged,
    /// Set by hand: the lines as Windows keeps them ("C:\pagefile.sys 16384 32768").
    Sized(Vec<String>),
    Off,
    Unknown,
}

pub fn page_file() -> PageFile {
    #[cfg(windows)]
    if let Some(v) =
        reg::strings(true, r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management", "PagingFiles")
    {
        let v: Vec<String> = v.into_iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        if v.is_empty() {
            return PageFile::Off;
        }
        if v.iter().any(|s| s.starts_with("?:") || s.ends_with(" 0 0") || !s.contains(' ')) {
            return PageFile::SystemManaged;
        }
        return PageFile::Sized(v);
    }
    PageFile::Unknown
}

/// Lossless Scaling (the user's own app, from Steam), if it is installed.
pub fn lossless_scaling() -> Option<PathBuf> {
    let mut libs: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    if let Some(steam) = reg::strings(false, r"Software\Valve\Steam", "SteamPath").and_then(|v| v.into_iter().next()) {
        libs.push(PathBuf::from(steam.replace('/', "\\")));
    }
    libs.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    let mut all: Vec<PathBuf> = Vec::new();
    for steam in &libs {
        all.push(steam.clone());
        if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
            all.extend(library_paths(&vdf));
        }
    }
    all.into_iter()
        .map(|l| l.join("steamapps").join("common").join("Lossless Scaling").join("LosslessScaling.exe"))
        .find(|p| p.is_file())
}

/// The `"path"` entries of Steam's libraryfolders.vdf.
pub fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix("\"path\"")?.trim();
            let v = rest.strip_prefix('"')?.strip_suffix('"')?;
            Some(PathBuf::from(v.replace("\\\\", "\\")))
        })
        .collect()
}

/// victory.exe processes running now (any, started here or not).
pub fn victory_running() -> bool {
    let out = hidden(Command::new("tasklist").args(["/FI", "IMAGENAME eq victory.exe", "/NH", "/FO", "CSV"])).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("\"victory.exe\""))
}

/// Opens a folder or file with Windows (Explorer, or the file's app).
pub fn open(path: &Path) {
    let _ = Command::new("explorer.exe").arg(path).spawn();
}

/// Opens a link or a Windows settings page.
pub fn open_url(url: &str) {
    let _ = hidden(Command::new("cmd").args(["/C", "start", "", url])).spawn();
}

/// "3 min ago", "2 h ago", "on 27 Nov".
pub fn ago(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs());
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

pub fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}\n";
        assert_eq!(library_paths(vdf), [PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"D:\SteamLibrary")]);
    }

    #[test]
    fn build_commands_are_the_readmes() {
        assert_eq!(build_command("release").join(" "), "build --release --locked -p victory");
        assert_eq!(build_command("diag").join(" "), "build --locked --profile diag -p victory --features diagnostics");
    }

    #[test]
    fn a_folder_with_one_game_exe() {
        let dir = std::env::temp_dir().join(format!("kitty6-launcher-game-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("helper.exe"), b"").unwrap();
        assert_eq!(game_in(&dir), Some(dir.join("helper.exe")));
        std::fs::write(dir.join("game_x.exe"), b"").unwrap();
        assert_eq!(game_in(&dir), Some(dir.join("game_x.exe")));
        std::fs::write(dir.join("game_y.exe"), b"").unwrap();
        assert_eq!(game_in(&dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
