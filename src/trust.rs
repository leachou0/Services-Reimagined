//! Who signed a service's file, as Windows can prove it. The company name inside a file is only a label.
//!
//! Nothing here uses the network: no revocation lists, no certificates that are not on this PC yet.
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::time::SystemTime;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::Catalog::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::WinTrust::*;
use windows::core::{HRESULT, HSTRING, PCWSTR};

#[derive(Clone, Debug, PartialEq)]
pub enum Signature {
    Valid { signer: String, microsoft: bool },
    Unsigned,
    /// The file was changed after it was signed.
    Broken,
    /// Signed, but Windows cannot confirm by whom.
    Unproven,
    Missing,
    /// Runs in svchost.exe, and Windows does not say which file it loads there.
    Hidden,
    /// A program of Windows that only runs another file, such as cmd.exe. Its signature says nothing about that file.
    Runner,
    Unknown,
}
impl Signature {
    pub fn to_json(&self) -> Value {
        let state = match self {
            Signature::Valid { signer, microsoft } => return json!({ "state": "valid", "signer": signer, "microsoft": microsoft }),
            Signature::Unsigned => "unsigned", Signature::Broken => "broken", Signature::Unproven => "unproven",
            Signature::Missing => "missing", Signature::Hidden => "hidden", Signature::Runner => "runner", Signature::Unknown => "unknown",
        };
        json!({ "state": state, "microsoft": false })
    }
}
/// Microsoft also signs drivers that other companies make, under other names. Those do not count.
fn is_microsoft(signer: &str) -> bool { ["Microsoft Windows", "Microsoft Corporation", "Microsoft Windows Publisher"].contains(&signer) }

const RUNNERS: [&str; 9] = ["cmd.exe", "rundll32.exe", "regsvr32.exe", "dllhost.exe", "powershell.exe", "pwsh.exe", "wscript.exe", "cscript.exe", "mshta.exe"];

/// Who signed this file, if that says who made the service.
pub fn check(file: &str) -> Signature {
    let name = file.rsplit(['\\', '/']).next().unwrap_or("");
    match proven(file) {
        Signature::Valid { microsoft: true, .. } if RUNNERS.iter().any(|r| name.eq_ignore_ascii_case(r)) => Signature::Runner,
        other => other,
    }
}
/// Checks the signature inside the file. Most files of Windows have none, and are listed in a signed catalog instead.
fn proven(file: &str) -> Signature {
    if file.is_empty() { return Signature::Unknown; }
    // Opening a file on another computer would use the network and send this person's sign-in there.
    if file.starts_with(['\\', '/']) { return Signature::Unknown; }
    if ["System32", "SysWOW64"].iter().any(|d| file.eq_ignore_ascii_case(&crate::reader::system("svchost.exe").replace("System32", d))) { return Signature::Hidden; }
    let open = match std::fs::File::open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Signature::Missing,
        Err(_) => return Signature::Unknown,
    };
    let (handle, name) = (HANDLE(open.as_raw_handle()), HSTRING::from(file));
    let mut inside = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(name.as_ptr()), hFile: handle, ..Default::default() };
    match verify(WTD_CHOICE_FILE, WINTRUST_DATA_0 { pFile: &mut inside }) {
        Err(TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN) => listed(handle, &name),
        answer => result(answer),
    }
}
fn result(answer: Result<Signature, HRESULT>) -> Signature {
    match answer {
        Ok(valid) => valid,
        Err(TRUST_E_BAD_DIGEST) => Signature::Broken,
        Err(CRYPT_E_FILE_ERROR) => Signature::Unknown,
        Err(_) => Signature::Unproven,
    }
}
/// Looks for the file in the catalogs of Windows. Newer ones use SHA-256, older ones SHA-1.
fn listed(file: HANDLE, name: &HSTRING) -> Signature {
    let mut best = Signature::Unsigned;
    for kind in ["SHA256", "SHA1"] {
        let Some(admin) = Admin::new(kind) else { return Signature::Unknown };
        let Some(mut hash) = admin.hash(file) else { return Signature::Unknown };
        let tag = HSTRING::from(hash.iter().map(|b| format!("{b:02X}")).collect::<String>());
        let mut last = 0isize;
        loop {
            // This also gives back the one before.
            last = unsafe { CryptCATAdminEnumCatalogFromHash(admin.0, &hash, None, Some(&mut last)) };
            if last == 0 { break; }
            let mut info = CATALOG_INFO { cbStruct: size_of::<CATALOG_INFO>() as u32, ..Default::default() };
            if unsafe { CryptCATCatalogInfoFromContext(last, &mut info, 0) }.is_err() { continue; }
            let mut member = WINTRUST_CATALOG_INFO {
                cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32, pcwszCatalogFilePath: PCWSTR(info.wszCatalogFile.as_ptr()), pcwszMemberTag: PCWSTR(tag.as_ptr()),
                pcwszMemberFilePath: PCWSTR(name.as_ptr()), hMemberFile: file, pbCalculatedFileHash: hash.as_mut_ptr(), cbCalculatedFileHash: hash.len() as u32, hCatAdmin: admin.0, ..Default::default()
            };
            let found = result(verify(WTD_CHOICE_CATALOG, WINTRUST_DATA_0 { pCatalog: &mut member }));
            let sure = matches!(found, Signature::Valid { microsoft: true, .. });
            // A file can be in several catalogs. Microsoft's own counts most, then any that is proven.
            if sure || !matches!(best, Signature::Valid { .. }) { best = found; }
            if sure { let _ = unsafe { CryptCATAdminReleaseCatalogContext(admin.0, last, 0) }; return best; }
        }
        if matches!(best, Signature::Valid { .. }) { break; }
    }
    best
}
struct Admin(isize);
impl Admin {
    fn new(kind: &str) -> Option<Admin> {
        let mut admin = 0;
        unsafe { CryptCATAdminAcquireContext2(&mut admin, None, &HSTRING::from(kind), None, None) }.ok()?;
        Some(Admin(admin))
    }
    fn hash(&self, file: HANDLE) -> Option<Vec<u8>> {
        let mut hash = vec![0u8; 64];
        let mut size = hash.len() as u32;
        unsafe { CryptCATAdminCalcHashFromFileHandle2(self.0, file, &mut size, Some(hash.as_mut_ptr()), None) }.ok()?;
        hash.truncate(size as usize);
        Some(hash)
    }
}
impl Drop for Admin { fn drop(&mut self) { let _ = unsafe { CryptCATAdminReleaseContext(self.0, 0) }; } }

fn verify(choice: WINTRUST_DATA_UNION_CHOICE, what: WINTRUST_DATA_0) -> Result<Signature, HRESULT> {
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32, dwUIChoice: WTD_UI_NONE, fdwRevocationChecks: WTD_REVOKE_NONE, dwUnionChoice: choice, Anonymous: what, dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE | WTD_DISABLE_MD2_MD4, ..Default::default()
    };
    let ask = |data: &mut WINTRUST_DATA| { let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2; unsafe { WinVerifyTrust(HWND(INVALID_HANDLE_VALUE.0), &mut action, (data as *mut WINTRUST_DATA).cast::<c_void>()) } };
    let code = HRESULT(ask(&mut data));
    let answer = if code.is_ok() { unsafe { signer(data.hWVTStateData) }.ok_or(TRUST_E_SUBJECT_NOT_TRUSTED) } else { Err(code) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    ask(&mut data);
    answer
}
/// # Safety
/// `state` must come from a check that is still open.
unsafe fn signer(state: HANDLE) -> Option<Signature> {
    unsafe {
        let all = WTHelperProvDataFromStateData(state);
        if all.is_null() { return None; }
        let first = WTHelperGetProvSignerFromChain(all, 0, false, 0).as_ref()?;
        let certificate = first.pasCertChain.as_ref()?.pCert;
        let mut name = [0u16; 512];
        let length = CertGetNameStringW(certificate, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name)) as usize;
        let signer = String::from_utf16_lossy(&name[..length.saturating_sub(1)]);
        let microsoft = is_microsoft(&signer) && ends_at_microsoft(first.pChainContext);
        Some(Signature::Valid { signer, microsoft })
    }
}
/// Anybody can put "Microsoft Corporation" in a certificate. Only Microsoft has one that ends at its own root.
unsafe fn ends_at_microsoft(chain: *const CERT_CHAIN_CONTEXT) -> bool {
    // There are two groups of roots, and each question covers one.
    !chain.is_null() && [CERT_CHAIN_POLICY_FLAGS(0), MICROSOFT_ROOT_CERT_CHAIN_POLICY_CHECK_APPLICATION_ROOT_FLAG].into_iter().any(|group| {
        let para = CERT_CHAIN_POLICY_PARA { cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32, dwFlags: group, ..Default::default() };
        let mut status = CERT_CHAIN_POLICY_STATUS { cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32, ..Default::default() };
        unsafe { CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_MICROSOFT_ROOT, chain, &para, &mut status) }.as_bool() && status.dwError == 0
    })
}

type Stamp = Option<(u64, SystemTime)>;
fn stamp(file: &str) -> Stamp {
    if file.starts_with(['\\', '/']) { return None; } // not on this PC
    std::fs::metadata(file).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// Remembers the answers, so a file is checked again only if it changed.
#[derive(Default)]
pub struct Checked { known: HashMap<String, (Stamp, Signature)> }
impl Checked {
    /// Checks these files. None if nothing is different from the last answer. `again`: also those that look unchanged.
    pub fn update(&mut self, files: &[String], again: bool, check: impl Fn(&str) -> Signature + Sync) -> Option<Value> {
        let mut now: HashMap<String, (Stamp, Signature)> = HashMap::new();
        let mut open: Vec<(&String, Stamp)> = Vec::new();
        for file in files {
            if now.contains_key(file) || open.iter().any(|(f, _)| *f == file) { continue; }
            let stamp = stamp(file);
            match self.known.get(file) { Some(old) if !again && old.0 == stamp => { now.insert(file.clone(), old.clone()); } _ => open.push((file, stamp)) }
        }
        let check = &check;
        let fresh: Vec<_> = std::thread::scope(|scope| {
            let parts: Vec<_> = open.chunks(open.len().div_ceil(4).max(1)).map(|part| scope.spawn(move || part.iter().map(|(f, s)| ((*f).clone(), (*s, check(f)))).collect::<Vec<_>>())).collect();
            parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
        });
        now.extend(fresh);
        let same = now.len() == self.known.len() && now.iter().all(|(f, (_, s))| self.known.get(f).is_some_and(|(_, old)| old == s));
        self.known = now;
        (!same).then(|| Value::Object(self.known.iter().map(|(f, (_, s))| (f.clone(), s.to_json())).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
    fn windows(name: &str) -> String { format!(r"{}\System32\{name}", std::env::var("SystemRoot").unwrap()) }
    struct Copy(PathBuf);
    impl Copy {
        /// A copy with one byte in the middle changed.
        fn changed(from: &str, name: &str) -> Copy {
            let mut data = std::fs::read(from).unwrap();
            let middle = data.len() / 2;
            data[middle] ^= 1;
            let to = std::env::temp_dir().join(format!("services-app-{}-{name}", std::process::id()));
            std::fs::write(&to, data).unwrap();
            Copy(to)
        }
    }
    impl Drop for Copy { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

    #[test]
    fn only_microsofts_own_names_count() {
        for yes in ["Microsoft Windows", "Microsoft Corporation", "Microsoft Windows Publisher"] { assert!(is_microsoft(yes), "{yes}"); }
        for no in ["Microsoft Windows Hardware Compatibility Publisher", "Microsoft Windows Third Party Application Component", "microsoft windows", "Microsoft Windows ", "Not Microsoft Corporation", "Acme", ""] { assert!(!is_microsoft(no), "{no}"); }
    }
    #[test]
    fn files_of_windows_are_proven_by_their_catalog() {
        assert_eq!(check(&windows("spoolsv.exe")), Signature::Valid { signer: "Microsoft Windows".into(), microsoft: true });
        let copy = Copy::changed(&windows("spoolsv.exe"), "catalog.exe");
        assert_ne!(check(copy.0.to_str().unwrap()), Signature::Valid { signer: "Microsoft Windows".into(), microsoft: true });
    }
    #[test]
    fn a_signature_inside_the_file_is_read_and_a_changed_file_is_noticed() {
        if !std::path::Path::new(EDGE).exists() { return; }
        assert_eq!(check(EDGE), Signature::Valid { signer: "Microsoft Corporation".into(), microsoft: true });
        assert_eq!(check(Copy::changed(EDGE, "edge.exe").0.to_str().unwrap()), Signature::Broken);
    }
    #[test]
    fn what_cannot_be_proven_says_why() {
        assert_eq!(check(std::env::current_exe().unwrap().to_str().unwrap()), Signature::Unsigned);
        assert_eq!(check(&windows("no-such-file.exe")), Signature::Missing);
        assert_eq!(check(""), Signature::Unknown, "the path could not be read");
        assert_eq!(check(&windows("svchost.exe")), Signature::Hidden);
        assert_eq!(check(&windows("SVCHOST.EXE")), Signature::Hidden);
        assert_eq!(check(&windows("drivers")), Signature::Unknown, "a folder");
    }
    #[test]
    fn only_the_real_svchost_hides_its_file() {
        let copy = Copy::changed(&windows("spoolsv.exe"), "x");
        let dir = std::env::temp_dir().join(format!("services-host-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("svchost.exe");
        std::fs::copy(&copy.0, &fake).unwrap();
        let got = check(fake.to_str().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!matches!(got, Signature::Hidden | Signature::Valid { .. }), "{got:?}");
    }
    #[test]
    fn programs_of_windows_that_run_other_files_prove_nothing_about_those() {
        for host in ["cmd.exe", "RUNDLL32.exe", "dllhost.exe", r"WindowsPowerShell\v1.0\powershell.exe"] {
            let s = check(&windows(host));
            assert_eq!((&s, &s.to_json()["microsoft"]), (&Signature::Runner, &json!(false)), "{host}");
        }
    }
    #[test]
    fn a_file_on_another_computer_is_not_opened() {
        for path in [r"\\127.0.0.1\C$\Windows\System32\spoolsv.exe", "//127.0.0.1/x.exe"] { assert_eq!(check(path), Signature::Unknown); }
    }
    #[test]
    fn a_file_is_checked_again_only_if_it_changed() {
        let count = AtomicUsize::new(0);
        let fake = |f: &str| { count.fetch_add(1, Ordering::Relaxed); if f.contains("copy") { Signature::Broken } else { Signature::Unsigned } };
        let copy = Copy::changed(&windows("spoolsv.exe"), "copy.exe");
        let (a, b) = (copy.0.to_str().unwrap().to_string(), windows("spoolsv.exe"));
        let mut checked = Checked::default();
        let first = checked.update(&[a.clone(), b.clone(), a.clone()], false, fake).unwrap();
        assert_eq!((&first[&a]["state"], &first[&b]["state"], count.load(Ordering::Relaxed)), (&json!("broken"), &json!("unsigned"), 2));
        assert_eq!((checked.update(&[a.clone(), b.clone()], false, fake), count.load(Ordering::Relaxed)), (None, 2));
        std::fs::write(&copy.0, "shorter").unwrap();
        let other = checked.update(&[a.clone(), b.clone()], false, |_| Signature::Missing).unwrap();
        assert_eq!((&other[&a]["state"], &other[&b]["state"]), (&json!("missing"), &json!("unsigned")));
        assert!(checked.update(&[a.clone(), b.clone()], true, fake).is_some());
        assert_eq!(count.load(Ordering::Relaxed), 4);
        let left = checked.update(std::slice::from_ref(&b), false, fake);
        assert!(left.is_none_or(|v| v.get(&a).is_none()), "files no service uses are forgotten");
    }
}
