//! Reads Windows services. Every handle is opened with query rights only, so nothing here can change one.
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Services::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start { Automatic, Manual, Disabled }

#[derive(Clone, Debug, Default)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub state: String,
    pub pid: u32,
    pub start: Option<Start>,
    pub delayed: bool,
    pub path: String,
    pub account: String,
    pub needs: Vec<String>,
    /// Why Windows could not describe this service.
    pub problem: Option<String>,
}
impl Service {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "state": self.state, "pid": self.pid, "start": self.start.map(|s| format!("{s:?}")), "delayed": self.delayed,
            "path": self.path, "account": self.account, "needs": self.needs, "problem": self.problem })
    }
}
#[derive(Clone, Debug, Default)]
pub struct Recovery {
    /// Seconds without a failure after which counting starts again.
    pub reset: u32,
    /// What to do, and after how many milliseconds.
    pub actions: Vec<(&'static str, u32)>,
}
#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub about: String,
    pub file: String,
    pub maker: Option<String>,
    pub triggers: u32,
    pub recovery: Option<Recovery>,
}
impl Detail {
    pub fn to_json(&self) -> Value {
        json!({ "about": self.about, "file": self.file, "maker": self.maker, "triggers": self.triggers,
            "recovery": self.recovery.as_ref().map(|r| json!({ "reset": r.reset, "actions": r.actions })) })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct State { pub id: String, pub state: String, pub pid: u32 }
impl State {
    pub fn to_json(&self) -> Value { json!({ "id": self.id, "state": self.state, "pid": self.pid }) }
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

/// Display name and state of every service, in one call. Cheap enough to repeat.
fn enumerate(manager: &Handle) -> Result<Vec<(String, State)>, String> {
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
            let state = match s.dwCurrentState {
                SERVICE_RUNNING => "Running", SERVICE_STOPPED => "Stopped", SERVICE_PAUSED => "Paused",
                SERVICE_START_PENDING => "Starting", SERVICE_STOP_PENDING => "Stopping",
                SERVICE_PAUSE_PENDING => "Pausing", SERVICE_CONTINUE_PENDING => "Resuming", _ => "Unknown",
            };
            out.push((text(row.lpDisplayName), State { id: text(row.lpServiceName), state: state.into(), pid: s.dwProcessId }));
        }
        if !more { return Ok(out); }
        if count == 0 { buffer.resize(buffer.len() + needed as usize / 8 + 1, 0); }
    }
}
fn start_from(number: u32) -> Option<Start> {
    match number { 2 => Some(Start::Automatic), 3 => Some(Start::Manual), 4 => Some(Start::Disabled), _ => None }
}
fn config(service: &Handle, entry: &mut Service) -> windows::core::Result<()> {
    let mut buffer = vec![0u64; 1024]; // 8 KB is the most Windows ever returns here
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &mut needed)? };
    let c = unsafe { &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>() };
    entry.start = start_from(c.dwStartType.0);
    entry.path = text(c.lpBinaryPathName);
    entry.account = text(c.lpServiceStartName);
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
/// Fills in what Windows refused to say. False if the registry does not know it either.
fn config_from_registry(entry: &mut Service) -> bool {
    let key = key(&entry.id);
    entry.start = registry_number(&key, "Start").and_then(start_from);
    entry.path = registry_text(&key, "ImagePath").unwrap_or_default();
    entry.account = registry_text(&key, "ObjectName").unwrap_or_default();
    entry.needs = registry_texts(&key, "DependOnService");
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
    Ok(enumerate(&manager)?.into_iter().map(|(name, s)| {
        let mut entry = Service { id: s.id, name, state: s.state, pid: s.pid, ..Default::default() };
        let read = open(&manager, &entry.id, SERVICE_QUERY_CONFIG).and_then(|service| config(&service, &mut entry));
        // A service that cannot be read stays in the list and says why.
        if let Err(e) = read && !config_from_registry(&mut entry) { entry.problem = Some(e.message()); }
        entry
    }).collect())
}
/// State and process only, for keeping the list current.
pub fn states() -> Result<Vec<State>, String> {
    Ok(enumerate(&manager()?)?.into_iter().map(|(_, s)| s).collect())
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
    let file = service_dll(&s.id).unwrap_or_else(|| program(&s.path));
    let maker = makers.entry(file.to_lowercase()).or_insert_with(|| company(&file)).clone();
    let mut out = Detail { file, maker, ..Default::default() };
    let Some(service) = manager.and_then(|m| open(m, &s.id, SERVICE_QUERY_CONFIG).ok()) else { return out };
    out.about = extra(&service, SERVICE_CONFIG_DESCRIPTION, |d: &SERVICE_DESCRIPTIONW| text(d.lpDescription)).unwrap_or_default();
    out.triggers = extra(&service, SERVICE_CONFIG_TRIGGER_INFO, |t: &SERVICE_TRIGGER_INFO| t.cTriggers).unwrap_or(0);
    out.recovery = extra(&service, SERVICE_CONFIG_FAILURE_ACTIONS, |f: &SERVICE_FAILURE_ACTIONSW| {
        let actions = if f.lpsaActions.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(f.lpsaActions, f.cActions as usize) } };
        let actions = actions.iter().map(|a| {
            let what = match a.Type { SC_ACTION_RESTART => "Restart the service", SC_ACTION_REBOOT => "Restart the computer", SC_ACTION_RUN_COMMAND => "Run a program", _ => "Do nothing" };
            (what, a.Delay)
        }).collect();
        Recovery { reset: f.dwResetPeriod, actions }
    });
    out
}
/// Services inside svchost.exe live in a DLL of their own. That file says who made them.
fn service_dll(id: &str) -> Option<String> {
    let read = |id: &str| registry_text(&HSTRING::from(format!("{}\\Parameters", key(id))), "ServiceDll");
    read(id).or_else(|| template(id).and_then(read))
}
/// The program in a command line such as `"C:\a b\c.exe" -k x`.
pub fn program(command: &str) -> String {
    let command = command.trim().trim_start_matches(r"\??\");
    if let Some(rest) = command.strip_prefix('"') { return rest.split('"').next().unwrap_or("").into(); }
    let end = command.to_ascii_lowercase().find(".exe").map_or(command.len(), |at| at + 4);
    let file = &command[..end];
    match file.strip_prefix(r"\SystemRoot\") {
        Some(rest) => format!(r"{}\{rest}", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())),
        None => file.into(),
    }
}
/// The company written in the file. This is a label, not proof: only a signature check would be proof.
fn company(file: &str) -> Option<String> {
    let name = HSTRING::from(file);
    let size = unsafe { GetFileVersionInfoSizeW(&name, None) };
    if size == 0 { return None; }
    let mut data = vec![0u64; size as usize / 8 + 1];
    unsafe { GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()? };
    let ask = |key: &str| {
        let (mut at, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        let found = unsafe { VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(key), &mut at, &mut len) }.as_bool();
        (found && len > 0).then_some((at.cast::<u16>(), len as usize))
    };
    let (language, _) = ask(r"\VarFileInfo\Translation")?;
    let (language, page) = unsafe { (*language, *language.add(1)) };
    let (at, len) = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\CompanyName"))?;
    let company = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(at, len) });
    let company = company.trim_matches(['\0', ' ']);
    (!company.is_empty()).then(|| company.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_are_found_in_command_lines() {
        assert_eq!(program(r#""C:\a b\c.exe" -k x"#), r"C:\a b\c.exe");
        assert_eq!(program(r"C:\Program Files\x y\z.EXE /s"), r"C:\Program Files\x y\z.EXE");
        assert_eq!(program(r"\??\C:\d.exe"), r"C:\d.exe");
        assert_eq!(program(r"\SystemRoot\System32\e.exe"), format!(r"{}\System32\e.exe", std::env::var("SystemRoot").unwrap()));
        assert_eq!(program(""), "");
    }
    #[test]
    fn start_numbers_from_the_registry() {
        assert_eq!(start_from(2), Some(Start::Automatic));
        assert_eq!(start_from(3), Some(Start::Manual));
        assert_eq!(start_from(4), Some(Start::Disabled));
        assert_eq!(start_from(9), None);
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
