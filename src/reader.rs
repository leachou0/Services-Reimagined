//! Reads Windows services. Every handle is opened with query rights only, so nothing here can change one.
use crate::setting::{Recovery, Setting, Step};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Services::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// In a service's type: it may show windows on the desktop.
pub const INTERACTIVE: u32 = 0x100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start { Automatic, Manual, Disabled }

#[derive(Clone, Debug, Default)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub state: String,
    pub pid: u32,
    pub can_stop: bool,
    pub can_pause: bool,
    /// Windows makes a copy of it for each user.
    pub per_user: bool,
    pub start: Option<Start>,
    pub delayed: bool,
    pub path: String,
    pub account: String,
    /// May show windows on the desktop, if Windows is set up for it.
    pub desktop: bool,
    pub needs: Vec<String>,
    /// Why Windows could not describe this service.
    pub problem: Option<String>,
}
impl Service {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "state": self.state, "pid": self.pid, "start": self.start.map(|s| format!("{s:?}")), "delayed": self.delayed,
            "path": self.path, "account": self.account, "desktop": self.desktop, "needs": self.needs, "problem": self.problem,
            "can_stop": self.can_stop, "can_pause": self.can_pause, "per_user": self.per_user })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Detail {
    /// None if it could not be read, empty if there is none.
    pub about: Option<String>,
    pub file: String,
    pub maker: Option<String>,
    pub triggers: u32,
    /// None if it could not be read.
    pub recovery: Option<Recovery>,
}
impl Detail {
    pub fn to_json(&self) -> Value {
        json!({ "about": self.about, "file": self.file, "maker": self.maker, "triggers": self.triggers,
            "recovery": self.recovery.clone().map(|r| Setting::Recovery(r).to_json()) })
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State { pub id: String, pub state: String, pub pid: u32, pub can_stop: bool, pub can_pause: bool }
impl State {
    pub fn to_json(&self) -> Value { json!({ "id": self.id, "state": self.state, "pid": self.pid, "can_stop": self.can_stop, "can_pause": self.can_pause }) }
}

/// A service or manager handle that closes itself.
pub struct Handle(pub SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { let _ = CloseServiceHandle(self.0); } }
}
pub fn manager() -> Result<Handle, String> {
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE) }.map(Handle).map_err(|e| e.message())
}
pub fn open(manager: &Handle, id: &str, rights: u32) -> windows::core::Result<Handle> {
    debug_assert_eq!(rights & !(SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS), 0, "this app only reads");
    unsafe { OpenServiceW(manager.0, &HSTRING::from(id), rights) }.map(Handle)
}

fn text(p: PWSTR) -> String {
    if p.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { p.as_wide() }) }
}
/// A list of strings that ends with an empty one.
fn texts(p: PWSTR) -> Vec<String> {
    let (mut out, mut at) = (Vec::new(), p);
    while !at.is_null() {
        let part = unsafe { at.as_wide() };
        if part.is_empty() { break; }
        out.push(String::from_utf16_lossy(part));
        at = PWSTR(unsafe { at.0.add(part.len() + 1) });
    }
    out
}
/// u64 keeps the buffer aligned for the structures Windows writes into it.
fn bytes(buffer: &mut [u64]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast(), buffer.len() * 8) }
}

pub fn state_name(state: SERVICE_STATUS_CURRENT_STATE) -> &'static str {
    match state {
        SERVICE_RUNNING => "Running", SERVICE_STOPPED => "Stopped", SERVICE_PAUSED => "Paused",
        SERVICE_START_PENDING => "Starting", SERVICE_STOP_PENDING => "Stopping",
        SERVICE_PAUSE_PENDING => "Pausing", SERVICE_CONTINUE_PENDING => "Resuming", _ => "Unknown",
    }
}
/// Whether it can be stopped, and whether it can be paused.
pub fn accepts(controls: u32) -> (bool, bool) { (controls & SERVICE_ACCEPT_STOP != 0, controls & SERVICE_ACCEPT_PAUSE_CONTINUE != 0) }

/// Display name, state and whether it is per user, of every service, in one call. Cheap enough to repeat.
fn enumerate(manager: &Handle) -> Result<Vec<(String, State, bool)>, String> {
    let mut buffer = vec![0u64; 32 * 1024];
    let (mut out, mut resume) = (Vec::new(), 0u32);
    loop {
        let (mut needed, mut count) = (0, 0);
        let result = unsafe {
            EnumServicesStatusExW(manager.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, Some(bytes(&mut buffer)), &mut needed, &mut count, Some(&mut resume), PCWSTR::null())
        };
        let more = match result { Ok(()) => false, Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() => true, Err(e) => return Err(e.message()) };
        let rows = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize) };
        for row in rows {
            let s = &row.ServiceStatusProcess;
            let (can_stop, can_pause) = accepts(s.dwControlsAccepted);
            let state = State { id: text(row.lpServiceName), state: state_name(s.dwCurrentState).into(), pid: s.dwProcessId, can_stop, can_pause };
            out.push((text(row.lpDisplayName), state, s.dwServiceType.0 & 0xC0 != 0));
        }
        if !more { return Ok(out); }
        if count == 0 { buffer.resize(buffer.len() + needed as usize / 8 + 1, 0); }
    }
}
fn start_from(number: u32) -> Option<Start> {
    match number { 2 => Some(Start::Automatic), 3 => Some(Start::Manual), 4 => Some(Start::Disabled), _ => None }
}
/// The type as stored. The status can show another one, because Windows adds to it what the process could hold.
pub fn stored_type(service: &Handle) -> windows::core::Result<u32> {
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &mut needed)? };
    Ok(unsafe { &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>() }.dwServiceType.0)
}
pub fn config(service: &Handle, entry: &mut Service) -> windows::core::Result<()> {
    let mut buffer = vec![0u64; 1024]; // 8 KB is the most Windows ever returns here
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &mut needed)? };
    let c = unsafe { &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>() };
    entry.start = start_from(c.dwStartType.0);
    entry.path = text(c.lpBinaryPathName);
    entry.account = text(c.lpServiceStartName);
    entry.desktop = c.dwServiceType.0 & INTERACTIVE != 0;
    entry.needs = texts(c.lpDependencies);
    if entry.start == Some(Start::Automatic) {
        entry.delayed = extra(service, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, |d: &SERVICE_DELAYED_AUTO_START_INFO| d.fDelayedAutostart.as_bool()).unwrap_or(false);
    }
    Ok(())
}
/// One of the optional settings. The structure points into the buffer, so it is read before the buffer goes.
fn extra<T, R>(service: &Handle, level: SERVICE_CONFIG, read: impl FnOnce(&T) -> R) -> Option<R> {
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0;
    let mut result = unsafe { QueryServiceConfig2W(service.0, level, Some(bytes(&mut buffer)), &mut needed) };
    if result.as_ref().is_err_and(|e| e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()) {
        buffer.resize(needed as usize / 8 + 1, 0);
        result = unsafe { QueryServiceConfig2W(service.0, level, Some(bytes(&mut buffer)), &mut needed) };
    }
    result.ok()?;
    Some(read(unsafe { &*buffer.as_ptr().cast::<T>() }))
}

// ---- Registry: where Windows keeps the same settings ----
fn key(id: &str) -> HSTRING { HSTRING::from(format!("SYSTEM\\CurrentControlSet\\Services\\{id}")) }
fn registry_text(key: &HSTRING, value: &str) -> Option<String> {
    let value = HSTRING::from(value);
    let mut size = 0u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, &value, RRF_RT_REG_SZ, None, None, Some(&mut size)) }.ok().ok()?;
    let mut buffer = vec![0u16; size as usize / 2 + 1];
    size = (buffer.len() * 2) as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, &value, RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    // The reported size can be larger than the text, so the text ends at its first zero.
    buffer.split(|&c| c == 0).next().filter(|t| !t.is_empty()).map(String::from_utf16_lossy)
}
fn registry_texts(key: &HSTRING, value: &str) -> Vec<String> {
    let mut buffer = vec![0u16; 4096];
    let mut size = (buffer.len() * 2) as u32;
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, &HSTRING::from(value), RRF_RT_REG_MULTI_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
    if read.is_err() { return Vec::new(); }
    buffer.split(|&c| c == 0).take_while(|t| !t.is_empty()).map(String::from_utf16_lossy).collect()
}
fn registry_number(key: &HSTRING, value: &str) -> Option<u32> {
    let (mut number, mut size) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some((&mut number as *mut u32).cast()), Some(&mut size)) }.ok().ok()?;
    Some(number)
}
/// The description in the person's language. Empty if the service has none, None if it cannot be read.
fn registry_about(key: &HSTRING) -> Option<String> {
    registry_number(key, "Type")?; // the service is there and readable
    registry_text(key, "Description").map_or(Some(String::new()), |t| readable(&t))
}
/// Stored text is plain, "@file,-number" for text inside a file, or "@file.inf,%name%;text" for drivers.
fn readable(stored: &str) -> Option<String> {
    if !stored.starts_with('@') { return Some(stored.to_string()); }
    let mut buffer = vec![0u16; 8192];
    if unsafe { SHLoadIndirectString(&HSTRING::from(stored), &mut buffer, None) }.is_ok() {
        return Some(String::from_utf16_lossy(buffer.split(|&c| c == 0).next().unwrap_or_default()));
    }
    stored.split_once(';').map(|(_, text)| text.to_string())
}
/// Recovery steps, or empty ones if the service has none. None if they cannot be read.
fn registry_recovery(key: &HSTRING) -> Option<Recovery> {
    registry_number(key, "Type")?; // the service is there and readable
    let mut buffer = vec![0u8; 4096];
    let mut size = buffer.len() as u32;
    let steps = match unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, &HSTRING::from("FailureActions"), RRF_RT_REG_BINARY, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) } {
        ERROR_SUCCESS => recovery_from(&buffer[..size as usize])?,
        ERROR_FILE_NOT_FOUND => Recovery::default(),
        _ => return None,
    };
    let text = |value| registry_text(key, value).unwrap_or_default();
    Some(Recovery { program: text("FailureCommand"), message: text("RebootMessage"), on_errors: registry_number(key, "FailureActionsOnNonCrashFailures").is_some_and(|n| n != 0), ..steps })
}
/// The same for a service by name, in the window, which may not open every service.
pub fn recovery_now(id: &str) -> Option<Recovery> {
    let service = manager().ok().and_then(|m| open(&m, id, SERVICE_QUERY_CONFIG).ok());
    service.and_then(|s| recovery(&s, id)).or_else(|| registry_recovery(&key(id)))
}
/// The complete recovery settings. None if any part cannot be read, so that a gap never looks like a setting.
pub fn recovery(service: &Handle, id: &str) -> Option<Recovery> {
    let on_errors = extra(service, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, |f: &SERVICE_FAILURE_ACTIONS_FLAG| f.fFailureActionsOnNonCrashFailures.as_bool())?;
    let mut out = extra(service, SERVICE_CONFIG_FAILURE_ACTIONS, |f: &SERVICE_FAILURE_ACTIONSW| {
        let steps = if f.lpsaActions.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(f.lpsaActions, f.cActions as usize) } };
        let steps = steps.iter().map(|a| Some((Step::from_number(a.Type.0.into())?, a.Delay))).collect::<Option<_>>()?;
        Some(Recovery { reset: f.dwResetPeriod, steps, program: text(f.lpCommand), message: text(f.lpRebootMsg), on_errors })
    })??;
    // Windows may hand out a message in the person's language. The stored one is needed to put it back later.
    if let Some(stored) = registry_text(&key(id), "RebootMessage") { out.message = stored; }
    Some(out)
}
/// Windows stores reset time, two unused numbers, the number of steps, one more unused number, then type and delay of each step.
fn recovery_from(data: &[u8]) -> Option<Recovery> {
    let word = |i: usize| data.get(i * 4..i * 4 + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (reset, count) = (word(0)?, word(3)? as usize);
    if count > data.len() / 8 { return None; }
    let steps = (0..count).map(|i| Some((Step::from_number(word(5 + i * 2)?.into())?, word(6 + i * 2)?))).collect::<Option<_>>()?;
    Some(Recovery { reset, steps, ..Default::default() })
}
/// Fills in what Windows refused to say. False if the registry does not know it either.
fn config_from_registry(entry: &mut Service) -> bool {
    let key = key(&entry.id);
    entry.start = registry_number(&key, "Start").and_then(start_from);
    entry.path = registry_text(&key, "ImagePath").unwrap_or_default();
    entry.account = registry_text(&key, "ObjectName").unwrap_or_default();
    entry.needs = registry_texts(&key, "DependOnService");
    entry.desktop = registry_number(&key, "Type").is_some_and(|t| t & INTERACTIVE != 0);
    entry.delayed = entry.start == Some(Start::Automatic) && registry_number(&key, "DelayedAutostart") == Some(1);
    entry.start.is_some()
}
/// Per-user copies are called "Name_1a2b3". Some of their settings are only under "Name".
fn template(id: &str) -> Option<&str> {
    let (base, end) = id.rsplit_once('_')?;
    (!base.is_empty() && !end.is_empty() && end.bytes().all(|b| b.is_ascii_hexdigit())).then_some(base)
}

// ---- What the app asks for ----
/// Everything the list needs to appear.
pub fn list() -> Result<Vec<Service>, String> {
    let manager = manager()?;
    Ok(enumerate(&manager)?.into_iter().map(|(name, s, per_user)| {
        let mut entry = Service { id: s.id, name, state: s.state, pid: s.pid, can_stop: s.can_stop, can_pause: s.can_pause, per_user, ..Default::default() };
        let read = open(&manager, &entry.id, SERVICE_QUERY_CONFIG).and_then(|service| config(&service, &mut entry));
        // A service that cannot be read stays in the list and says why.
        if let Err(e) = read && !config_from_registry(&mut entry) { entry.problem = Some(e.message()); }
        entry
    }).collect())
}
/// State and process only, for keeping the list current.
pub fn states() -> Result<Vec<State>, String> {
    Ok(enumerate(&manager()?)?.into_iter().map(|(_, s, _)| s).collect())
}
/// The slower rest: descriptions, triggers, recovery and who made the file.
pub fn details(services: &[Service]) -> HashMap<String, Detail> {
    std::thread::scope(|scope| {
        let parts: Vec<_> = services.chunks(services.len().div_ceil(4).max(1)).map(|part| scope.spawn(move || {
            let mut makers = HashMap::new();
            let manager = manager().ok();
            part.iter().map(|s| (s.id.clone(), detail(manager.as_ref(), s, &mut makers))).collect::<Vec<_>>()
        })).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}
fn detail(manager: Option<&Handle>, s: &Service, makers: &mut HashMap<String, Option<String>>) -> Detail {
    let program = program(&s.path);
    // Any service can have a ServiceDll in its settings. It means something only to these programs of Windows.
    let host = ["svchost.exe", "lsass.exe"].iter().any(|h| program.eq_ignore_ascii_case(&system(h)));
    let file = host.then(|| service_dll(&s.id, s.per_user)).flatten().unwrap_or(program);
    let maker = makers.entry(file.to_lowercase()).or_insert_with(|| company(&file)).clone();
    let mut out = Detail { file, maker, ..Default::default() };
    let key = key(&s.id);
    let Some(service) = manager.and_then(|m| open(m, &s.id, SERVICE_QUERY_CONFIG).ok()) else {
        out.about = registry_about(&key);
        out.recovery = registry_recovery(&key);
        return out;
    };
    out.about = extra(&service, SERVICE_CONFIG_DESCRIPTION, |d: &SERVICE_DESCRIPTIONW| text(d.lpDescription)).or_else(|| registry_about(&key));
    out.triggers = extra(&service, SERVICE_CONFIG_TRIGGER_INFO, |t: &SERVICE_TRIGGER_INFO| t.cTriggers).unwrap_or(0);
    out.recovery = recovery(&service, &s.id).or_else(|| registry_recovery(&key));
    out
}
/// Services inside svchost.exe live in a DLL of their own. That file says who made them.
fn service_dll(id: &str, per_user: bool) -> Option<String> {
    // Usually under Parameters. Some have it directly under their own key.
    let read = |id: &str| registry_text(&HSTRING::from(format!("{}\\Parameters", key(id))), "ServiceDll").or_else(|| registry_text(&key(id), "ServiceDll"));
    read(id).or_else(|| template(id).filter(|_| per_user).and_then(read)).map(|file| plain(&file))
}
/// A file in the System32 folder.
pub fn system(name: &str) -> String { format!(r"{}\System32\{name}", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())) }
/// The same path without "..", "/" and the like, so that it says plainly which file it is. Opens nothing.
fn plain(path: &str) -> String {
    if path.is_empty() { return String::new(); }
    let whole = path.starts_with(['\\', '/']) || path.as_bytes().get(1) == Some(&b':');
    let path = if whole { path.to_string() } else { system(path) };
    std::path::absolute(&path).ok().and_then(|p| p.to_str().map(String::from)).unwrap_or(path)
}
/// The program in a command line such as `"C:\a b\c.exe" -k x`: the file that Windows would start.
pub fn program(command: &str) -> String {
    let command = command.trim();
    let mut command = command.strip_prefix(r"\??\").unwrap_or(command).to_string();
    if let Some(rest) = command.strip_prefix(r"\SystemRoot\") { command = format!(r"{}\{rest}", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())); }
    let quoted = command.strip_prefix('"').map(|rest| rest.split('"').next().unwrap_or("").to_string());
    // Without quotes every space may be the end of the name, and Windows takes the first that exists.
    let ends: Vec<&str> = match &quoted {
        Some(name) => vec![name],
        None => command.match_indices([' ', '\t']).map(|(at, _)| &command[..at]).chain([command.as_str()]).collect(),
    };
    // Looking for a file on another computer would use the network.
    if !(ends[0].starts_with(r"\\") || ends[0].starts_with("//")) {
        for name in &ends {
            let file = plain(name);
            if std::path::Path::new(&file).is_file() { return file; }
            let longer = format!("{file}.exe");
            if !file.rsplit('\\').next().unwrap_or("").contains('.') && std::path::Path::new(&longer).is_file() { return longer; }
        }
    }
    // Nothing is there. The likely name is good enough to say so.
    plain(ends.iter().find(|n| n.to_ascii_lowercase().ends_with(".exe")).unwrap_or(ends.last().unwrap_or(&"")))
}
/// Text inside a block of data, never past its end. The length comes from a file, so it is not trusted.
fn text_within(data: &[u16], at: *const u16, length: usize) -> Option<String> {
    let start = (at as usize).checked_sub(data.as_ptr() as usize)? / 2;
    let rest = data.get(start..)?;
    rest[..length.min(rest.len())].split(|&c| c == 0).next().map(String::from_utf16_lossy)
}
/// The company written in the file. This is a label, not proof: only a signature check would be proof.
fn company(file: &str) -> Option<String> {
    // Opening a file on another computer would use the network and send this person's sign-in there.
    if file.starts_with(['\\', '/']) { return None; }
    let name = HSTRING::from(file);
    let size = unsafe { GetFileVersionInfoSizeW(&name, None) };
    if size == 0 { return None; }
    let mut data = vec![0u64; size as usize / 8 + 1];
    unsafe { GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()? };
    let data = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u16>(), data.len() * 4) };
    let ask = |key: &str| {
        let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
        let found = unsafe { VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(key), &mut at, &mut length) }.as_bool();
        (found && length > 0 && !at.is_null()).then_some((at.cast::<u16>().cast_const(), length as usize))
    };
    let (at, length) = ask(r"\VarFileInfo\Translation")?;
    let start = (at as usize).checked_sub(data.as_ptr() as usize)? / 2;
    let &[language, page] = data.get(start..start + 2).filter(|_| length >= 4)? else { return None };
    let (at, length) = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\CompanyName"))?;
    text_within(data, at, length).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dll_named_outside_parameters_is_found() {
        // DoSvc of Windows 11 keeps it directly under its own key.
        if registry_text(&key("DoSvc"), "ServiceDll").is_none() { return; }
        assert!(service_dll("DoSvc", false).is_some_and(|f| f.to_lowercase().ends_with("dosvc.dll")));
    }
    /// The file whose signature stands for a service with this name and command.
    fn judged(id: &str, path: &str, per_user: bool) -> String {
        detail(None, &Service { id: id.into(), path: path.into(), per_user, ..Default::default() }, &mut HashMap::new()).file.to_lowercase()
    }
    #[test]
    fn a_dll_counts_only_for_the_hosts_of_windows_that_load_it() {
        let (host, lsass) = (system("svchost.exe"), system("lsass.exe"));
        assert!(judged("Dhcp", &format!("{host} -k LocalServiceNetworkRestricted -p"), false).ends_with(r"\dhcpcore.dll"));
        assert!(judged("KeyIso", &lsass, false).ends_with(r"\keyiso.dll"));
        for other in [r"C:\x\evil.exe", r"C:\x\svchost.exe", r"C:\Windows\System32\svchost.exe\..\evil.exe"] { assert!(judged("Dhcp", other, false).ends_with(if other.ends_with("svchost.exe") { r"c:\x\svchost.exe" } else { r"\evil.exe" }), "{other}"); }
    }
    #[test]
    fn only_real_copies_for_a_user_take_the_dll_of_their_template() {
        let host = format!("{} -k UnistackSvcGroup", system("svchost.exe"));
        assert!(judged("CDPUserSvc_1a2b3", &host, true).ends_with(r"\cdpusersvc.dll"));
        assert!(judged("CDPUserSvc_dead", &host, false).ends_with(r"\svchost.exe"));
    }
    #[test]
    fn the_program_is_the_one_that_windows_starts() {
        let dir = std::env::temp_dir().join(format!("services-program-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a b.exe")).unwrap();
        for f in ["a b.exe\\c.exe", "real.exe", "plain", "plain.exe", "first.exe", "first two.exe"] { std::fs::write(dir.join(f), "x").unwrap(); }
        let d = dir.to_str().unwrap();
        for (command, file) in [
            (format!(r"{d}\a b.exe\c.exe -k"), r"a b.exe\c.exe"), (format!(r"{d}\first two.exe /x"), "first.exe"), // Windows takes the first that exists
            (format!(r"{d}\plain"), "plain"), (format!(r#""{d}\plain" /x"#), "plain"), (format!(r"{d}\first two"), "first.exe"), (format!(r#""{d}\real""#), "real.exe"), (format!(r#""{d}\first two.exe" /x"#), "first two.exe"),
            (format!(r"{d}\real.exe\..\first.exe"), "first.exe"), (format!(r#""{d}\real.exe\..\first.exe""#), "first.exe"), (format!("{d}/real.exe\t/x"), "real.exe"),
        ] { assert_eq!(program(&command), format!(r"{d}\{file}"), "{command}"); }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(program("spoolsv.exe"), system("spoolsv.exe"), "without a folder it is looked for in System32");
    }
    #[test]
    fn programs_are_found_in_command_lines() {
        assert_eq!(program(r#""C:\a b\c.exe" -k x"#), r"C:\a b\c.exe");
        assert_eq!(program(r"C:\Program Files\x y\z.EXE /s"), r"C:\Program Files\x y\z.EXE");
        assert_eq!(program(r"\??\C:\d.exe"), r"C:\d.exe");
        assert_eq!(program(r"\SystemRoot\System32\e.exe"), format!(r"{}\System32\e.exe", std::env::var("SystemRoot").unwrap()));
        assert_eq!(program(""), "");
    }
    #[test]
    fn accepted_controls_are_read() {
        assert_eq!(accepts(SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PAUSE_CONTINUE), (true, true));
        assert_eq!(accepts(0), (false, false));
    }
    #[test]
    fn start_numbers_from_the_registry() {
        assert_eq!(start_from(2), Some(Start::Automatic));
        assert_eq!(start_from(3), Some(Start::Manual));
        assert_eq!(start_from(4), Some(Start::Disabled));
        assert_eq!(start_from(9), None);
    }
    #[test]
    fn recovery_is_read_from_the_registry_form() {
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let r = recovery_from(&words(&[86400, 0, 0, 3, 20, 1, 120000, 4, 300000, 0, 0])).unwrap();
        assert_eq!((r.reset, r.steps), (86400, vec![(Step::Restart, 120000), (Step::OwnRestart, 300000), (Step::Nothing, 0)]));
        assert!(recovery_from(&words(&[86400, 0, 0, 1, 20, 77, 5])).is_none(), "an unknown step must not look like nothing");
        assert!(recovery_from(&words(&[86400, 0, 0, 9, 20, 1, 5])).is_none(), "says 9 steps but holds 1");
        assert!(recovery_from(&[1, 2, 3]).is_none());
    }
    #[test]
    fn both_ways_to_read_recovery_agree() {
        let manager = manager().unwrap();
        let (mut read, mut programs, mut flags) = (0, 0, 0);
        // A per-user copy does not repeat in the registry what its template says. Those cannot be changed here anyway.
        for s in list().unwrap().into_iter().filter(|s| !s.per_user) {
            let Ok(service) = open(&manager, &s.id, SERVICE_QUERY_CONFIG) else { continue };
            let (Some(a), Some(b)) = (recovery(&service, &s.id), registry_recovery(&key(&s.id))) else { continue };
            assert_eq!(a, b, "{}", s.id);
            read += 1;
            programs += usize::from(!a.program.is_empty());
            flags += usize::from(a.on_errors);
        }
        assert!(read > 50 && programs > 0 && flags > 0, "{read} {programs} {flags}");
    }
    #[test]
    fn a_refused_service_is_described_from_the_registry() {
        // No handle stands for a refusal. This service exists on every Windows and has recovery steps.
        let d = detail(None, &Service { id: "RpcSs".into(), ..Default::default() }, &mut HashMap::new());
        assert!(d.about.is_some_and(|a| a.len() > 20 && !a.starts_with('@')));
        assert!(d.recovery.is_some_and(|r| !r.steps.is_empty()));
        let d = detail(None, &Service { id: "no such service".into(), ..Default::default() }, &mut HashMap::new());
        assert!(d.about.is_none() && d.recovery.is_none(), "unknown must not look like empty");
    }
    #[test]
    fn stored_descriptions_become_readable_text() {
        assert_eq!(readable("Plain; text"), Some("Plain; text".into()));
        assert_eq!(readable("@oem55.inf,%Svc.Description%;Manages databases; and more."), Some("Manages databases; and more.".into()));
        assert_eq!(readable("@no-such-file.dll,-1"), None);
    }
    #[test]
    fn company_names_end_inside_the_data() {
        let data: Vec<u16> = "Acme\0junk".encode_utf16().collect();
        assert_eq!(text_within(&data, data.as_ptr(), 4), Some("Acme".into()));
        assert_eq!(text_within(&data, data.as_ptr(), 5000), Some("Acme".into()));
        assert_eq!(text_within(&data, data.as_ptr().wrapping_add(900), 4), None);
    }
    #[test]
    fn per_user_services_use_their_template() {
        assert_eq!(template("PrintWorkflow_1862cf"), Some("PrintWorkflow"));
        assert_eq!(template("My_Service"), None);
    }
    #[test]
    fn every_listed_service_has_a_start_type_or_a_reason() {
        let all = list().unwrap();
        assert!(!all.is_empty());
        for s in all { assert!(s.start.is_some() || s.problem.is_some(), "{}", s.id); }
    }
}
