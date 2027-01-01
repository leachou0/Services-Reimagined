//! Finds a newer release on GitHub and downloads it into memory. Nothing else in the app goes online.
//!
//! The part with admin rights downloads the file itself. So nothing that other programs could change lies between GitHub and Program Files.
use serde_json::Value;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::core::{HSTRING, PCWSTR, w};

/// Where releases come from, and the file this app takes from them.
struct Source { latest: &'static str, files: &'static str, asset: &'static str }
const OURS: Source = Source {
    latest: "https://api.github.com/repos/leachou0/Services-Reimagined/releases/latest",
    files: "https://github.com/leachou0/Services-Reimagined/releases/download/",
    asset: "Services-Reimagined-Setup.exe", // the same program as the installed one
};
const LARGEST: u64 = 50_000_000;
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
struct Release { version: String, url: String, size: u64, sha256: String }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble { /** GitHub could not be reached, or gave an answer that makes no sense. */ Offline, /** Not the file that GitHub lists. */ Damaged, /** Nothing newer is there. */ Latest }

/// "v1.2.3" as numbers, so 0.10.0 counts as newer than 0.9.9.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}
/// The release in GitHub's answer, if it is newer than `current` and has everything needed to check the file.
fn newer(answer: &Value, current: &str, from: &Source) -> Option<Release> {
    let version = numbers(answer["tag_name"].as_str()?)?;
    if version <= numbers(current)? { return None; }
    let asset = answer["assets"].as_array()?.iter().find(|a| a["name"] == from.asset)?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(from.files))?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:").filter(|h| h.len() == 64)?;
    let size = asset["size"].as_u64().filter(|s| (1..=LARGEST).contains(s))?;
    Some(Release { version: version.map(|n| n.to_string()).join("."), url: url.into(), size, sha256: sha256.to_lowercase() })
}
fn sha256(data: &[u8]) -> String {
    let mut hash = [0u8; 32];
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.is_err() { return String::new(); }
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

struct Handle(*mut core::ffi::c_void);
impl Handle { fn new(h: *mut core::ffi::c_void) -> Result<Handle, Trouble> { if h.is_null() { Err(Trouble::Offline) } else { Ok(Handle(h)) } } }
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }

/// Downloads an address into memory, `limit` bytes at most. None if there is nothing at that address.
/// Windows checks the certificate, and never follows a redirect from https to http.
fn get(url: &str, limit: u64) -> Result<Option<Vec<u8>>, Trouble> {
    let bad = |_: windows::core::Error| Trouble::Offline;
    let (host, path) = url.strip_prefix("https://").and_then(|r| r.split_once('/')).ok_or(Trouble::Offline)?;
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("Services-Reimagined"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000).map_err(bad)?;
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(bad)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(bad)?;
        let (mut status, mut length) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut _ as _), &mut length, std::ptr::null_mut()).map_err(bad)?;
        match status { 200 => {} 404 => return Ok(None), _ => return Err(Trouble::Offline) }
        let (mut data, mut part) = (Vec::new(), vec![0u8; 64 * 1024]);
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read).map_err(bad)?;
            if read == 0 { return Ok(Some(data)); }
            data.extend_from_slice(&part[..read as usize]);
            if data.len() as u64 > limit { return Err(Trouble::Damaged); }
        }
    }
}
fn latest(from: &Source, current: &str) -> Result<Option<Release>, Trouble> {
    // Before the first release there is nothing at this address.
    let Some(answer) = get(from.latest, 2_000_000)? else { return Ok(None) };
    Ok(newer(&serde_json::from_slice(&answer).map_err(|_| Trouble::Offline)?, current, from))
}
fn download(release: &Release) -> Result<Vec<u8>, Trouble> {
    let data = get(&release.url, release.size)?.ok_or(Trouble::Offline)?;
    if data.len() as u64 == release.size && sha256(&data) == release.sha256 && data.starts_with(b"MZ") { Ok(data) } else { Err(Trouble::Damaged) }
}
/// The newer version on GitHub, if there is one.
pub fn check() -> Result<Option<String>, Trouble> { latest(&OURS, VERSION).map(|r| r.map(|r| r.version)) }
/// The newer version and its program file, checked. Never an older one, whatever the window asked for.
pub fn fetch() -> Result<(String, Vec<u8>), Trouble> {
    let release = latest(&OURS, VERSION)?.ok_or(Trouble::Latest)?;
    let data = download(&release)?;
    Ok((release.version, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn answer(tag: &str) -> Value {
        json!({ "tag_name": tag, "assets": [
            { "name": "other.exe", "size": 9, "digest": "sha256:00", "browser_download_url": "https://example.com/x" },
            { "name": OURS.asset, "size": 5, "digest": format!("sha256:{}", "AB".repeat(32)), "browser_download_url": format!("{}{tag}/{}", OURS.files, OURS.asset) } ] })
    }
    #[test]
    fn only_a_higher_number_is_newer() {
        for (tag, current, want) in [("v0.10.0", "0.9.9", true), ("0.2.0", "0.1.0", true), ("v0.1.0", "0.1.0", false), ("v0.0.9", "0.1.0", false), ("v0.2", "0.1.0", false), ("v0.2.0-beta", "0.1.0", false), ("v0.+2.0", "0.1.0", false), ("vv0.2.0", "0.1.0", false), ("", "0.1.0", false)] {
            assert_eq!(newer(&answer(tag), current, &OURS).is_some(), want, "{tag} after {current}");
        }
        let r = newer(&answer("v0.2.0"), "0.1.0", &OURS).unwrap();
        assert_eq!((r.version.as_str(), r.size, r.sha256), ("0.2.0", 5, "ab".repeat(32)));
    }
    #[test]
    fn a_release_that_cannot_be_checked_is_left_alone() {
        for (key, value) in [("browser_download_url", json!("https://example.com/Services-Reimagined-Setup.exe")), ("digest", json!(null)), ("digest", json!("md5:00")), ("size", json!(0)), ("size", json!(LARGEST + 1)), ("name", json!("x.exe"))] {
            let mut a = answer("v9.0.0");
            a["assets"][1][key] = value.clone();
            assert_eq!(newer(&a, "0.1.0", &OURS), None, "{key} {value}");
        }
        for a in [json!(null), json!([]), json!({ "tag_name": "v9.0.0" })] { assert_eq!(newer(&a, "0.1.0", &OURS), None); }
    }
    #[test]
    fn the_hash_is_sha256() { assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"); }
    #[test]
    fn only_https_is_used() { assert_eq!(get("http://github.com/", 10), Err(Trouble::Offline)); }
    /// Against our own newest release: it must be found from an older version, and its file must pass every check.
    #[test]
    #[ignore = "goes online"]
    fn online_our_own_release_can_be_installed() {
        let release = latest(&OURS, "0.0.9").unwrap().expect("a release");
        assert_eq!(download(&release).unwrap().len() as u64, release.size);
        assert_eq!(latest(&OURS, &release.version), Ok(None));
    }
    /// Against real releases of another project: cargo test online -- --ignored
    #[test]
    #[ignore = "goes online"]
    fn online_a_real_release_is_found_and_checked() {
        let from = Source { latest: "https://api.github.com/repos/leachou0/Tinderust/releases/latest", files: "https://github.com/leachou0/Tinderust/releases/download/", asset: "Tinderust.exe" };
        let release = latest(&from, "0.1.0").unwrap().expect("a release");
        assert_eq!(download(&release).unwrap().len() as u64, release.size);
        assert_eq!(download(&Release { sha256: "0".repeat(64), ..release.clone() }), Err(Trouble::Damaged));
        assert_eq!(download(&Release { size: 1000, ..release }), Err(Trouble::Damaged));
        assert_eq!(latest(&from, "999.0.0"), Ok(None));
        assert_eq!(get("https://api.github.com/repos/leachou0/Tinderust/releases/tags/none", 1000), Ok(None));
        for bad in ["https://expired.badssl.com/", "https://wrong.host.badssl.com/", "https://self-signed.badssl.com/"] { assert_eq!(get(bad, 1_000_000), Err(Trouble::Offline), "{bad}"); }
    }
}
