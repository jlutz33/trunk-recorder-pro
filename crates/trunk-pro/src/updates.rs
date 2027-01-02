//! A newer release of the app: looked for on GitHub once a day (`monitor.checkUpdates`), what the page and the icon say
//! of it, and its download for this computer (`monitor.downloadUpdates`). Nothing is installed, and the recorder itself
//! downloads no more than the release's description and its checksums.
//!
//! The file is downloaded by the update helper ([`trunk_pro_updater`]), a program of its own that comes with the Mac app
//! (an app inside it) and with Windows' zip (`trunk-pro-launcher.exe`). The recorder starts it when there's a file to
//! get, says which and what its checksum is, and hears how it went when it ends: it runs for the length of a download,
//! and with `monitor.downloadUpdates` off never. Where there's none (Linux, a container, the Mac's command-line binary,
//! a build from source), the page has the link to the file.
//!
//! Downloads are in `updates` in the app's config folder ([`crate::config::config_dir`], whichever config this recorder
//! has: they're the user's). Only the newest is kept, and it's removed once that version runs.

use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use serde_json::Value;
use trunk_app::backoff::{Backoff, Every};
use trunk_pro_updater::Fetch;

use crate::store::Latest;

/// Where the app's releases are, and how often it asks for the latest: sooner when it got no answer (offline as it
/// started, rate-limited), or the release hadn't all its files yet.
const APP_REPO: &str = "TrunkRecorder/trunk-recorder-pro";
const ASKS: Every = Every::new(Duration::from_secs(24 * 3600), Backoff::fixed(Duration::from_secs(3600)));
const RUNNING: &str = env!("CARGO_PKG_VERSION");
/// How long after a download that failed it's tried again.
const AGAIN: Duration = Duration::from_secs(3600);
/// A download left unfinished is removed once it's this old (none takes as long).
const ABANDONED: Duration = Duration::from_secs(3600);

/// The newer release, and its download.
pub struct Updates {
    look: Arc<Mutex<Look>>,
    /// The update helper's program. None: this install has none.
    helper: Option<PathBuf>,
    /// Where it downloads to.
    folder: PathBuf,
    getting: Mutex<Getting>,
}

/// A newer release's file, on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub version: String,
    pub path: PathBuf,
}

/// The download, as the helper has it.
#[derive(Default)]
struct Getting {
    /// The helper at work, and which version's file it's getting.
    child: Option<(Child, String)>,
    /// The version whose file didn't come, why, and when it's tried again.
    failed: Option<(String, String, Instant)>,
    /// What's downloaded, as last seen.
    ready: Option<Download>,
    /// The version whose download came while this recorder ran: what the icon has still to announce.
    news: Option<String>,
}

/// `platform.update`: a newer release, as the page is sent it.
#[derive(Debug, PartialEq, Serialize)]
struct Shown {
    version: String,
    /// Its page.
    url: String,
    /// This computer's file of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<Link>,
    /// How its download here is going, when the helper is to make one.
    #[serde(skip_serializing_if = "Option::is_none")]
    download: Option<State>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Link {
    name: String,
    url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
enum State {
    Downloading,
    Ready { path: PathBuf },
    Failed { why: String },
}

// (What only the icons use is for the systems that have them.)
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
impl Updates {
    /// This install's: the helper that came with it, if one did. What's left of versions that aren't newer is removed.
    pub fn new() -> Updates {
        let u = Updates::with(helper(), crate::config::config_dir().join("updates"));
        if u.helper.is_some() {
            tidy(&u.folder, |name| version_of(name).is_some_and(|v| crate::store::newer(v, RUNNING)));
        }
        u
    }

    pub fn with(helper: Option<PathBuf>, folder: PathBuf) -> Updates {
        Updates { look: Arc::default(), helper, folder, getting: Mutex::default() }
    }

    /// Whether this install can download a newer release (`platform.updateHelper`).
    pub fn helps(&self) -> bool {
        self.helper.is_some()
    }

    /// At every tick of the monitor: ask GitHub when it's time to, and see to the download. `check` and `download`:
    /// `monitor.checkUpdates` and `downloadUpdates`. Returns `platform.update`: null when nothing newer is known.
    pub fn tick(&self, check: bool, download: bool) -> Value {
        if !check {
            // Turned off: nothing claimed, and asked at once when it's turned on again.
            *self.look.lock().unwrap() = Look::default();
        } else if self.look.lock().unwrap().due(Instant::now()) {
            let (look, sums) = (self.look.clone(), self.helps());
            let _ = std::thread::Builder::new().name("update-check".into()).spawn(move || {
                // (Its checksums only when there's something to check with them.)
                let latest = crate::store::latest_release(APP_REPO).map(|l| if sums && crate::store::newer(&l.tag, RUNNING) { l.with_sums() } else { l });
                look.lock().unwrap().answered(latest.map(|l| Newer::of(l, RUNNING, sums)), Instant::now());
            });
        }
        let newer = self.look.lock().unwrap().newer.clone();
        serde_json::to_value(self.shown(newer, download, Instant::now())).unwrap_or_default()
    }

    /// `newer` as the page has it at `now`, its download seen to.
    fn shown(&self, newer: Option<Newer>, download: bool, now: Instant) -> Option<Shown> {
        let mut g = self.getting.lock().unwrap();
        let Some(newer) = newer else {
            g.stop();
            g.ready = None;
            return None;
        };
        let state = newer.file.as_ref().and_then(|f| self.download(&mut g, &newer.version, f, download, now));
        g.ready = match &state {
            Some(State::Ready { path }) => Some(Download { version: newer.version.clone(), path: path.clone() }),
            _ => None,
        };
        Some(Shown { version: newer.version, url: newer.page, file: newer.file.map(|f| Link { name: f.name, url: f.url }), download: state })
    }

    /// How the download of `file`, version `version`'s, is going at `now`, the helper started when it's to be (`on`)
    /// and isn't there. None: there's to be none.
    fn download(&self, g: &mut Getting, version: &str, file: &File, on: bool, now: Instant) -> Option<State> {
        let path = self.folder.join(&file.name);
        if let Some((child, of)) = &mut g.child {
            if !on || of != version {
                g.stop();
            } else {
                match child.try_wait() {
                    Ok(None) => return Some(State::Downloading),
                    ended => {
                        match said(child, ended) {
                            None => {
                                log::info!("{} is downloaded, ready to install: {}", file.name, path.display());
                                g.news = Some(version.into());
                            }
                            Some(why) => g.failed = Some((version.into(), why, now + AGAIN)),
                        }
                        g.child = None;
                    }
                }
            }
        }
        // (Whoever put it there: another recorder's helper here, or this one's before a restart.)
        if path.is_file() {
            g.failed = None;
            return Some(State::Ready { path });
        }
        let (Some(helper), Some(sha256), true) = (&self.helper, &file.sha256, on) else {
            g.failed = None;
            return None;
        };
        if let Some((_, why, _)) = g.failed.as_ref().filter(|(of, _, at)| of == version && now < *at) {
            return Some(State::Failed { why: why.clone() });
        }
        tidy(&self.folder, |name| name == file.name);
        match (Fetch { url: file.url.clone(), sha256: sha256.clone(), to: path }).command(helper).spawn() {
            Ok(child) => {
                log::info!("Downloading {} to {}", file.name, self.folder.display());
                g.child = Some((child, version.into()));
                Some(State::Downloading)
            }
            Err(e) => {
                let why = format!("{} couldn't be started ({e}).", trunk_pro_updater::NAME);
                g.failed = Some((version.into(), why.clone(), now + AGAIN));
                Some(State::Failed { why })
            }
        }
    }

    /// What's downloaded of the newer release.
    pub fn download_ready(&self) -> Option<Download> {
        self.getting.lock().unwrap().ready.clone()
    }

    /// The download to announce on this computer: one that came while this recorder ran, once.
    pub fn to_announce(&self) -> Option<Download> {
        let g = self.getting.lock().unwrap();
        g.ready.clone().filter(|d| g.news.as_ref() == Some(&d.version))
    }

    /// Version `version`'s was announced, or can't be: it isn't tried again.
    pub fn announced(&self, version: &str) {
        self.getting.lock().unwrap().news.take_if(|v| v == version);
    }
}

impl Getting {
    /// End the helper, if it's at work. (What it had of the file is removed with the next one's start, [`tidy`].)
    fn stop(&mut self) {
        if let Some((mut child, _)) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Why the helper's run, which `ended`, left no file: what it said last. None: it left one.
fn said(child: &mut Child, ended: std::io::Result<Option<ExitStatus>>) -> Option<String> {
    let status = match ended {
        Ok(Some(status)) if status.success() => return None,
        Ok(Some(status)) => status.to_string(),
        Ok(None) => return None,
        Err(e) => e.to_string(),
    };
    let mut text = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut err, &mut text);
    }
    let why = text.lines().map(str::trim).rfind(|l| !l.is_empty()).map(String::from);
    let why = why.unwrap_or_else(|| format!("{} ended without saying why ({status}).", trunk_pro_updater::NAME));
    log::warn!("A newer release wasn't downloaded: {why}");
    Some(why)
}

/// The update helper that came with this recorder: in the Mac app, beside Windows' program.
fn helper() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let helper = if cfg!(target_os = "macos") {
        me.parent()?.parent()?.join("Helpers").join(format!("{}.app", trunk_pro_updater::NAME)).join("Contents/MacOS/trunk-pro-updater")
    } else if cfg!(windows) {
        me.with_file_name("trunk-pro-launcher.exe")
    } else {
        return None;
    };
    helper.is_file().then_some(helper)
}

/// Remove the releases' files in `folder` that `keep` doesn't, and what downloads that were cut short left.
fn tidy(folder: &Path, keep: impl Fn(&str) -> bool) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let old = || entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|d| d > ABANDONED));
        // (A download under way, another recorder's helper's say, is left to it.)
        let goes = if name.starts_with(".trunk-pro-") && name.ends_with(".part") { old() } else { name.starts_with("trunk-pro-") && !keep(name) };
        if goes {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A release newer than the one running: its page, and this computer's file of it.
#[derive(Clone, Debug, PartialEq)]
struct Newer {
    version: String,
    page: String,
    file: Option<File>,
    /// The release had everything of it that's wanted here. (Its files come after its tag, over some minutes.)
    whole: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct File {
    name: String,
    url: String,
    /// From the release's `SHA256SUMS`.
    sha256: Option<String>,
}

impl Newer {
    /// `latest`, only when it's newer than `running` (so the dashboard needs no "up to date" of its own). `sums`: its
    /// file's checksum is wanted too.
    fn of(latest: Latest, running: &str, sums: bool) -> Option<Newer> {
        let version = latest.tag.trim_start_matches('v').to_string();
        let name = package(&version);
        let file = name.as_ref().and_then(|name| latest.files.get(name).map(|url| File { name: name.clone(), url: url.clone(), sha256: latest.sums.get(name).cloned() }));
        let whole = name.is_none() || file.as_ref().is_some_and(|f| !sums || f.sha256.is_some());
        crate::store::newer(&latest.tag, running).then_some(Newer { version, page: latest.page, file, whole })
    }
}

/// What this computer's file of a release is, as packaging/package.sh names it after the version. None: there's none
/// for it.
fn kind() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => Some("macos.dmg"),
        // (Windows on ARM runs this one.)
        ("windows", _) => Some("windows-x86_64.zip"),
        ("linux", "x86_64") => Some("linux-x86_64.tar.gz"),
        ("linux", "aarch64") => Some("linux-aarch64.tar.gz"),
        _ => None,
    }
}

/// This computer's file in release `version`.
fn package(version: &str) -> Option<String> {
    Some(format!("trunk-pro-{version}-{}", kind()?))
}

/// Which release's file for this computer `name` is.
fn version_of(name: &str) -> Option<&str> {
    name.strip_prefix("trunk-pro-")?.strip_suffix(kind()?)?.strip_suffix('-')
}

/// The look for a newer release: when to ask next (none: now), and what was found.
struct Look {
    asks: Every,
    next: Option<Instant>,
    newer: Option<Newer>,
}

impl Default for Look {
    fn default() -> Look {
        Look { asks: ASKS, next: None, newer: None }
    }
}

impl Look {
    /// Whether to ask at `now`: if so, taken as not answered until it is ([`Look::answered`]).
    fn due(&mut self, now: Instant) -> bool {
        let due = self.next.is_none_or(|t| now >= t);
        if due {
            self.next = Some(now + self.asks.asked(false));
        }
        due
    }

    /// GitHub's answer at `now`: what's newer than the version running. No answer: what was known stays, and it's
    /// asked again when `due` said; as soon when the release isn't whole yet.
    fn answered(&mut self, latest: Result<Option<Newer>, String>, now: Instant) {
        if let Ok(newer) = latest {
            let whole = newer.as_ref().is_none_or(|n| n.whole);
            (self.next, self.newer) = (Some(now + self.asks.asked(whole)), newer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::TestDir;
    use serde_json::json;

    /// A release `tag`, with every computer's file and its checksum.
    fn release(tag: &str) -> Latest {
        let page = format!("https://github.com/{APP_REPO}/releases/tag/{tag}");
        let names = ["macos.dmg", "windows-x86_64.zip", "linux-x86_64.tar.gz", "linux-aarch64.tar.gz"].map(|of| format!("trunk-pro-{}-{of}", tag.trim_start_matches('v')));
        let files = names.iter().map(|n| (n.clone(), format!("https://github.com/{APP_REPO}/releases/download/{tag}/{n}"))).collect();
        Latest { tag: tag.into(), page, files, sums: names.into_iter().map(|n| (n, "ab12".to_string())).collect() }
    }

    fn newer(version: &str) -> Option<Newer> {
        Newer::of(release(&format!("v{version}")), "0.3.8", true)
    }

    #[test]
    fn a_newer_release_is_shown_and_no_other() {
        let n = newer("0.4.0").unwrap();
        assert_eq!((n.version.as_str(), n.page, n.whole), ("0.4.0", format!("https://github.com/{APP_REPO}/releases/tag/v0.4.0"), true));
        if let Some(name) = package("0.4.0") {
            let url = format!("https://github.com/{APP_REPO}/releases/download/v0.4.0/{name}");
            assert_eq!(n.file, Some(File { name: name.clone(), url, sha256: Some("ab12".into()) }), "this computer's");
            assert_eq!(version_of(&name), Some("0.4.0"));
            // Its files come after its tag: until they're all there, it isn't whole.
            let bare = Newer::of(Latest { files: Default::default(), ..release("v0.4.0") }, "0.3.8", false).unwrap();
            assert_eq!((bare.file, bare.whole), (None, false), "a release without it yet");
            let unsummed = || Latest { sums: Default::default(), ..release("v0.4.0") };
            assert!(!Newer::of(unsummed(), "0.3.8", true).unwrap().whole && Newer::of(unsummed(), "0.3.8", false).unwrap().whole, "its checksum, only where it's wanted");
        }
        assert_eq!(Newer::of(release("v0.3.8"), "0.3.8", true), None, "the one running");
        assert_eq!(Newer::of(release("v0.3.7"), "0.3.8", true), None, "older");
        assert!(Newer::of(release("v0.4.0"), "0.4.0-rc1", true).is_some(), "a release after its prerelease");
        assert_eq!(Newer::of(release("nightly"), "0.3.8", true), None, "not a version");
        assert_eq!((version_of("trunk-pro-0.4.0-browser.zip"), version_of("notes.txt")), (None, None));
    }

    /// Asked at once, then a day after an answer; an hour after none, what was known staying, and an hour after a
    /// release that hasn't its files yet.
    #[test]
    fn a_look_that_gets_no_answer_is_made_again_within_the_hour() {
        let (mut u, t) = (Look::default(), Instant::now());
        let (hour, day) = (Duration::from_secs(3600), Duration::from_secs(24 * 3600));
        let none = || Err("offline".to_string());
        assert!(u.due(t) && !u.due(t), "at the start, once");
        u.answered(none(), t);
        assert!(!u.due(t + hour / 2) && u.due(t + hour));
        let t = t + hour;
        u.answered(Ok(newer("0.4.0")), t);
        assert!(!u.due(t + hour) && u.due(t + day));
        u.answered(none(), t + day);
        assert_eq!(u.newer.as_ref().map(|n| n.version.as_str()), Some("0.4.0"), "still known");
        let t = t + 2 * day;
        u.answered(Ok(newer("0.4.1").map(|n| Newer { whole: false, ..n })), t);
        assert!(u.newer.as_ref().is_some_and(|n| n.version == "0.4.1") && !u.due(t + hour / 2) && u.due(t + hour), "shown, and looked at again");
    }

    /// A stand-in for the helper: a script that does `what` with the file it's asked for, `$4`.
    #[cfg(unix)]
    fn helper(dir: &Path, what: &str) -> Option<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("helper");
        std::fs::write(&path, format!("#!/bin/sh\n[ \"$1\" = {} ] || exit 2\n{what}\n", trunk_pro_updater::VERB)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        Some(path)
    }

    /// `u`'s word on `newer` at `now`, once the helper it started (if it did) has ended.
    #[cfg(unix)]
    fn settled(u: &Updates, newer: &Option<Newer>, on: bool, now: Instant) -> Value {
        let mut shown = u.shown(newer.clone(), on, now);
        for _ in 0..500 {
            if shown.as_ref().and_then(|s| s.download.as_ref()) != Some(&State::Downloading) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            shown = u.shown(newer.clone(), on, now);
        }
        serde_json::to_value(shown).unwrap()
    }

    /// The helper is started for this computer's file, which is shown once it's there, and announced once.
    #[cfg(unix)]
    #[test]
    fn the_helper_downloads_it_and_its_announced_once() {
        let dir = TestDir::new("updates");
        let folder = dir.join("updates");
        let (name, now) = (package("0.4.0").unwrap(), Instant::now());
        let u = Updates::with(helper(&dir, "mkdir -p \"$(dirname \"$4\")\" && echo \"$2 $3\" > \"$4\""), folder.clone());
        assert_eq!(serde_json::to_value(u.shown(None, true, now)).unwrap(), Value::Null);
        // Switched off: nothing is started, and the page has the link alone.
        let off = settled(&u, &newer("0.4.0"), false, now);
        assert_eq!((off.get("download"), &off["file"]["name"], folder.exists()), (None, &json!(name), false));
        assert_eq!(u.shown(newer("0.4.0"), true, now).unwrap().download, Some(State::Downloading));
        assert_eq!(settled(&u, &newer("0.4.0"), true, now)["download"], json!({ "state": "ready", "path": folder.join(&name) }));
        let asked = std::fs::read_to_string(folder.join(&name)).unwrap();
        assert_eq!(asked.trim(), format!("https://github.com/{APP_REPO}/releases/download/v0.4.0/{name} ab12"));
        let ready = Download { version: "0.4.0".into(), path: folder.join(&name) };
        assert_eq!((u.download_ready(), u.to_announce()), (Some(ready.clone()), Some(ready.clone())));
        u.announced("0.4.0");
        u.shown(newer("0.4.0"), true, now);
        assert_eq!((u.download_ready(), u.to_announce()), (Some(ready.clone()), None));
        // After a restart it's still there, and no news.
        let again = Updates::with(None, folder.clone());
        assert_eq!(again.shown(newer("0.4.0"), true, now).unwrap().download, Some(State::Ready { path: folder.join(&name) }));
        assert_eq!((again.download_ready(), again.to_announce()), (Some(ready), None));
        // A newer one yet: the one that's there goes for it.
        let next = package("0.4.1").unwrap();
        assert_eq!(settled(&u, &newer("0.4.1"), true, now)["download"]["path"], json!(folder.join(&next)));
        assert!(!folder.join(&name).exists() && u.to_announce().is_some_and(|d| d.version == "0.4.1"));
        assert_eq!((u.shown(None, true, now), u.download_ready()), (None, None));
    }

    /// Why a download didn't come is shown, and it's tried again in an hour; without a checksum, not at all.
    #[cfg(unix)]
    #[test]
    fn a_download_that_fails_says_why_and_is_tried_again() {
        let dir = TestDir::new("updates-fail");
        let (folder, now) = (dir.join("updates"), Instant::now());
        let u = Updates::with(helper(&dir, "echo starting >&2; echo \"No answer.\" >&2; echo >&2; echo x >> \"$(dirname \"$4\")/tries\"; exit 1"), folder.clone());
        std::fs::create_dir_all(&folder).unwrap();
        let tries = || std::fs::read_to_string(folder.join("tries")).map_or(0, |t| t.lines().count());
        let failed = json!({ "state": "failed", "why": "No answer." });
        assert_eq!(settled(&u, &newer("0.4.0"), true, now)["download"], failed);
        assert_eq!(settled(&u, &newer("0.4.0"), true, now + AGAIN / 2)["download"], failed);
        assert_eq!((tries(), u.download_ready(), u.to_announce()), (1, None, None));
        assert_eq!(settled(&u, &newer("0.4.0"), true, now + AGAIN)["download"], failed);
        assert_eq!(tries(), 2);
        // Switched off, there's no more said of it.
        assert_eq!(settled(&u, &newer("0.4.0"), false, now + AGAIN).get("download"), None);
        // A helper that isn't there.
        let none = Updates::with(Some(dir.join("no helper")), folder.clone());
        let why = settled(&none, &newer("0.4.0"), true, now)["download"]["why"].as_str().unwrap().to_string();
        assert!(why.starts_with("Trunk Recorder Pro Updater couldn't be started ("), "{why}");
        // A file that can't be checked isn't downloaded.
        let unsummed = Newer::of(Latest { sums: Default::default(), ..release("v0.4.0") }, "0.3.8", true);
        assert_eq!(settled(&u, &unsummed, true, now + 3 * AGAIN).get("download"), None);
        assert_eq!(tries(), 2);
    }

    /// Only releases' files go, and a download cut short only once nobody can be at it.
    #[test]
    fn only_what_s_of_no_more_use_is_removed() {
        let Some(keep) = package("0.4.0") else { return };
        let dir = TestDir::new("updates-tidy");
        let names = [keep.clone(), package("0.3.9").unwrap(), format!(".{keep}.77.part"), ".trunk-pro-old.1.part".to_string(), "notes.txt".to_string()];
        for name in &names {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let hours_ago = SystemTime::now() - 2 * ABANDONED;
        std::fs::File::options().write(true).open(dir.join(&names[3])).unwrap().set_modified(hours_ago).unwrap();
        tidy(&dir, |name| version_of(name).is_some_and(|v| crate::store::newer(v, "0.3.9")));
        let left = |name: &String| dir.join(name).exists();
        assert_eq!(names.each_ref().map(left), [true, false, true, false, true]);
    }

    /// Asks the real GitHub API (needs the network): `cargo test -p trunk-pro -- --ignored live`.
    #[test]
    #[ignore]
    fn live_latest_release() {
        let get = || crate::store::latest_release(APP_REPO).unwrap().with_sums();
        let (tag, n) = (get().tag, Newer::of(get(), "0.0.1", true).unwrap());
        println!("latest: {n:?}");
        assert!(n.page.starts_with("https://github.com/") && n.whole && (package("1").is_none() || n.file.is_some_and(|f| f.sha256.is_some_and(|s| s.len() == 64))));
        assert!(Newer::of(get(), tag.trim_start_matches('v'), true).is_none(), "already on it: nothing newer");
    }
}
