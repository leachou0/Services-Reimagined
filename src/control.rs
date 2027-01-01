//! The only code that changes services. It runs in the helper, which has admin rights, and never in the window.
//! Every call opens the service with just the right it needs and closes it again.
use crate::accounts::{self, Grant};
use crate::jobs::Secret;
use crate::reader::{self, Handle, INTERACTIVE, Start};
use crate::setting::{Kind, Login, Recovery, Setting, Startup, Step, kind_of};
use std::time::{Duration, Instant};
use windows::Win32::Security::SE_SHUTDOWN_NAME;
use windows::Win32::System::Services::*;
use windows::core::{BOOL, Error, HSTRING, PCWSTR, PWSTR, w};

pub const INVALID: u32 = 87;
pub const ALREADY_RUNNING: u32 = 1056;
pub const DISABLED: u32 = 1058;
pub const DOES_NOT_EXIST: u32 = 1060;
pub const NOT_RUNNING: u32 = 1062;
/// The service got the order but did not reply within 30 seconds. It may still do it.
pub const NO_REPLY: u32 = 1053;
/// Added to an exit number that the service made up itself, so it is not mistaken for one of Windows' own.
pub const OWN_NUMBER: u64 = 1 << 32;
/// Our own, outside the numbers Windows uses: a running driver needs the service.
pub const DRIVER_NEEDS_IT: u32 = 0x2000_0001;
/// Our own: Windows makes this service for each user, so it cannot be changed here.
pub const PER_USER: u32 = 0x2000_0002;
/// Our own, added to Windows' number: the account or password could not be checked, so nothing was changed.
pub const UNCHECKED: u32 = 0x2001_0000;
pub const DOES_NOT_EXIST_ACCOUNT: u32 = 1057;
/// Our own: an account that is not of this PC was not found. Its network may only be out of reach.
pub const NOT_FOUND_ELSEWHERE: u32 = 0x2000_0003;

#[derive(Clone, Debug)]
pub struct Status { pub state: &'static str, pub exit: u64 }

/// What can be done with services. Tests use made-up ones. Every error is Windows' error number.
pub trait Control {
    fn status(&self, id: &str) -> Result<Status, u32>;
    fn per_user(&self, id: &str) -> Result<bool, u32>;
    /// `kind`: one of the names that `Setting::kind` gives.
    fn setting(&self, id: &str, kind: &str) -> Result<Setting, u32>;
    /// Running services that need this one, also indirectly, in the order they must stop.
    fn users(&self, id: &str) -> Result<Vec<String>, u32>;
    fn start(&self, id: &str, args: &[String]) -> Result<(), u32>;
    fn stop(&self, id: &str) -> Result<(), u32>;
    fn pause(&self, id: &str) -> Result<(), u32>;
    fn resume(&self, id: &str) -> Result<(), u32>;
    /// True if the account was given the right to log on as a service.
    fn set(&self, id: &str, to: &Setting, password: Option<&Secret>) -> Result<bool, u32>;
    fn rest(&self, ms: u64);
    /// Milliseconds since some fixed moment.
    fn elapsed(&self) -> u64;
}

pub struct Windows(Instant);
impl Windows {
    pub fn new() -> Self { Windows(Instant::now()) }
}
pub fn number(e: Error) -> u32 { (e.code().0 & 0xFFFF) as u32 }
fn status_of(service: &Handle) -> Result<SERVICE_STATUS_PROCESS, u32> {
    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0;
    let bytes = unsafe { std::slice::from_raw_parts_mut((&raw mut status).cast::<u8>(), size_of_val(&status)) };
    unsafe { QueryServiceStatusEx(service.0, SC_STATUS_PROCESS_INFO, Some(bytes), &mut needed) }.map_err(number)?;
    Ok(status)
}
/// Opens a service. Drivers are treated as if they did not exist.
fn open(id: &str, rights: u32) -> Result<Handle, u32> {
    let manager = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }.map(Handle).map_err(number)?;
    let service = unsafe { OpenServiceW(manager.0, &HSTRING::from(id), rights | SERVICE_QUERY_STATUS) }.map(Handle).map_err(number)?;
    // Per-user services carry more bits, so this asks for an overlap, not for equality.
    if status_of(&service)?.dwServiceType.0 & SERVICE_WIN32.0 == 0 { return Err(DOES_NOT_EXIST); }
    Ok(service)
}
fn control(id: &str, right: u32, code: u32) -> Result<(), u32> {
    let service = open(id, right)?;
    unsafe { ControlService(service.0, code, &mut SERVICE_STATUS::default()) }.map_err(number)
}
fn set_type(service: &Handle, start: Start) -> Result<(), u32> {
    let kind = match start { Start::Automatic => SERVICE_AUTO_START, Start::Manual => SERVICE_DEMAND_START, Start::Disabled => SERVICE_DISABLED };
    let none = PCWSTR::null();
    unsafe { ChangeServiceConfigW(service.0, ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE), kind, SERVICE_ERROR(SERVICE_NO_CHANGE), none, none, None, none, none, none, none) }.map_err(number)
}
fn read_startup(id: &str) -> Result<Startup, u32> {
    let mut entry = reader::Service::default();
    reader::config(&open(id, SERVICE_QUERY_CONFIG)?, &mut entry).map_err(number)?;
    Ok(Startup { start: entry.start.ok_or(INVALID)?, delayed: entry.delayed })
}
fn set_startup(id: &str, to: Startup) -> Result<(), u32> {
    let old = read_startup(id)?;
    let service = open(id, SERVICE_CHANGE_CONFIG)?;
    set_type(&service, to.start)?;
    // Windows keeps an old delayed flag through other types, so Automatic always sets it, also to false.
    if to.start == Start::Automatic {
        let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: BOOL::from(to.delayed) };
        if let Err(e) = unsafe { ChangeServiceConfig2W(service.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some((&raw const info).cast())) } {
            let _ = set_type(&service, old.start);
            return Err(number(e));
        }
    }
    Ok(())
}
fn read_login(id: &str) -> Result<Login, u32> {
    let mut entry = reader::Service::default();
    reader::config(&open(id, SERVICE_QUERY_CONFIG)?, &mut entry).map_err(number)?;
    Ok(Login { account: entry.account, desktop: entry.desktop })
}
/// The stored type, with or without windows on the desktop.
fn type_for(service: &Handle, desktop: bool) -> Result<u32, u32> { Ok(reader::stored_type(service).map_err(number)? & SERVICE_WIN32.0 | if desktop { INTERACTIVE } else { 0 }) }
/// The password is tried before anything is changed. If a step fails, the account loses the right it was given here.
fn set_login(id: &str, to: &Login, password: Option<&Secret>) -> Result<bool, u32> {
    let old = read_login(id)?;
    let service = open(id, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
    let kind = if old.desktop == to.desktop { SERVICE_NO_CHANGE } else { type_for(&service, to.desktop)? };
    let change = |account: &str, password: PCWSTR| {
        let none = PCWSTR::null();
        unsafe { ChangeServiceConfigW(service.0, ENUM_SERVICE_TYPE(kind), SERVICE_START_TYPE(SERVICE_NO_CHANGE), SERVICE_ERROR(SERVICE_NO_CHANGE), none, none, None, none, &HSTRING::from(account), password, none) }.map_err(number)
    };
    match kind_of(&to.account) {
        // Windows wants an empty password for these, and none at all for the next two.
        Kind::System => change("LocalSystem", w!("")).map(|()| false),
        Kind::BuiltIn => change(&to.account, w!("")).map(|()| false),
        Kind::Virtual => change(&to.account, PCWSTR::null()).map(|()| false),
        Kind::Managed => { let grant = Grant::new(&to.account)?; change(&accounts::full(&to.account), PCWSTR::null())?; Ok(grant.keep()) }
        Kind::Normal => {
            let password = &password.ok_or(INVALID)?.0;
            // The sign-in is the one a service does, so the account needs the right first.
            let grant = Grant::new(&to.account)?;
            accounts::check_password(&to.account, password)?;
            change(&accounts::full(&to.account), PCWSTR(HSTRING::from(password).as_ptr()))?;
            Ok(grant.keep())
        }
    }
}
fn read_recovery(id: &str) -> Result<Recovery, u32> { reader::recovery(&open(id, SERVICE_QUERY_CONFIG)?, id).ok_or(INVALID) }
/// What Windows is given: at least three steps, like its own app, by repeating the last.
fn full_steps(steps: &[(Step, u32)]) -> Vec<SC_ACTION> {
    let last = steps.last().copied();
    let more = last.into_iter().cycle().take(3usize.saturating_sub(steps.len()));
    steps.iter().copied().chain(more).map(|(step, ms)| SC_ACTION { Type: SC_ACTION_TYPE(step.number()), Delay: ms }).collect()
}
fn set_recovery(id: &str, to: &Recovery) -> Result<(), u32> {
    let old = read_recovery(id)?;
    // Windows asks for the right to start it if a step does that.
    let rights = if to.has(Step::Restart) || to.has(Step::OwnRestart) { SERVICE_START } else { 0 };
    let service = open(id, SERVICE_CHANGE_CONFIG | rights)?;
    let flag = |on: bool| {
        let info = SERVICE_FAILURE_ACTIONS_FLAG { fFailureActionsOnNonCrashFailures: BOOL::from(on) };
        unsafe { ChangeServiceConfig2W(service.0, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, Some((&raw const info).cast())) }.map_err(number)
    };
    // The flag goes first, because it is the easier one to put back.
    if to.on_errors != old.on_errors { flag(to.on_errors)?; }
    let (mut steps, program, message) = (full_steps(&to.steps), HSTRING::from(&to.program), HSTRING::from(&to.message));
    let count = steps.len() as u32;
    // With no steps this must still point somewhere. Otherwise Windows keeps the old ones.
    if steps.is_empty() { steps.push(SC_ACTION::default()); }
    let text = |changed: bool, text: &HSTRING| PWSTR(if changed { text.as_ptr().cast_mut() } else { std::ptr::null_mut() });
    let info = SERVICE_FAILURE_ACTIONSW { dwResetPeriod: to.reset, lpRebootMsg: text(to.message != old.message, &message), lpCommand: text(to.program != old.program, &program), cActions: count, lpsaActions: steps.as_mut_ptr() };
    let write = || unsafe { ChangeServiceConfig2W(service.0, SERVICE_CONFIG_FAILURE_ACTIONS, Some((&raw const info).cast())) };
    let written = if to.has(Step::Reboot) { crate::pipe::with_privilege(SE_SHUTDOWN_NAME, write) } else { write() };
    written.map_err(|e| { if to.on_errors != old.on_errors { let _ = flag(old.on_errors); } number(e) })
}
fn user_names(rows: impl Iterator<Item = (ENUM_SERVICE_TYPE, String)>) -> Result<Vec<String>, u32> {
    rows.map(|(kind, name)| if kind.0 & SERVICE_WIN32.0 == 0 { Err(DRIVER_NEEDS_IT) } else { Ok(name) }).collect()
}
impl Control for Windows {
    fn status(&self, id: &str) -> Result<Status, u32> {
        let s = status_of(&open(id, SERVICE_QUERY_STATUS)?)?;
        // 1066 means: the service has a number of its own.
        let exit = if s.dwWin32ExitCode == 1066 { s.dwServiceSpecificExitCode as u64 | OWN_NUMBER } else { s.dwWin32ExitCode as u64 };
        Ok(Status { state: reader::state_name(s.dwCurrentState), exit })
    }
    // 0x40 is the template, 0x80 the copy made for one user.
    fn per_user(&self, id: &str) -> Result<bool, u32> { Ok(status_of(&open(id, SERVICE_QUERY_STATUS)?)?.dwServiceType.0 & 0xC0 != 0) }
    fn setting(&self, id: &str, kind: &str) -> Result<Setting, u32> {
        match kind {
            "startup" => read_startup(id).map(Setting::Startup),
            "account" => read_login(id).map(Setting::Login),
            _ => read_recovery(id).map(Setting::Recovery),
        }
    }
    fn users(&self, id: &str) -> Result<Vec<String>, u32> {
        let service = open(id, SERVICE_ENUMERATE_DEPENDENTS)?;
        let mut buffer = vec![0u64; 8 * 1024]; // 64 KB, the most Windows accepts
        let (mut needed, mut count) = (0, 0);
        unsafe { EnumDependentServicesW(service.0, SERVICE_ACTIVE, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &mut needed, &mut count) }.map_err(number)?;
        let rows = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<ENUM_SERVICE_STATUSW>(), count as usize) };
        user_names(rows.iter().map(|r| (r.ServiceStatus.dwServiceType, String::from_utf16_lossy(unsafe { r.lpServiceName.as_wide() }))))
    }
    fn start(&self, id: &str, args: &[String]) -> Result<(), u32> {
        let service = open(id, SERVICE_START)?;
        // Windows puts the service's name in front by itself. Sent from here too, it would shift every parameter by one.
        let texts: Vec<HSTRING> = args.iter().map(HSTRING::from).collect();
        let pointers: Vec<PCWSTR> = texts.iter().map(|t| PCWSTR(t.as_ptr())).collect();
        unsafe { StartServiceW(service.0, (!pointers.is_empty()).then_some(&pointers[..])) }.map_err(number)
    }
    fn stop(&self, id: &str) -> Result<(), u32> { control(id, SERVICE_STOP, SERVICE_CONTROL_STOP) }
    fn pause(&self, id: &str) -> Result<(), u32> { control(id, SERVICE_PAUSE_CONTINUE, SERVICE_CONTROL_PAUSE) }
    fn resume(&self, id: &str) -> Result<(), u32> { control(id, SERVICE_PAUSE_CONTINUE, SERVICE_CONTROL_CONTINUE) }
    fn set(&self, id: &str, to: &Setting, password: Option<&Secret>) -> Result<bool, u32> {
        match to {
            Setting::Startup(s) => set_startup(id, *s).map(|()| false),
            Setting::Login(l) => set_login(id, l, password),
            Setting::Recovery(r) => set_recovery(id, r).map(|()| false),
        }
    }
    fn rest(&self, ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
    fn elapsed(&self) -> u64 { self.0.elapsed().as_millis() as u64 }
}

/// Made-up services that note every call, for the tests here, in jobs.rs and in helper.rs.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub struct One { pub state: &'static str, pub exit: u64, pub startup: Startup, pub login: Login, pub recovery: Recovery, pub per_user: bool, pub stop_ms: u64, pub start_ms: u64, pub stop_error: u32, pub pause_error: u32, pub start_error: u32, pub ends: Option<u64>, due: Option<(u64, &'static str)> }
    #[derive(Default)]
    pub struct Inside { pub all: HashMap<String, One>, pub users: HashMap<String, Vec<String>>, pub users_error: u32, pub calls: Vec<String>, clock: u64 }
    /// `pace` is how many real milliseconds a made-up second takes.
    #[derive(Default)]
    pub struct Fake { pub inside: Mutex<Inside>, pub pace: u64 }
    impl Fake {
        /// All of them running and Manual.
        pub fn new(ids: &[&str]) -> Fake {
            let one = || One { state: "Running", exit: 0, startup: Startup { start: Start::Manual, delayed: false }, login: Login { account: "LocalSystem".into(), desktop: false }, recovery: Recovery::default(), per_user: false, stop_ms: 500, start_ms: 500, stop_error: 0, pause_error: 0, start_error: 0, ends: None, due: None };
            Fake { inside: Mutex::new(Inside { all: ids.iter().map(|id| (id.to_string(), one())).collect(), ..Default::default() }), pace: 0 }
        }
        pub fn users(self, id: &str, users: &[&str]) -> Fake { self.inside.lock().unwrap().users.insert(id.into(), users.iter().map(|u| u.to_string()).collect()); self }
        pub fn with(self, id: &str, change: impl FnOnce(&mut One)) -> Fake { change(self.inside.lock().unwrap().all.get_mut(id).unwrap()); self }
        pub fn calls(&self) -> String { self.inside.lock().unwrap().calls.join(", ") }
        fn go(&self, call: String, id: &str, error: impl Fn(&One) -> u32, next: impl Fn(&mut One, u64)) -> Result<(), u32> {
            let mut i = self.inside.lock().unwrap();
            i.calls.push(call);
            let clock = i.clock;
            let one = i.all.get_mut(id).ok_or(DOES_NOT_EXIST)?;
            // 1053: no reply in time, but the service does it all the same.
            match error(one) { 0 => { next(one, clock); Ok(()) } 1053 => { next(one, clock); Err(1053) } e => Err(e) }
        }
    }
    impl Control for Fake {
        fn status(&self, id: &str) -> Result<Status, u32> {
            let mut i = self.inside.lock().unwrap();
            let clock = i.clock;
            let one = i.all.get_mut(id).ok_or(DOES_NOT_EXIST)?;
            if let Some((at, state)) = one.due && clock >= at { one.state = state; one.due = None; }
            Ok(Status { state: one.state, exit: one.exit })
        }
        fn per_user(&self, id: &str) -> Result<bool, u32> { self.inside.lock().unwrap().all.get(id).map(|o| o.per_user).ok_or(DOES_NOT_EXIST) }
        fn setting(&self, id: &str, kind: &str) -> Result<Setting, u32> {
            self.inside.lock().unwrap().all.get(id).map(|o| match kind { "startup" => Setting::Startup(o.startup), "account" => Setting::Login(o.login.clone()), _ => Setting::Recovery(o.recovery.clone()) }).ok_or(DOES_NOT_EXIST)
        }
        fn users(&self, id: &str) -> Result<Vec<String>, u32> {
            let i = self.inside.lock().unwrap();
            if i.users_error != 0 { return Err(i.users_error); }
            Ok(i.users.get(id).into_iter().flatten().filter(|u| i.all[*u].state != "Stopped").cloned().collect())
        }
        fn start(&self, id: &str, args: &[String]) -> Result<(), u32> {
            let call = std::iter::once(format!("start {id}")).chain(args.iter().cloned()).collect::<Vec<_>>().join(" ");
            self.go(call, id, |o| if o.start_error != 0 { o.start_error } else if o.state == "Running" { ALREADY_RUNNING } else { 0 }, |o, now| {
                o.state = "Starting";
                o.exit = o.ends.unwrap_or(0);
                o.due = Some((now + o.start_ms, if o.ends.is_some() { "Stopped" } else { "Running" }));
            })
        }
        fn stop(&self, id: &str) -> Result<(), u32> { self.go(format!("stop {id}"), id, |o| o.stop_error, |o, now| { o.state = "Stopping"; o.due = Some((now + o.stop_ms, "Stopped")); }) }
        fn pause(&self, id: &str) -> Result<(), u32> { self.go(format!("pause {id}"), id, |o| o.pause_error, |o, _| o.state = "Paused") }
        fn resume(&self, id: &str) -> Result<(), u32> { self.go(format!("resume {id}"), id, |o| o.pause_error, |o, _| o.state = "Running") }
        fn set(&self, id: &str, to: &Setting, _: Option<&Secret>) -> Result<bool, u32> {
            let call = match to { Setting::Startup(s) => format!("set {id} {:?} {}", s.start, s.delayed), Setting::Login(l) => format!("account {id} {} {}", l.account, l.desktop), Setting::Recovery(_) => format!("recovery {id}") };
            self.go(call, id, |_| 0, |o, _| match to { Setting::Startup(s) => o.startup = *s, Setting::Login(l) => o.login = l.clone(), Setting::Recovery(r) => o.recovery = r.clone() })?;
            Ok(matches!(to, Setting::Login(l) if kind_of(&l.account) == Kind::Normal))
        }
        fn rest(&self, ms: u64) {
            self.inside.lock().unwrap().clock += ms;
            std::thread::sleep(Duration::from_micros(ms * self.pace));
        }
        fn elapsed(&self) -> u64 { self.inside.lock().unwrap().clock }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_lists_of_steps_repeat_the_last() {
        let given = |steps: &[(Step, u32)]| full_steps(steps).iter().map(|a| (a.Type.0, a.Delay)).collect::<Vec<_>>();
        assert_eq!(given(&[(Step::Restart, 1500), (Step::Nothing, 0)]), [(1, 1500), (0, 0), (0, 0)]);
        assert_eq!(given(&[(Step::Program, 1); 4]).len(), 4);
        assert!(given(&[]).is_empty());
    }
    #[test]
    fn a_driver_that_needs_the_service_is_noticed_before_anything_stops() {
        let row = |kind, name: &str| (kind, name.to_string());
        assert_eq!(user_names([row(SERVICE_WIN32_OWN_PROCESS, "a"), row(ENUM_SERVICE_TYPE(0xE0), "b_1")].into_iter()), Ok(vec!["a".into(), "b_1".into()]));
        for driver in [SERVICE_KERNEL_DRIVER, SERVICE_FILE_SYSTEM_DRIVER] { assert_eq!(user_names([row(SERVICE_WIN32_OWN_PROCESS, "a"), row(driver, "d")].into_iter()), Err(DRIVER_NEEDS_IT)); }
    }
}

#[cfg(test)]
mod types {
    use super::*;
    /// Windows reports many services as 0x30 but refuses that as a type to store.
    #[test]
    fn only_types_that_windows_stores_are_written() {
        let mut seen = 0;
        for s in reader::states().unwrap() {
            let Ok(service) = open(&s.id, SERVICE_QUERY_CONFIG) else { continue };
            if status_of(&service).unwrap().dwServiceType.0 & 0xC0 != 0 { continue; }
            // Windows itself cannot read a few broken services. Those are refused before any change.
            if reader::config(&service, &mut reader::Service::default()).is_err() { continue; }
            let (with, without) = (type_for(&service, true).unwrap(), type_for(&service, false).unwrap());
            assert!(matches!(without, 0x10 | 0x20) && with == without | 0x100, "{}: {without:#x}, {with:#x}", s.id);
            seen += 1;
        }
        assert!(seen > 50);
    }
}

/// Run by the script after the tests: the right of the test user must not outlive that user.
#[cfg(test)]
mod after {
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn the_test_user_loses_its_right() {
        crate::accounts::take_right(r".\SvcAppTestAcct").unwrap();
        assert_eq!(crate::accounts::may_log_on(r".\SvcAppTestAcct"), Ok(false));
    }
}

/// Against real Windows, as admin, with the services that tools\dummy.ps1 installs. Run by that script.
#[cfg(test)]
mod real {
    use super::*;
    use crate::accounts::may_log_on;
    use crate::jobs::{Act, Answer, Command, run};
    use std::cell::Cell;

    /// Lets nothing through but the test services, before anything is opened.
    struct Only(Windows);
    fn ours(id: &str) -> &str { assert!(id.starts_with("SvcAppTest"), "not a test service: {id}"); id }
    impl Control for Only {
        fn status(&self, id: &str) -> Result<Status, u32> { self.0.status(ours(id)) }
        fn per_user(&self, id: &str) -> Result<bool, u32> { self.0.per_user(ours(id)) }
        fn setting(&self, id: &str, kind: &str) -> Result<Setting, u32> { self.0.setting(ours(id), kind) }
        fn users(&self, id: &str) -> Result<Vec<String>, u32> { self.0.users(ours(id)) }
        fn start(&self, id: &str, args: &[String]) -> Result<(), u32> { self.0.start(ours(id), args) }
        fn stop(&self, id: &str) -> Result<(), u32> { self.0.stop(ours(id)) }
        fn pause(&self, id: &str) -> Result<(), u32> { self.0.pause(ours(id)) }
        fn resume(&self, id: &str) -> Result<(), u32> { self.0.resume(ours(id)) }
        fn set(&self, id: &str, to: &Setting, password: Option<&Secret>) -> Result<bool, u32> { self.0.set(ours(id), to, password) }
        fn rest(&self, ms: u64) { self.0.rest(ms) }
        fn elapsed(&self) -> u64 { self.0.elapsed() }
    }
    fn only() -> Only { Only(Windows::new()) }
    fn go(id: &str, act: Act) -> Answer { run(&only(), &Command { id: id.into(), act, sure: false }, &|| {}) }
    fn state(id: &str) -> &'static str { only().status(id).unwrap().state }
    fn args(a: &[&str]) -> Act { Act::Start { args: a.iter().map(|a| a.to_string()).collect() } }
    const DONE: Answer = Answer::Done { old: None, exit: None, granted: false };

    const ID: &str = "SvcAppTest";
    const USER: &str = r".\SvcAppTestAcct";
    fn login(account: &str) -> Setting { Setting::Login(Login { account: account.into(), desktop: false }) }
    fn now(kind: &str) -> Setting { only().setting(ID, kind).unwrap() }
    fn change_of(id: &str, to: &Setting, password: Option<&str>) -> Answer {
        let act = Act::Change { to: to.clone(), seen: only().setting(id, to.kind()).unwrap(), password: password.map(|p| Secret(p.into())) };
        run(&only(), &Command { id: id.into(), act, sure: true }, &|| {})
    }
    fn change(to: &Setting, password: Option<&str>) -> Answer { change_of(ID, to, password) }
    fn pid() -> u32 { reader::states().unwrap().into_iter().find(|s| s.id == ID).unwrap().pid }
    /// Starts it, tells whose process it is, and stops it. By number, because names differ between languages.
    fn runs_as() -> String {
        assert_eq!(go(ID, args(&[])), DONE);
        let ask = format!("(Invoke-CimMethod (Get-CimInstance Win32_Process -Filter 'ProcessId={}') -MethodName GetOwnerSid).Sid", pid());
        let owner = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().unwrap().stdout;
        assert_eq!(go(ID, Act::Stop { also: vec![] }), DONE);
        String::from_utf8_lossy(&owner).trim().into()
    }
    /// Puts account and recovery back, also if a test fails.
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            let (steps, account) = (change(&Setting::Recovery(Recovery::default()), None), change(&login(r"NT AUTHORITY\LocalService"), None));
            if !matches!((&steps, &account), (Answer::Done { .. }, Answer::Done { .. })) { eprintln!("WARNING: {ID} was not put back: {steps:?}, {account:?}"); }
        }
    }
    fn failed(code: u32) -> Answer { Answer::Failed { code: code as u64, at: ID.into(), still_stopped: vec![] } }

    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn built_in_accounts() {
        let _back = Back;
        for (account, sid) in [("LocalSystem", "S-1-5-18"), (r"NT AUTHORITY\NetworkService", "S-1-5-20"), (r"NT AUTHORITY\LocalService", "S-1-5-19"), (r"NT SERVICE\SvcAppTest", "S-1-5-80-")] {
            let old = now("account");
            assert_eq!(change(&login(account), None), Answer::Done { old: Some(old), exit: None, granted: false }, "{account}");
            assert!(now("account").same(&login(account)));
            let owner = runs_as();
            assert!(owner == sid || (sid.ends_with('-') && owner.starts_with(sid)), "{account}: {owner}");
        }
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn a_user_account_and_its_password() {
        let _back = Back;
        let password = std::env::var("SVCAPPTEST_PASSWORD").unwrap();
        let old = now("account");
        assert_eq!(may_log_on(USER), Ok(false));
        assert_eq!(change(&login(USER), Some("wrong")), failed(1326));
        assert_eq!((now("account"), may_log_on(USER)), (old.clone(), Ok(false)), "nothing is left of a failed change");
        assert_eq!(change(&login(USER), None), Answer::NeedsPassword);
        assert_eq!(change(&login(r".\SvcAppTestNobody"), Some("x")), failed(DOES_NOT_EXIST_ACCOUNT));
        assert_eq!(now("account"), old);
        assert_eq!(change(&login("SvcAppTestAcct"), Some(&password)), Answer::Done { old: Some(old), exit: None, granted: true });
        assert!(now("account").same(&login(USER)), "{:?}", now("account"));
        assert!(runs_as().starts_with("S-1-5-21-"));
        assert_eq!(change(&login(USER), Some("wrong")), failed(1326));
        assert_eq!(may_log_on(USER), Ok(true), "a right from before stays");
        assert!(matches!(change(&login(USER), Some(&password)), Answer::Done { granted: false, .. }));
        assert!(runs_as().starts_with("S-1-5-21-"), "and the right password still works");
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn windows_on_the_desktop() {
        let _back = Back;
        let system = |desktop| Setting::Login(Login { account: "LocalSystem".into(), desktop });
        // One has a process of its own, the other is made for a shared one.
        for (id, plain) in [(ID, 0x10), ("SvcAppTestShared", 0x20)] {
            let bits = || reader::stored_type(&open(ours(id), SERVICE_QUERY_CONFIG).unwrap()).unwrap();
            assert_eq!(bits(), plain);
            for desktop in [true, false, true] {
                let answer = change_of(id, &system(desktop), None);
                assert!(matches!(answer, Answer::Done { .. }), "{id}: {answer:?}");
                assert_eq!((only().setting(id, "account").unwrap(), bits()), (system(desktop), if desktop { plain | 0x100 } else { plain }));
            }
            let answer = change_of(id, &login(r"NT AUTHORITY\LocalService"), None);
            assert!(matches!(answer, Answer::Done { .. }), "{id}: {answer:?}");
            assert_eq!(bits(), plain, "both at once");
        }
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn recovery_is_stored_exactly_and_removed_completely() {
        let _back = Back;
        // One step restarts the PC. The service must not run while that is set.
        assert_eq!(state(ID), "Stopped");
        let all = Recovery { reset: 90, steps: vec![(Step::Restart, 1500), (Step::Program, 1), (Step::Reboot, 60_000), (Step::Nothing, 0)], program: r#""C:\no such\a.exe" /x "y z""#.into(), message: "Hello İ".into(), on_errors: true };
        let first = Setting::Recovery(all.clone());
        assert!(matches!(change(&first, None), Answer::Done { .. }));
        assert_eq!(now("recovery"), first);
        // Only the time: everything else must stay as it is.
        let time = Setting::Recovery(Recovery { reset: u32::MAX, ..all });
        assert!(matches!(change(&time, None), Answer::Done { .. }));
        assert_eq!(now("recovery"), time);
        let none = Setting::Recovery(Recovery::default());
        assert_eq!(change(&none, None), Answer::Done { old: Some(time), exit: None, granted: false });
        let Setting::Recovery(r) = now("recovery") else { panic!() };
        assert!(r.steps.iter().all(|(step, _)| *step == Step::Nothing) && r.program.is_empty() && r.message.is_empty() && !r.on_errors, "{r:?}");
        assert_eq!(state(ID), "Stopped", "it never ran");
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn windows_restarts_it_after_a_crash() {
        let _back = Back;
        assert!(matches!(change(&Setting::Recovery(Recovery { reset: 60, steps: vec![(Step::Restart, 1000)], ..Default::default() }), None), Answer::Done { .. }));
        // It must not fail while a step could restart the PC.
        let Setting::Recovery(r) = now("recovery") else { panic!() };
        assert!(!r.has(Step::Reboot));
        assert_eq!(go(ID, args(&["crash"])), DONE);
        let first = pid();
        for _ in 0..80 { if state(ID) == "Running" && pid() != first { break; } only().rest(250); }
        assert!(state(ID) == "Running" && pid() != first && first != 0, "{first} then {}", pid());
        assert_eq!(go(ID, Act::Stop { also: vec![] }), DONE);
    }
    #[test]
    fn other_services_are_refused() { assert!(std::panic::catch_unwind(|| only().stop("Spooler")).is_err()); }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn start_pause_resume_restart_stop() {
        assert_eq!(go("SvcAppTestUser", args(&[])), DONE);
        assert_eq!((state("SvcAppTest"), state("SvcAppTestUser")), ("Running", "Running"), "what it needs was started too");
        assert_eq!(go("SvcAppTest", Act::Pause), DONE);
        assert_eq!(state("SvcAppTest"), "Paused");
        assert_eq!(go("SvcAppTest", Act::Resume), DONE);
        assert_eq!(go("SvcAppTest", Act::Stop { also: vec![] }), Answer::AlsoStops(vec!["SvcAppTestUser".into()]));
        assert_eq!(state("SvcAppTestUser"), "Running", "nothing stopped before it was seen");
        assert_eq!(go("SvcAppTest", Act::Restart { also: vec!["svcapptestuser".into()] }), DONE);
        assert_eq!((state("SvcAppTest"), state("SvcAppTestUser")), ("Running", "Running"));
        assert_eq!(go("SvcAppTest", Act::Stop { also: vec!["SvcAppTestUser".into()] }), DONE);
        assert_eq!((state("SvcAppTest"), state("SvcAppTestUser")), ("Stopped", "Stopped"));
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn a_slow_stop_is_said_once_and_waited_for() {
        assert_eq!(go("SvcAppTestSlow", args(&[])), DONE);
        let said = Cell::new(0);
        let began = Instant::now();
        assert_eq!(run(&only(), &Command { id: "SvcAppTestSlow".into(), act: Act::Stop { also: vec![] }, sure: false }, &|| said.set(said.get() + 1)), DONE);
        assert_eq!((said.get(), state("SvcAppTestSlow")), (1, "Stopped"));
        assert!((38..50).contains(&began.elapsed().as_secs()));
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn a_service_that_does_not_reply_is_still_restarted() {
        // First make sure that it really gives no reply, so that the rest tests what it says.
        assert_eq!(go("SvcAppTestSlow", args(&["block"])), DONE);
        assert_eq!(only().stop("SvcAppTestSlow"), Err(NO_REPLY));
        for _ in 0..100 { if state("SvcAppTestSlow") != "Stopped" { only().rest(250); } }
        assert_eq!(state("SvcAppTestSlow"), "Stopped");
        assert_eq!(go("SvcAppTestSlow", args(&["block"])), DONE);
        assert_eq!(go("SvcAppTestSlow", Act::Restart { also: vec![] }), DONE);
        assert_eq!(state("SvcAppTestSlow"), "Running");
        // Started again without the parameter, so this one takes the other slow way.
        assert_eq!(go("SvcAppTestSlow", Act::Stop { also: vec![] }), DONE);
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn endings() {
        assert_eq!(go("SvcAppTestEnds", args(&[])), Answer::Done { old: None, exit: Some(0), granted: false });
        let failed = |code| Answer::Failed { code, at: "SvcAppTestEnds".into(), still_stopped: vec![] };
        assert_eq!(go("SvcAppTestEnds", args(&["7"])), failed(7));
        assert_eq!(go("SvcAppTestEnds", args(&["own"])), failed(7 | OWN_NUMBER));
    }
    #[test]
    #[ignore = "needs tools\\dummy.ps1"]
    fn each_startup_type_and_back() {
        let id = "SvcAppTest";
        let type_of = |start, delayed| Startup { start, delayed };
        let all = [type_of(Start::Automatic, true), type_of(Start::Disabled, false), type_of(Start::Automatic, false), type_of(Start::Manual, false)];
        let read = || match only().setting(id, "startup").unwrap() { Setting::Startup(s) => s, other => panic!("{other:?}") };
        let change = |to, seen| Act::Change { to: Setting::Startup(to), seen: Setting::Startup(seen), password: None };
        let mut now = read();
        assert_eq!(now, type_of(Start::Manual, false));
        for to in all {
            assert_eq!(go(id, change(to, now)), Answer::Done { old: Some(Setting::Startup(now)), exit: None, granted: false });
            let read = read();
            assert_eq!((read.start, read.delayed && read.start == Start::Automatic), (to.start, to.delayed));
            if to.start == Start::Disabled { assert_eq!(go(id, args(&[])), Answer::Failed { code: DISABLED as u64, at: id.into(), still_stopped: vec![] }); }
            now = to;
        }
        assert_eq!(go(id, change(all[0], all[1])), Answer::ChangedMeanwhile(Setting::Startup(now)));
        assert_eq!(only().status("SvcAppTestNone").unwrap_err(), DOES_NOT_EXIST);
    }
}
