//! Update check and download from GitHub releases, over WinHTTP (no extra HTTP stack).
//!
//! * The latest version comes from the redirect of `github.com/<repo>/releases/latest` to
//!   `.../releases/tag/vX.Y.Z`, so no API token, JSON parsing or rate-limited API is involved.
//! * Assets are downloaded from `releases/download/vX.Y.Z/<name>` and checked against the
//!   release's `SHA256SUMS.txt` before anything is replaced or run.
//! * Only GitHub is contacted, and nothing about the user or the device is sent.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub type Version = (u32, u32, u32);

/// The version this executable was built as.
pub fn current() -> Version {
    parse_version(env!("CARGO_PKG_VERSION")).unwrap_or((0, 0, 0))
}

/// Parses `1.2.3` or `v1.2.3` (anything after a `-` or `+` is ignored).
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches('v');
    let s = s.split(['-', '+']).next()?;
    let mut it = s.split('.').map(|p| p.parse::<u32>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

pub fn format_version(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// A release newer than the running version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub repo: &'static str,
}

impl Release {
    pub fn tag(&self) -> String {
        format!("v{}", format_version(self.version))
    }

    /// Release page, with the changelog section as notes.
    pub fn page_url(&self) -> String {
        format!("https://github.com/{}/releases/tag/{}", self.repo, self.tag())
    }

    pub fn asset_url(&self, name: &str) -> String {
        format!("https://github.com/{}/releases/download/{}/{}", self.repo, self.tag(), name)
    }

    /// Downloads an asset of this release and checks it against `SHA256SUMS.txt`.
    pub fn download_verified(&self, name: &str) -> Result<Vec<u8>, String> {
        let sums = http::get(&self.asset_url("SHA256SUMS.txt"), true)?;
        let sums = String::from_utf8_lossy(&sums.body).into_owned();
        let expected = expected_hash(&sums, name).ok_or_else(|| format!("{name} is not listed in SHA256SUMS.txt"))?;
        let file = http::get(&self.asset_url(name), true)?;
        if file.status != 200 {
            return Err(format!("downloading {name} failed (HTTP {})", file.status));
        }
        let actual = sha256_hex(&file.body);
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(format!("{name} does not match its checksum; nothing was changed"));
        }
        Ok(file.body)
    }
}

/// Asks GitHub for the latest release. `Ok(None)`: already up to date.
pub fn check(repo: &'static str) -> Result<Option<Release>, String> {
    let r = http::get(&format!("https://github.com/{repo}/releases/latest"), false)?;
    let location = r.location.ok_or_else(|| format!("unexpected answer from GitHub (HTTP {})", r.status))?;
    let tag = location.rsplit('/').next().unwrap_or_default();
    let version = parse_version(tag).ok_or_else(|| format!("unexpected release tag {tag:?}"))?;
    Ok((version > current()).then_some(Release { version, repo }))
}

/// Finds `name`'s hash in a `sha256sum`-style file (`<hex>  <name>` per line).
pub fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut f = l.split_whitespace();
        let hash = f.next()?;
        let file = f.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_string())
    })
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Replaces the running executable with `new`, keeping the old one as `<exe>.old` until the
/// next start (Windows lets a running exe be renamed, not overwritten). Returns the exe path.
pub fn replace_running_exe(new: &[u8]) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let staged = sibling(&exe, "new");
    let old = sibling(&exe, "old");
    std::fs::write(&staged, new).map_err(|e| format!("cannot write next to the app: {e}"))?;
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&exe, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("cannot replace the app: {e}"));
    }
    if let Err(e) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("cannot replace the app: {e}"));
    }
    Ok(exe)
}

/// Removes the `<exe>.old` left by a previous update.
pub fn cleanup_previous() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(sibling(&exe, "old"));
    }
}

fn sibling(exe: &Path, ext: &str) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(format!(".{ext}"));
    PathBuf::from(s)
}

mod http {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;

    const AGENT: &str = concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION"));
    /// Generous cap for an installer; anything larger is not ours.
    const MAX_BODY: usize = 64 << 20;

    pub struct Response {
        pub status: u32,
        pub location: Option<String>,
        pub body: Vec<u8>,
    }

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn err(what: &str) -> String {
        format!("{what} failed (error {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
    }

    /// Splits `https://host/path` (only HTTPS is accepted).
    pub fn split_url(url: &str) -> Option<(&str, &str)> {
        let rest = url.strip_prefix("https://")?;
        let slash = rest.find('/').unwrap_or(rest.len());
        let (host, path) = rest.split_at(slash);
        (!host.is_empty()).then_some((host, if path.is_empty() { "/" } else { path }))
    }

    /// HTTPS GET. With `follow` false, redirects are returned (status + `location`) instead.
    pub fn get(url: &str, follow: bool) -> Result<Response, String> {
        let (host, path) = split_url(url).ok_or_else(|| format!("not an https URL: {url}"))?;
        unsafe {
            let session = Handle(WinHttpOpen(wide(AGENT).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
            if session.0.is_null() {
                return Err(err("WinHttpOpen"));
            }
            let timeout: u32 = 30_000;
            WinHttpSetOption(session.0, WINHTTP_OPTION_RECEIVE_TIMEOUT, &timeout as *const u32 as *const c_void, 4);
            let connect = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
            if connect.0.is_null() {
                return Err(err("connecting to GitHub"));
            }
            let request = Handle(WinHttpOpenRequest(
                connect.0,
                wide("GET").as_ptr(),
                wide(path).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return Err(err("WinHttpOpenRequest"));
            }
            if !follow {
                let off: u32 = WINHTTP_DISABLE_REDIRECTS;
                WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as *const c_void, 4);
            }
            if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
                return Err(err("contacting GitHub"));
            }
            let mut status: u32 = 0;
            let mut len: u32 = 4;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                &mut status as *mut u32 as *mut c_void,
                &mut len,
                null_mut(),
            );
            let mut buf = [0u16; 1024];
            let mut len = (buf.len() * 2) as u32;
            let location = (WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, null(), buf.as_mut_ptr() as *mut c_void, &mut len, null_mut()) != 0)
                .then(|| String::from_utf16_lossy(&buf[..len as usize / 2]));

            let mut body = Vec::new();
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                    return Err(err("downloading"));
                }
                if avail == 0 {
                    break;
                }
                let start = body.len();
                if start + avail as usize > MAX_BODY {
                    return Err("download is unexpectedly large".into());
                }
                body.resize(start + avail as usize, 0);
                let mut read: u32 = 0;
                if WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut c_void, avail, &mut read) == 0 {
                    return Err(err("downloading"));
                }
                body.truncate(start + read as usize);
            }
            Ok(Response { status, location, body })
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn splits_urls() {
            assert_eq!(super::split_url("https://github.com/a/b"), Some(("github.com", "/a/b")));
            assert_eq!(super::split_url("https://github.com"), Some(("github.com", "/")));
            assert_eq!(super::split_url("http://github.com/a"), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.1.3"), Some((0, 1, 3)));
        assert_eq!(parse_version("1.20.0-beta.1"), Some((1, 20, 0)));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("latest"), None);
        assert!((0, 1, 10) > (0, 1, 9)); // numeric, not lexical
    }

    #[test]
    fn checksum_lines() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!("{a}  app.exe\n{b}  app-setup.exe\r\nshort  other.exe\n");
        assert_eq!(expected_hash(&sums, "app-setup.exe"), Some(b));
        assert_eq!(expected_hash(&sums, "app.exe"), Some(a));
        assert_eq!(expected_hash(&sums, "other.exe"), None);
        assert_eq!(expected_hash(&sums, "missing.exe"), None);
    }

    #[test]
    fn hashes() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn release_urls() {
        let r = Release { version: (0, 2, 0), repo: "owner/app" };
        assert_eq!(r.page_url(), "https://github.com/owner/app/releases/tag/v0.2.0");
        assert_eq!(r.asset_url("SHA256SUMS.txt"), "https://github.com/owner/app/releases/download/v0.2.0/SHA256SUMS.txt");
    }
}
