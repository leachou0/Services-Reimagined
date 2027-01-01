//! The only code that changes services. It runs in the helper, which has admin rights, and never in the window.
//! Every call opens the service with just the right it needs and closes it again.
use crate::reader::{self, Handle, Start};
use std::time::{Duration, Instant};
use windows::Win32::System::Services::*;
use windows::core::{BOOL, Error, HSTRING, PCWSTR};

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

#[derive(Clone, Debug)]
pub struct Status { pub state: &'static str, pub exit: u64 }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Startup { pub start: Start, pub delayed: bool }

/// What can be done with services. Tests use made-up ones. Every error is Windows' error number.
pub trait Control {
    fn status(&self, id: &str) -> Result<Status, u32>;
    fn startup(&self, id: &str) -> Result<Startup, u32>;
    /// Running services that need this one, also indirectly, in the order they must stop.
    fn users(&self, id: &str) -> Result<Vec<String>, u32>;
    fn start(&self, id: &str, args: &[String]) -> Result<(), u32>;
    fn stop(&self, id: &str) -> Result<(), u32>;
    fn pause(&self, id: &str) -> Result<(), u32>;
    fn resume(&self, id: &str) -> Result<(), u32>;
    fn set_startup(&self, id: &str, to: Startup) -> Result<(), u32>;
    fn rest(&self, ms: u64);
    /// Milliseconds since some fixed moment.
    fn elapsed(&self) -> u64;
}

pub struct Windows(Instant);
impl Windows {
    pub fn new() -> Self { Windows(Instant::now()) }
}
fn number(e: Error) -> u32 { (e.code().0 & 0xFFFF) as u32 }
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
    fn startup(&self, id: &str) -> Result<Startup, u32> {
        let mut entry = reader::Service::default();
        reader::config(&open(id, SERVICE_QUERY_CONFIG)?, &mut entry).map_err(number)?;
        Ok(Startup { start: entry.start.ok_or(INVALID)?, delayed: entry.delayed })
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
    fn set_startup(&self, id: &str, to: Startup) -> Result<(), u32> {
        let old = self.startup(id)?;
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
    fn rest(&self, ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
    fn elapsed(&self) -> u64 { self.0.elapsed().as_millis() as u64 }
}

/// Made-up services that note every call, for the tests here, in jobs.rs and in helper.rs.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub struct One { pub state: &'static str, pub exit: u64, pub startup: Startup, pub stop_ms: u64, pub start_ms: u64, pub stop_error: u32, pub pause_error: u32, pub start_error: u32, pub ends: Option<u64>, due: Option<(u64, &'static str)> }
    #[derive(Default)]
    pub struct Inside { pub all: HashMap<String, One>, pub users: HashMap<String, Vec<String>>, pub users_error: u32, pub calls: Vec<String>, clock: u64 }
    /// `pace` is how many real milliseconds a made-up second takes.
    #[derive(Default)]
    pub struct Fake { pub inside: Mutex<Inside>, pub pace: u64 }
    impl Fake {
        /// All of them running and Manual.
        pub fn new(ids: &[&str]) -> Fake {
            let one = || One { state: "Running", exit: 0, startup: Startup { start: Start::Manual, delayed: false }, stop_ms: 500, start_ms: 500, stop_error: 0, pause_error: 0, start_error: 0, ends: None, due: None };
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
        fn startup(&self, id: &str) -> Result<Startup, u32> { self.inside.lock().unwrap().all.get(id).map(|o| o.startup).ok_or(DOES_NOT_EXIST) }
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
        fn set_startup(&self, id: &str, to: Startup) -> Result<(), u32> { self.go(format!("set {id} {:?} {}", to.start, to.delayed), id, |_| 0, |o, _| o.startup = to) }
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
    fn a_driver_that_needs_the_service_is_noticed_before_anything_stops() {
        let row = |kind, name: &str| (kind, name.to_string());
        assert_eq!(user_names([row(SERVICE_WIN32_OWN_PROCESS, "a"), row(ENUM_SERVICE_TYPE(0xE0), "b_1")].into_iter()), Ok(vec!["a".into(), "b_1".into()]));
        for driver in [SERVICE_KERNEL_DRIVER, SERVICE_FILE_SYSTEM_DRIVER] { assert_eq!(user_names([row(SERVICE_WIN32_OWN_PROCESS, "a"), row(driver, "d")].into_iter()), Err(DRIVER_NEEDS_IT)); }
    }
}

/// Against real Windows, as admin, with the services that tools\dummy.ps1 installs. Run by that script.
#[cfg(test)]
mod real {
    use super::*;
    use crate::jobs::{Act, Answer, Command, run};
    use std::cell::Cell;

    /// Lets nothing through but the test services, before anything is opened.
    struct Only(Windows);
    fn ours(id: &str) -> &str { assert!(id.starts_with("SvcAppTest"), "not a test service: {id}"); id }
    impl Control for Only {
        fn status(&self, id: &str) -> Result<Status, u32> { self.0.status(ours(id)) }
        fn startup(&self, id: &str) -> Result<Startup, u32> { self.0.startup(ours(id)) }
        fn users(&self, id: &str) -> Result<Vec<String>, u32> { self.0.users(ours(id)) }
        fn start(&self, id: &str, args: &[String]) -> Result<(), u32> { self.0.start(ours(id), args) }
        fn stop(&self, id: &str) -> Result<(), u32> { self.0.stop(ours(id)) }
        fn pause(&self, id: &str) -> Result<(), u32> { self.0.pause(ours(id)) }
        fn resume(&self, id: &str) -> Result<(), u32> { self.0.resume(ours(id)) }
        fn set_startup(&self, id: &str, to: Startup) -> Result<(), u32> { self.0.set_startup(ours(id), to) }
        fn rest(&self, ms: u64) { self.0.rest(ms) }
        fn elapsed(&self) -> u64 { self.0.elapsed() }
    }
    fn only() -> Only { Only(Windows::new()) }
    fn go(id: &str, act: Act) -> Answer { run(&only(), &Command { id: id.into(), act, sure: false }, &|| {}) }
    fn state(id: &str) -> &'static str { only().status(id).unwrap().state }
    fn args(a: &[&str]) -> Act { Act::Start { args: a.iter().map(|a| a.to_string()).collect() } }
    const DONE: Answer = Answer::Done { old: None, exit: None };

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
        assert_eq!(go("SvcAppTestEnds", args(&[])), Answer::Done { old: None, exit: Some(0) });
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
        let mut now = only().startup(id).unwrap();
        assert_eq!(now, type_of(Start::Manual, false));
        for to in all {
            assert_eq!(go(id, Act::Startup { to, seen: now }), Answer::Done { old: Some(now), exit: None });
            let read = only().startup(id).unwrap();
            assert_eq!((read.start, read.delayed && read.start == Start::Automatic), (to.start, to.delayed));
            if to.start == Start::Disabled { assert_eq!(go(id, args(&[])), Answer::Failed { code: DISABLED as u64, at: id.into(), still_stopped: vec![] }); }
            now = to;
        }
        assert_eq!(go(id, Act::Startup { to: all[0], seen: all[1] }), Answer::ChangedMeanwhile(now));
        assert_eq!(only().status("SvcAppTestNone").unwrap_err(), DOES_NOT_EXIST);
    }
}
