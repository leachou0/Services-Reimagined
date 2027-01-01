//! Accounts that services run as: finding them, checking a password, and the right to log on as a service.
//! All but `suggestions` and `computer` needs admin rights and is only used in the helper.
use crate::control::{DOES_NOT_EXIST_ACCOUNT, NOT_FOUND_ELSEWHERE, UNCHECKED};
use std::sync::{LazyLock, Mutex, MutexGuard};
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_NONE_MAPPED, HANDLE, NTSTATUS};
use windows::Win32::NetworkManagement::NetManagement::{FILTER_NORMAL_ACCOUNT, MAX_PREFERRED_LENGTH, NetApiBufferFree, NetUserEnum, UF_ACCOUNTDISABLE, USER_INFO_1};
use windows::Win32::Security::Authentication::Identity::*;
use windows::Win32::Security::{LOGON32_LOGON_SERVICE, LOGON32_PROVIDER_DEFAULT, LogonUserW, LookupAccountNameW, PSID, SID_NAME_USE, SidTypeUser};
use windows::Win32::System::SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// This computer's name, as Windows puts it in front of local accounts.
pub fn computer() -> &'static str {
    static NAME: LazyLock<String> = LazyLock::new(|| {
        let mut buffer = [0u16; 64];
        let mut length = buffer.len() as u32;
        let read = unsafe { GetComputerNameExW(ComputerNameNetBIOS, Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
        read.map(|()| String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())])).unwrap_or_default()
    });
    &NAME
}
/// The form that Windows stores. A name alone means an account of this computer.
pub fn full(account: &str) -> String {
    let a = account.trim();
    if a.contains(['\\', '@']) { a.into() } else { format!(r".\{a}") }
}
/// Domain and name. An address like ann@example.com stays whole and has no domain.
fn split(account: &str) -> (Option<String>, String) {
    match full(account).split_once('\\') {
        Some((".", name)) => (Some(computer().into()), name.into()),
        Some((domain, name)) => (Some(domain.into()), name.into()),
        None => (None, account.trim().into()),
    }
}
/// Local users that are turned on, as ".\name".
pub fn suggestions() -> Vec<String> {
    let (mut list, mut count, mut total) = (std::ptr::null_mut::<u8>(), 0, 0);
    let result = unsafe { NetUserEnum(PCWSTR::null(), 1, FILTER_NORMAL_ACCOUNT, &mut list, MAX_PREFERRED_LENGTH, &mut count, &mut total, None) };
    if list.is_null() { return Vec::new(); }
    let users = if result == 0 { unsafe { std::slice::from_raw_parts(list.cast::<USER_INFO_1>(), count as usize) } } else { &[] };
    let mut names: Vec<String> = users.iter().filter(|u| u.usri1_flags.0 & UF_ACCOUNTDISABLE.0 == 0).map(|u| format!(r".\{}", String::from_utf16_lossy(unsafe { u.usri1_name.as_wide() }))).collect();
    unsafe { NetApiBufferFree(Some(list.cast())); }
    names.sort();
    names
}

// ---- The right to log on as a service ----
/// An account's number in Windows.
struct Sid(Vec<u64>);
impl Sid {
    fn get(&self) -> PSID { PSID(self.0.as_ptr().cast_mut().cast()) }
    fn find(account: &str) -> Result<Sid, u32> {
        let (domain, name) = split(account);
        let whole = HSTRING::from(match domain { Some(d) => format!(r"{d}\{name}"), None => name });
        let (mut sid, mut size) = (vec![0u64; 16], 128u32);
        let (mut domain, mut length, mut kind) = (vec![0u16; 1024], 1024u32, SID_NAME_USE::default());
        unsafe { LookupAccountNameW(PCWSTR::null(), &whole, Some(PSID(sid.as_mut_ptr().cast())), &mut size, Some(PWSTR(domain.as_mut_ptr())), &mut length, &mut kind) }
            .map_err(|e| lookup_error(account, crate::control::number(e)))?;
        // Groups and the like cannot run a service.
        if kind == SidTypeUser { Ok(Sid(sid)) } else { Err(DOES_NOT_EXIST_ACCOUNT) }
    }
}
/// Away from a company network, Windows often says only that it does not know the name.
fn lookup_error(account: &str, code: u32) -> u32 {
    let here = split(account).0.is_some_and(|d| d.eq_ignore_ascii_case(computer()));
    match code {
        c if c == ERROR_NONE_MAPPED.0 => if here { DOES_NOT_EXIST_ACCOUNT } else { NOT_FOUND_ELSEWHERE },
        1355 | 1722 | 1789 => 1311, // no answer from the network that knows it
        c => UNCHECKED | c,
    }
}
fn checked(status: NTSTATUS) -> Result<(), u32> { if status.is_ok() { Ok(()) } else { Err(unsafe { LsaNtStatusToWinError(status) }) } }
struct Policy(LSA_HANDLE);
impl Drop for Policy {
    fn drop(&mut self) { unsafe { let _ = LsaClose(self.0); } }
}
const RIGHT: PCWSTR = w!("SeServiceLogonRight");
fn right() -> LSA_UNICODE_STRING {
    let bytes = (unsafe { RIGHT.as_wide() }.len() * 2) as u16;
    LSA_UNICODE_STRING { Length: bytes, MaximumLength: bytes + 2, Buffer: PWSTR(RIGHT.0.cast_mut()) }
}
impl Policy {
    fn open() -> Result<Policy, u32> {
        let mut policy = LSA_HANDLE::default();
        checked(unsafe { LsaOpenPolicy(None, &LSA_OBJECT_ATTRIBUTES::default(), (POLICY_LOOKUP_NAMES | POLICY_CREATE_ACCOUNT | POLICY_VIEW_LOCAL_INFORMATION) as u32, &mut policy) })?;
        Ok(Policy(policy))
    }
    fn has(&self, sid: &Sid) -> Result<bool, u32> {
        let (mut list, mut count) = (std::ptr::null_mut::<LSA_UNICODE_STRING>(), 0);
        match checked(unsafe { LsaEnumerateAccountRights(self.0, sid.get(), &mut list, &mut count) }) {
            Err(e) if e == ERROR_FILE_NOT_FOUND.0 => return Ok(false), // no right at all
            other => other?,
        }
        if list.is_null() { return Ok(false); }
        let wanted = unsafe { RIGHT.as_wide() };
        let found = unsafe { std::slice::from_raw_parts(list, count as usize) }.iter().any(|r| !r.Buffer.is_null() && unsafe { std::slice::from_raw_parts(r.Buffer.0, r.Length as usize / 2) } == wanted);
        unsafe { let _ = LsaFreeMemory(Some(list.cast_const().cast())); }
        Ok(found)
    }
}
/// The right, given to an account for a change that is under way. Dropping this takes it back, if it was given here.
pub struct Grant { policy: Policy, sid: Sid, given: bool, _one: MutexGuard<'static, ()> }
impl Grant {
    pub fn new(account: &str) -> Result<Grant, u32> {
        // One at a time. Otherwise a change that fails could take back what another one relies on.
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let (sid, policy) = (Sid::find(account)?, Policy::open()?);
        let given = !policy.has(&sid)?;
        if given { checked(unsafe { LsaAddAccountRights(policy.0, sid.get(), &[right()]) })?; }
        Ok(Grant { policy, sid, given, _one: one })
    }
    /// The change is made. True if the right is new.
    pub fn keep(mut self) -> bool { std::mem::take(&mut self.given) }
}
impl Drop for Grant {
    fn drop(&mut self) { if self.given { unsafe { let _ = LsaRemoveAccountRights(self.policy.0, self.sid.get(), false, Some(&[right()])); } } }
}
#[cfg(test)]
pub fn may_log_on(account: &str) -> Result<bool, u32> { Policy::open()?.has(&Sid::find(account)?) }
/// Only for the user that the tests make.
#[cfg(test)]
pub fn take_right(account: &str) -> Result<(), u32> {
    assert!(account.ends_with("SvcAppTestAcct"));
    let (sid, policy) = (Sid::find(account)?, Policy::open()?);
    if policy.has(&sid)? { checked(unsafe { LsaRemoveAccountRights(policy.0, sid.get(), false, Some(&[right()])) })?; }
    Ok(())
}

/// Signs in once, the way Windows does when the service starts.
pub fn check_password(account: &str, password: &str) -> Result<(), u32> {
    let (domain, name) = split(account);
    let (domain, name, password) = (domain.map(HSTRING::from), HSTRING::from(name), HSTRING::from(password));
    let mut token = HANDLE::default();
    let domain = domain.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr()));
    unsafe { LogonUserW(&name, domain, &password, LOGON32_LOGON_SERVICE, LOGON32_PROVIDER_DEFAULT, &mut token) }.map_err(|e| told(crate::control::number(e)))?;
    unsafe { let _ = CloseHandle(token); }
    Ok(())
}
/// Errors that say something about the account stay. Any other only means that the check did not work.
fn told(code: u32) -> u32 { if matches!(code, 1311 | 1326 | 1327 | 1330 | 1331 | 1385 | 1793 | 1907 | 1909) { code } else { UNCHECKED | code } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_split_for_windows() {
        assert!(!computer().is_empty());
        assert_eq!(split("Ann"), (Some(computer().into()), "Ann".into()));
        assert_eq!(split(r".\Ann"), (Some(computer().into()), "Ann".into()));
        assert_eq!(split(r"SHOP\Ann"), (Some("SHOP".into()), "Ann".into()));
        assert_eq!(split("ann@example.com"), (None, "ann@example.com".into()));
        assert_eq!((full(" Ann "), full(r"SHOP\Ann")), (r".\Ann".into(), r"SHOP\Ann".into()));
    }
    #[test]
    fn local_users_are_suggested() {
        let all = suggestions();
        assert!(!all.is_empty() && all.iter().all(|a| a.starts_with(r".\") && Sid::find(a).is_ok()), "{all:?}");
    }
    #[test]
    fn only_users_are_found() {
        assert_eq!(Sid::find(r".\no such user").err(), Some(DOES_NOT_EXIST_ACCOUNT));
        assert_eq!(Sid::find(r"BUILTIN\Users").err(), Some(DOES_NOT_EXIST_ACCOUNT), "a group");
    }
    #[test]
    fn an_unknown_company_account_may_only_be_out_of_reach() {
        let here = format!(r"{}\ann", computer());
        for local in ["ann", r".\ann", &here] { assert_eq!(lookup_error(local, 1332), DOES_NOT_EXIST_ACCOUNT); }
        for far in [r"COMPANY\ann", "ann@company.example"] { assert_eq!(lookup_error(far, 1332), NOT_FOUND_ELSEWHERE); }
        for code in [1355, 1722, 1789] { assert_eq!(lookup_error(r"COMPANY\ann", code), 1311); }
        assert_eq!(lookup_error(r"COMPANY\ann", 5), UNCHECKED | 5);
    }
    #[test]
    fn a_check_that_did_not_work_is_not_called_a_wrong_password() {
        assert_eq!((told(1326), told(53)), (1326, UNCHECKED | 53));
    }
}