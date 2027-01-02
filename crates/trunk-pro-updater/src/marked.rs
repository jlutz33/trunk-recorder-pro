//! A file that came from the internet is marked so, as a browser does: macOS and Windows then look at whose it is, and ask,
//! when somebody opens it. Without the mark they'd run it as if it were made here.

use std::path::Path;

/// Mark the file at `path`, which came from `url`. (A disk that keeps no such thing isn't a reason not to have the file.)
#[cfg(target_os = "macos")]
pub fn downloaded(path: &Path, _url: &str) {
    use std::os::unix::ffi::OsStrExt;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // (Flags: downloaded, and not yet agreed to by anybody. When, in hexadecimal. By which program.)
    let value = format!("0081;{now:x};{};", crate::NAME);
    if let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
        // SAFETY: two 0-ended strings and a value of the length given, all of which outlive the call.
        unsafe { libc::setxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) };
    }
}

/// (Windows keeps it in a stream of the file's: zone 3 is the internet.)
#[cfg(windows)]
pub fn downloaded(path: &Path, url: &str) {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    let _ = std::fs::write(stream, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={url}\r\n"));
}

/// (Where nothing asks.)
#[cfg(not(any(target_os = "macos", windows)))]
pub fn downloaded(_path: &Path, _url: &str) {}

#[cfg(test)]
mod tests {
    #[test]
    fn what_was_downloaded_says_so() {
        let dir = crate::tests::Folder::new("marked");
        let f = dir.0.join("file");
        std::fs::write(&f, "x").unwrap();
        super::downloaded(&f, "https://example.org/file");
        #[cfg(target_os = "macos")]
        {
            let said = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(&f).output().unwrap();
            let said = String::from_utf8(said.stdout).unwrap();
            assert!(said.starts_with("0081;") && said.contains(crate::NAME), "{said}");
        }
        #[cfg(windows)]
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", f.display())).unwrap().contains("ZoneId=3"));
        assert_eq!(std::fs::read(&f).unwrap(), b"x");
    }
}
