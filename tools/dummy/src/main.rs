//! Harmless services for testing. One exe, installed under several names; the name decides what it does.
//! Opens no file and no network connection.
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
use windows::Win32::System::Services::*;
use windows::core::{PWSTR, w};

static HANDLE: AtomicIsize = AtomicIsize::new(0);
static STATE: AtomicU32 = AtomicU32::new(0);
/// Started with the parameter "block": does not return from the stop order for 40 seconds.
static BLOCK: AtomicU32 = AtomicU32::new(0);
static STOP: OnceLock<Mutex<Sender<()>>> = OnceLock::new();

fn say(state: SERVICE_STATUS_CURRENT_STATE, wait: Duration, exit: u32, own: u32) {
    STATE.store(state.0, SeqCst);
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING || state == SERVICE_PAUSED { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PAUSE_CONTINUE } else { 0 },
        dwWin32ExitCode: exit,
        dwServiceSpecificExitCode: own,
        dwCheckPoint: 0,
        dwWaitHint: wait.as_millis() as u32,
    };
    unsafe { let _ = SetServiceStatus(SERVICE_STATUS_HANDLE(HANDLE.load(SeqCst) as _), &status); }
}
unsafe extern "system" fn control(code: u32, _: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP => {
            if BLOCK.load(SeqCst) == 1 { std::thread::sleep(Duration::from_secs(40)); }
            if let Some(stop) = STOP.get() && let Ok(stop) = stop.lock() { let _ = stop.send(()); } }
        SERVICE_CONTROL_PAUSE => say(SERVICE_PAUSED, Duration::ZERO, 0, 0),
        SERVICE_CONTROL_CONTINUE => say(SERVICE_RUNNING, Duration::ZERO, 0, 0),
        SERVICE_CONTROL_INTERROGATE => {}
        _ => return ERROR_CALL_NOT_IMPLEMENTED.0,
    }
    NO_ERROR.0
}
unsafe extern "system" fn service(count: u32, args: *mut PWSTR) {
    let args: Vec<String> = (0..count as usize).map(|i| unsafe { (*args.add(i)).to_string().unwrap_or_default() }).collect();
    let (to, stop): (_, Receiver<()>) = channel();
    let _ = STOP.set(Mutex::new(to));
    let Ok(handle) = (unsafe { RegisterServiceCtrlHandlerExW(w!("SvcAppTest"), Some(control), None) }) else { return };
    HANDLE.store(handle.0 as isize, SeqCst);
    let name = args.first().map(String::as_str).unwrap_or_default();
    if name.eq_ignore_ascii_case("SvcAppTest") {
        say(SERVICE_START_PENDING, Duration::from_secs(5), 0, 0);
        std::thread::sleep(Duration::from_secs(3));
    }
    let block = args.get(1).is_some_and(|a| a == "block");
    BLOCK.store(block as u32, SeqCst);
    if name.eq_ignore_ascii_case("SvcAppTestEnds") {
        // Never says that it runs. A moment of that would be seen only sometimes.
        // 7: one of Windows' numbers. own: a number of its own, which Windows marks with 1066.
        let (exit, own) = match args.get(1).map(String::as_str) { Some("7") => (7, 0), Some("own") => (1066, 7), _ => (0, 0) };
        return say(SERVICE_STOPPED, Duration::ZERO, exit, own);
    }
    say(SERVICE_RUNNING, Duration::ZERO, 0, 0);
    if args.get(1).is_some_and(|a| a == "crash") {
        // Ends without telling Windows, which is what Windows calls a failure.
        std::thread::sleep(Duration::from_secs(2));
        std::process::exit(1);
    }
    let _ = stop.recv();
    if name.eq_ignore_ascii_case("SvcAppTestSlow") && !block {
        say(SERVICE_STOP_PENDING, Duration::from_secs(45), 0, 0);
        std::thread::sleep(Duration::from_secs(40));
    }
    say(SERVICE_STOPPED, Duration::ZERO, 0, 0);
}
fn main() {
    let mut name: Vec<u16> = "SvcAppTest\0".encode_utf16().collect();
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(service) }, SERVICE_TABLE_ENTRYW::default()];
    unsafe { let _ = StartServiceCtrlDispatcherW(table.as_ptr()); }
}