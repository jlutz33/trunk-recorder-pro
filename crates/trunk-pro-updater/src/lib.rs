//! The recorder's update helper: it downloads one file of a newer release, checks it, and ends. It installs nothing.
//!
//! The recorder starts it when there's a file to get ([`Fetch::command`]), and says which: where it is, its SHA-256 from
//! the release's `SHA256SUMS`, and where to put it. The file is there under its own name only when it's whole and right;
//! whatever goes wrong leaves nothing but what was there before, and the reason on stderr, for the user.
//!
//! The same code is two programs, each where its system wants one: on a Mac an app of its own inside the recorder's
//! (`Contents/Helpers/Trunk Recorder Pro Updater.app`, this crate's binary), on Windows `trunk-pro-launcher.exe`, asked
//! with [`VERB`] first. Neither runs unless the recorder has something for it to get (`monitor.downloadUpdates`).
//!
//! The checksum is the release's own, so it tells a broken download from a good one, not who made the release. The file
//! is marked as downloaded ([`marked`]), so the system looks at that when it's opened.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub mod marked;

/// What the Mac's helper app is called, and who a download says it's by.
pub const NAME: &str = "Trunk Recorder Pro Updater";
/// The first argument of a program asked to be the helper.
pub const VERB: &str = "fetch-update";

/// Most a file may be, and how long it may take to come: on a slow line, a while.
const LARGEST: u64 = 400 << 20;
const LIMIT: Duration = Duration::from_secs(30 * 60);
const CONNECTS: Duration = Duration::from_secs(30);

/// One file to get.
#[derive(Clone, Debug, PartialEq)]
pub struct Fetch {
    pub url: String,
    /// Its SHA-256, in hexadecimal.
    pub sha256: String,
    /// The file it becomes. Its folder is made if it isn't there.
    pub to: PathBuf,
}

impl Fetch {
    /// `helper` asked for this: what ends with status 0 once the file is there, and else with why on stderr.
    pub fn command(&self, helper: &Path) -> Command {
        let mut c = Command::new(helper);
        c.arg(VERB).arg(&self.url).arg(&self.sha256).arg(&self.to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        c
    }

    /// What [`Fetch::command`] asked for, from the arguments after [`VERB`].
    fn of(mut args: impl Iterator<Item = OsString>) -> Option<Fetch> {
        let mut text = || args.next()?.into_string().ok();
        let (url, sha256) = (text()?, text()?);
        let fetch = Fetch { url, sha256, to: args.next()?.into() };
        args.next().is_none().then_some(fetch)
    }

    /// Get it.
    pub fn run(&self) -> Result<(), String> {
        let (Some(folder), Some(name)) = (self.to.parent(), self.to.file_name().and_then(|n| n.to_str())) else {
            return Err(format!("{} isn't a file to download to.", self.to.display()));
        };
        fs::create_dir_all(folder).map_err(|e| cant("made", folder, e))?;
        if sum_of(&self.to).is_ok_and(|s| s.eq_ignore_ascii_case(&self.sha256)) {
            return Ok(());
        }
        // (Its own: another recorder here may be having the same file downloaded.)
        let part = Part(folder.join(format!(".{name}.{}.part", std::process::id())));
        self.get(name, &part.0)?;
        // (Before it has its name: there's no moment when it's there and not marked.)
        marked::downloaded(&part.0, &self.url);
        fs::rename(&part.0, &self.to).map_err(|e| cant("put in place", &self.to, e))
    }

    /// Download it to `part`, and check it.
    fn get(&self, name: &str, part: &Path) -> Result<(), String> {
        // (Over HTTPS alone, wherever it's sent on to. The tests' server hasn't any.)
        let config = ureq::Agent::config_builder().timeout_global(Some(LIMIT)).timeout_connect(Some(CONNECTS)).https_only(!cfg!(test));
        let agent: ureq::Agent = config.user_agent(concat!("trunk-pro-updater/", env!("CARGO_PKG_VERSION"))).http_status_as_error(false).build().into();
        let mut answer = agent.get(&self.url).call().map_err(|e| format!("{name} couldn't be downloaded ({e})."))?;
        if answer.status() != 200 {
            return Err(format!("{name} couldn't be downloaded (HTTP {}).", answer.status().as_u16()));
        }
        let mut out = fs::File::create(part).map_err(|e| cant("written", part, e))?;
        // (One byte more than it may be is enough to know that it's too much.)
        let mut body = answer.body_mut().as_reader().take(LARGEST + 1);
        let (mut sum, mut came, mut buf) = (Sha256::new(), 0u64, vec![0; 64 << 10]);
        loop {
            let n = match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("The download of {name} broke off after {} MB ({e}).", came >> 20)),
            };
            out.write_all(&buf[..n]).map_err(|e| cant("written", part, e))?;
            sum.update(&buf[..n]);
            came += n as u64;
        }
        if came > LARGEST {
            return Err(format!("{name} is more than {} MB, more than a release's file should be, so it wasn't kept.", LARGEST >> 20));
        }
        if !hex(&sum.finalize()).eq_ignore_ascii_case(&self.sha256) {
            return Err(format!("The download of {name} doesn't match the release's checksum, so it wasn't kept."));
        }
        // (On the disk itself: its name may outlast a power cut that what's in it doesn't.)
        out.sync_all().map_err(|e| cant("written", part, e))
    }
}

/// The helper, run with the arguments after its own name: [`VERB`], then what [`Fetch::command`] gave.
pub fn main(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let asked = args.next().filter(|verb| verb == VERB).and_then(|_| Fetch::of(args));
    let Some(fetch) = asked else {
        eprintln!("{NAME} downloads a newer release for Trunk Recorder Pro, which starts it: {VERB} <url> <sha256> <file>");
        return ExitCode::from(2);
    };
    match fetch.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

/// The download under way, gone when this is (once it has its own name, there's nothing left to go).
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The SHA-256 of the file at `path`.
fn sum_of(path: &Path) -> io::Result<String> {
    let (mut f, mut sum, mut buf) = (fs::File::open(path)?, Sha256::new(), vec![0; 64 << 10]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(hex(&sum.finalize())),
            n => sum.update(&buf[..n]),
        }
    }
}

fn cant(be: &str, path: &Path, e: io::Error) -> String {
    format!("{} can't be {be} ({e}).", path.display())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const FILE: &str = "trunk-pro-0.9.2-macos.dmg";

    /// A folder of a test's own, gone with it.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("trunk-pro-updater-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A server on this computer that answers every request with `status` and `body`, of which it says there are
    /// `says` bytes: its address, and how often it was asked.
    fn serving(status: u16, body: &'static [u8], says: usize) -> (String, Arc<AtomicUsize>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (at, asked) = (format!("http://{}/{FILE}", l.local_addr().unwrap()), Arc::new(AtomicUsize::new(0)));
        let count = asked.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let (mut got, mut buf) = (Vec::new(), [0; 4096]);
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut buf) {
                        Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {says}\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(body);
            }
        });
        (at, asked)
    }

    fn fetch(url: &str, of: &[u8], dir: &Folder) -> Fetch {
        Fetch { url: url.into(), sha256: hex(&Sha256::digest(of)), to: dir.0.join(FILE) }
    }

    #[test]
    fn it_comes_whole_and_once() {
        static DATA: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| (0..300_000u32).flat_map(u32::to_le_bytes).collect());
        let (url, asked) = serving(200, &DATA, DATA.len());
        let dir = Folder::new("whole");
        let f = Fetch { to: dir.0.join("made/for it").join(FILE), ..fetch(&url, &DATA, &dir) };
        assert_eq!(f.run(), Ok(()));
        assert!(fs::read(&f.to).unwrap() == *DATA);
        // Asked for again, it's there. (Whichever case the checksum was written in.)
        assert_eq!(Fetch { sha256: f.sha256.to_uppercase(), ..f.clone() }.run(), Ok(()));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Damaged since: it comes again.
        fs::write(&f.to, vec![0; DATA.len()]).unwrap();
        assert_eq!(f.run(), Ok(()));
        assert!(fs::read(&f.to).unwrap() == *DATA && asked.load(Ordering::SeqCst) == 2);
    }

    /// Whatever comes that isn't the file leaves nothing, and what was there stays.
    #[test]
    fn what_isn_t_the_file_isn_t_kept() {
        let dir = Folder::new("wrong");
        fs::write(dir.0.join(FILE), "before").unwrap();
        let refused = |status, body: &'static [u8], says, why: &str| {
            let e = fetch(&serving(status, body, says).0, b"what it should be", &dir).run().unwrap_err();
            assert!(e.contains(why) && e.starts_with(FILE) | e.starts_with("The download of"), "{e}");
            assert_eq!((dir.names(), fs::read(dir.0.join(FILE)).unwrap().as_slice()), (vec![FILE.to_string()], &b"before"[..]));
        };
        for other in ["what it shouldn't", "what", "what it should be and more"] {
            refused(200, other.as_bytes(), other.len(), "doesn't match the release's checksum");
        }
        refused(404, b"what it should be", 17, "(HTTP 404)");
        refused(200, b"what it sh", 17, "broke off");
        let nowhere = fetch("http://127.0.0.1:1/x", b"", &dir).run().unwrap_err();
        assert!(nowhere.contains("couldn't be downloaded"), "{nowhere}");
    }

    /// What the recorder asks is what the helper hears, a path with spaces too; anything else is no request.
    #[test]
    fn the_helper_hears_what_the_recorder_asked() {
        let f = Fetch { url: "https://example.org/a b".into(), sha256: "ab12".into(), to: "/some where/file.dmg".into() };
        let c = f.command(Path::new("helper"));
        let args = || c.get_args().map(OsString::from);
        assert_eq!(args().next().unwrap(), VERB);
        assert_eq!(Fetch::of(args().skip(1)), Some(f));
        assert_eq!(Fetch::of(args().skip(2)), None, "too few");
        assert_eq!(Fetch::of(args()), None, "too many");
        assert_eq!(main(["serve".into()].into_iter()), ExitCode::from(2));
        assert_eq!(main(args().take(3)), ExitCode::from(2));
    }
}
