//! Is Spotlight indexing the recordings folder? (macOS.) It reads every file
//! saved there into its index: disk writes for calls nobody searches for.
//! Asked of the folders in it that calls go to ([`crate::folder::Folder::dirs`]),
//! which may be drives of their own.
//! Its exclusion list (System Settings → Spotlight → Search Privacy) is
//! private to the system, so this asks Spotlight itself, as any program may:
//! a folder whose name ends in `.noindex` never is; one on a disk with
//! indexing off isn't; one where a search finds files (or a file written
//! for the purpose, given a couple of minutes) is. A search that finds
//! nothing proves nothing (Spotlight may be busy, or not answer this
//! process), so that's "unknown".

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use trunk_app::files;

use crate::newest::{Newest, Turn};

/// The file written for the purpose: this, [`files::unique`], `.txt` (up to v0.9.0, the
/// process's number alone).
const PROBE: &str = "trunk-pro-spotlight-check-";
/// Spotlight is asked for it this many times, this far apart.
const ASKS: u32 = 24;
const ASK_EVERY: Duration = Duration::from_secs(5);

/// The checks. One before the newest is for a folder calls no longer go to (or a day old): it stops,
/// and its answer isn't taken.
static CHECKS: LazyLock<Newest> = LazyLock::new(Newest::default);

/// The files there now, for [`quit`].
static WRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A check's own file, gone when it's done with.
struct Probe(PathBuf);

impl Probe {
    fn write(dir: &Path) -> Result<Probe, String> {
        let probe = Probe(dir.join(format!("{PROBE}{}.txt", files::unique())));
        WRITTEN.lock().unwrap().push(probe.0.clone());
        // (A folder no call has gone to yet is made, as the call would.)
        files::make_dir(dir)?;
        files::write(&probe.0, "Trunk Recorder checks whether Spotlight indexes this folder. Safe to delete.\n").map_err(|p| p.to_string())?;
        Ok(probe)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = files::remove_file(&self.0);
        WRITTEN.lock().unwrap().retain(|p| *p != self.0);
    }
}

/// The recorder is quitting, maybe in the middle of a check: its file goes.
pub fn quit() {
    for p in std::mem::take(&mut *WRITTEN.lock().unwrap()) {
        let _ = files::remove_file(&p);
    }
}

/// Check the recordings folder `root`, whose calls go to `dirs`, on a thread of its own, the answer
/// ([`check`]'s) put in `out`. One still going on is given up.
pub fn start(root: PathBuf, dirs: Vec<PathBuf>, out: Arc<Mutex<Option<Value>>>) {
    let me = CHECKS.begin();
    let _ = std::thread::Builder::new().name("spotlight".into()).spawn(move || {
        let answer = check(&root, &dirs, &me);
        let mut out = out.lock().unwrap();
        if me.is_newest() {
            *out = answer;
        }
    });
}

/// Files that checks cut short left in `dir` (a crash, a kill, versions that didn't take theirs away when
/// quitting): those older than `age`, which is longer than a check, as another recorder may be at one.
fn clear_leftovers(dir: &Path, age: Duration) {
    let id = |id: &str| files::is_unique(id) || id.parse::<u32>().is_ok();
    files::clear_leftovers(dir, age, |n| n.strip_prefix(PROBE).and_then(|n| n.strip_suffix(".txt")).is_some_and(id));
}

/// `{path, state: "indexed" | "excluded" | "unknown", why}`; None off macOS
/// or when the folder isn't there, or when the check (`me`) is no longer the newest.
fn check(root: &Path, dirs: &[PathBuf], me: &Turn) -> Option<Value> {
    if !cfg!(target_os = "macos") || !root.is_dir() {
        return None;
    }
    // (In the recordings folder itself too: up to v0.9.1 they were always there.)
    for dir in dirs.iter().map(PathBuf::as_path).chain([root]) {
        clear_leftovers(dir, ASKS * ASK_EVERY * 2);
    }
    let (state, why) = state(dirs, me)?;
    Some(json!({ "path": root.display().to_string(), "state": state, "why": why }))
}

/// Why `dir` can't be indexed, if it can't.
fn excluded(dir: &Path) -> Option<&'static str> {
    if dir.components().any(|c| c.as_os_str().to_string_lossy().ends_with(".noindex")) {
        return Some("its name ends in .noindex");
    }
    let s = run("/usr/bin/mdutil", &["-s", &dir.to_string_lossy()]).unwrap_or_default();
    s.contains("Indexing disabled").then_some("Spotlight is off for its disk")
}

/// How it is for `dirs`: indexed if one of them is, excluded if all are.
fn state(dirs: &[PathBuf], me: &Turn) -> Option<(&'static str, String)> {
    let mut left = Vec::new();
    let mut why = None;
    for dir in dirs {
        match excluded(dir) {
            Some(w) => why = why.or(Some(w)),
            None => left.push(dir.as_path()),
        }
    }
    if let (true, Some(why)) = (left.is_empty(), why) {
        return Some(("excluded", why.into()));
    }
    let query = "kMDItemFSName == \"*.json\" || kMDItemFSName == \"*.wav\" || kMDItemFSName == \"*.m4a\"";
    let n: u64 = left.iter().filter_map(|dir| run("/usr/bin/mdfind", &["-onlyin", &dir.to_string_lossy(), "-count", query])?.trim().parse::<u64>().ok()).sum();
    if n > 0 {
        return Some(("indexed", format!("Spotlight finds {n} of its calls")));
    }
    // Nothing found (an empty folder, or one excluded): files of our own.
    ask(&left, me)
}

/// Whether Spotlight finds a file written to one of `dirs` for the purpose.
fn ask(dirs: &[&Path], me: &Turn) -> Option<(&'static str, String)> {
    let mut probes = Vec::new();
    let mut failed = None;
    for dir in dirs {
        match Probe::write(dir) {
            Ok(p) => probes.push((dir, format!("kMDItemFSName == \"{}\"", p.0.file_name()?.to_string_lossy()), p)),
            Err(p) => failed = Some(p),
        }
    }
    if let (true, Some(p)) = (probes.is_empty(), failed) {
        return Some(("unknown", format!("couldn't write to it. {p}")));
    }
    for _ in 0..ASKS {
        if !me.is_newest() {
            return None;
        }
        std::thread::sleep(ASK_EVERY);
        if probes.iter().any(|(dir, query, _)| run("/usr/bin/mdfind", &["-onlyin", &dir.to_string_lossy(), query]).is_some_and(|s| !s.trim().is_empty())) {
            return Some(("indexed", "Spotlight indexed a file written to it".into()));
        }
    }
    Some(("unknown", "Spotlight didn't find a file written to it within two minutes: it's probably excluded, but macOS doesn't let apps read the list".into()))
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = std::process::Command::new(cmd).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leftovers go, and nothing else: not a check's going on now, not a file of somebody's.
    #[test]
    fn files_of_checks_cut_short_are_cleared() {
        let dir = crate::db::TestDir::new("spotlight");
        let there = |n: &str| dir.join(n).exists();
        let kept = ["trunk-pro-spotlight-check-notes.txt", "trunk-pro-spotlight-check-12.json", "trunk-pro-spotlight-check-12-old.txt", "call.wav"];
        for n in ["trunk-pro-spotlight-check-1201.txt", "trunk-pro-spotlight-check-3309-2.txt"].iter().chain(&kept) {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        clear_leftovers(&dir, Duration::from_secs(60));
        assert!(there("trunk-pro-spotlight-check-1201.txt"), "new: a check may be at it");
        clear_leftovers(&dir, Duration::ZERO);
        assert!(!there("trunk-pro-spotlight-check-1201.txt") && !there("trunk-pro-spotlight-check-3309-2.txt"));
        assert!(kept.iter().all(|n| there(n)));
    }

    /// Checks that overlap (#531: the folder changed during one, and maybe back) each take away their own
    /// file and no other's; one no longer wanted stops with no answer; quitting takes what's left.
    #[test]
    fn each_check_takes_away_its_own_file() {
        let (a, b) = (crate::db::TestDir::new("spotlight-a"), crate::db::TestDir::new("spotlight-b"));
        let first = Probe::write(&a).unwrap();
        let second = Probe::write(&b).unwrap();
        let third = Probe::write(&a).unwrap();
        let there = [first.0.clone(), second.0.clone(), third.0.clone()];
        let now = || there.each_ref().map(|p| p.exists());
        assert_eq!(now(), [true, true, true]);
        drop(first);
        assert_eq!(now(), [false, true, true]);
        let (checks, old) = { let c = Newest::default(); let old = c.begin(); (c, old) };
        checks.begin();
        assert!(ask(&[&a, &b.join("new")], &old).is_none());
        assert!(b.join("new").is_dir(), "made, as a call would");
        assert_eq!(std::fs::read_dir(&*a).unwrap().count(), 1, "only the third's");
        drop(second);
        assert_eq!(now(), [false, false, true]);
        quit();
        assert_eq!(now(), [false, false, false]);
    }
}
