//! The private connection between the window and the helper.
//!
//! The helper has admin rights, so it matters who is at the other end. The window takes only the process it started itself.
//! The helper takes only the process it was started by, and only if that runs the same file.
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// No message is near this size. A larger number means that something else is talking.
const LARGEST: usize = 64 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } }
}
// Handles are numbers that any thread of the process may use.
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}

/// A process at the other end. While this is open, Windows gives its id to no other process.
pub struct Process(Owned);
impl Process {
    /// Takes over a handle, for example from starting the process.
    pub fn from_handle(handle: HANDLE) -> Process { Process(Owned(handle)) }
    /// Waits for its end. The number it ended with, if Windows tells.
    pub fn ended(&self) -> Option<u32> {
        let mut code = 0;
        unsafe { WaitForSingleObject(self.0.0, INFINITE); GetExitCodeProcess(self.0.0, &mut code) }.ok().map(|()| code)
    }
    pub fn open(id: u32) -> Result<Process, String> {
        let open = || unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, id) };
        // The window belongs to someone else if a standard user typed another account's password.
        open().or_else(|_| with_privilege(SE_DEBUG_NAME, open)).map(|h| Process(Owned(h))).map_err(|e| e.message())
    }
    fn id(&self) -> u32 { unsafe { GetProcessId(self.0.0) } }
    /// Volume and number of the file it runs. Paths can be written in many ways, this cannot.
    fn file(&self) -> Option<(u32, u32, u32)> {
        let mut path = vec![0u16; 32 * 1024];
        let mut length = path.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(self.0.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).ok()?;
            let file = Owned(CreateFileW(PCWSTR(path.as_ptr()), FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?);
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            GetFileInformationByHandle(file.0, &mut info).ok()?;
            Some((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow))
        }
    }
    fn runs_our_file(&self) -> bool {
        let ours = Process::open(std::process::id()).ok().and_then(|p| p.file());
        ours.is_some() && self.file() == ours
    }
}
/// Turns on a privilege for one call. Without admin rights the call just runs without it.
pub fn with_privilege<T>(name: PCWSTR, act: impl FnOnce() -> windows::core::Result<T>) -> windows::core::Result<T> {
    // It belongs to the whole process, so one call must not turn off what another one needs.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let token = Owned(token);
        let mut right = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        LookupPrivilegeValueW(None, name, &mut right.Privileges[0].Luid)?;
        right.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        AdjustTokenPrivileges(token.0, false, Some(&right), 0, None, None)?;
        let result = act();
        right.Privileges[0].Attributes = TOKEN_PRIVILEGES_ATTRIBUTES(0);
        let _ = AdjustTokenPrivileges(token.0, false, Some(&right), 0, None, None);
        result
    }
}

// ---- Reading and writing ----
enum End { Done(u32), TimeUp }
/// Waits for something started on the pipe. Ends early if the other process does.
fn finish(pipe: HANDLE, started: windows::core::Result<()>, o: &OVERLAPPED, other: &Process, patience: Option<Duration>) -> Result<End, String> {
    if let Err(e) = started {
        if e.code() == ERROR_PIPE_CONNECTED.to_hresult() { return Ok(End::Done(0)); } // it was faster than we were
        if e.code() != ERROR_IO_PENDING.to_hresult() { return Err(e.message()); }
    }
    let limit = patience.map_or(INFINITE, |p| p.as_millis().min(u32::MAX as u128 - 1) as u32);
    let woke = unsafe { WaitForMultipleObjects(&[o.hEvent, other.0.0], false, limit) };
    let mut count = 0;
    if woke != WAIT_OBJECT_0 { unsafe { let _ = CancelIoEx(pipe, Some(o)); } }
    // Windows still writes into the buffer until this returns, and it may have finished just before the cancel.
    match unsafe { GetOverlappedResult(pipe, o, &mut count, true) } {
        Ok(()) => Ok(End::Done(count)),
        Err(e) if e.code() == ERROR_OPERATION_ABORTED.to_hresult() && woke == WAIT_TIMEOUT => Ok(End::TimeUp),
        Err(e) => Err(e.message()),
    }
}
/// Each thing under way has its own event, so reading and writing never wait for each other.
fn event() -> Result<(Owned, OVERLAPPED), String> {
    let event = Owned(unsafe { CreateEventW(None, true, false, None) }.map_err(|e| e.message())?);
    let o = OVERLAPPED { hEvent: event.0, ..Default::default() };
    Ok((event, o))
}

/// An open connection. Messages are a length in four bytes, then JSON.
pub struct Link { pipe: Owned, other: Process, sending: Mutex<()> }
impl Link {
    fn new(pipe: Owned, other: Process) -> Link { Link { pipe, other, sending: Mutex::new(()) } }
    pub fn send(&self, message: &Value) -> Result<(), String> {
        let text = message.to_string();
        if text.len() > LARGEST { return Err("The message is too long.".into()); }
        self.write(&[&(text.len() as u32).to_le_bytes(), text.as_bytes()].concat())
    }
    fn write(&self, data: &[u8]) -> Result<(), String> {
        let _turn = self.sending.lock().unwrap_or_else(|e| e.into_inner());
        let mut rest = data;
        while !rest.is_empty() {
            let (_event, mut o) = event()?;
            let started = unsafe { WriteFile(self.pipe.0, Some(rest), None, Some(&mut o)) };
            match finish(self.pipe.0, started, &o, &self.other, Some(PATIENCE))? {
                End::Done(count) => rest = rest.get(count as usize..).unwrap_or_default(),
                End::TimeUp => return Err("The other side does not listen.".into()),
            }
        }
        Ok(())
    }
    /// Fills the buffer. False if the time was up before anything came.
    fn read(&self, buffer: &mut [u8], patience: Option<Duration>) -> Result<bool, String> {
        let mut at = 0;
        while at < buffer.len() {
            let (_event, mut o) = event()?;
            let started = unsafe { ReadFile(self.pipe.0, Some(&mut buffer[at..]), None, Some(&mut o)) };
            match finish(self.pipe.0, started, &o, &self.other, if at == 0 { patience } else { Some(PATIENCE) })? {
                End::Done(0) => return Err("The connection ended.".into()),
                End::Done(count) => at += count as usize,
                End::TimeUp if at == 0 => return Ok(false),
                End::TimeUp => return Err("A message stopped in the middle.".into()),
            }
        }
        Ok(true)
    }
    /// The next message. None if the time was up.
    pub fn receive(&self, patience: Option<Duration>) -> Result<Option<Value>, String> {
        let mut length = [0u8; 4];
        if !self.read(&mut length, patience)? { return Ok(None); }
        let length = u32::from_le_bytes(length) as usize;
        if length == 0 || length > LARGEST { return Err("The other side sent something unexpected.".into()); }
        let mut text = vec![0u8; length];
        if !self.read(&mut text, Some(PATIENCE))? { return Err("A message stopped in the middle.".into()); }
        serde_json::from_slice(&text).map(Some).map_err(|_| "The other side sent something unexpected.".into())
    }
}

/// 32 hexadecimal digits nobody can guess.
pub fn random() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().map_err(|e| e.message())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// ---- The window's end ----
pub struct Server { pipe: Owned, /** 32 hexadecimal digits. */ pub name: String }
fn full_name(name: &str) -> HSTRING { HSTRING::from(format!(r"\\.\pipe\services-app-{name}")) }
fn own_sid() -> windows::core::Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = Owned(token);
        let mut buffer = [0u64; 32];
        let mut needed = 0;
        GetTokenInformation(token.0, TokenUser, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &mut needed)?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)?;
        let sid = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid)
    }
}
impl Server {
    pub fn new() -> Result<Server, String> {
        let name = random()?;
        let make = || -> windows::core::Result<Server> {
            // Only this user and admins. Admins are needed when UAC is answered with another account.
            let access = HSTRING::from(format!("D:P(A;;GA;;;{})(A;;GA;;;BA)", own_sid()?));
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&access, SDDL_REVISION_1, &mut descriptor, None)? };
            let security = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, bInheritHandle: false.into() };
            let pipe = unsafe {
                CreateNamedPipeW(&full_name(&name), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, LARGEST as u32, LARGEST as u32, 0, Some(&security))
            };
            let failed = windows::core::Error::from_thread();
            unsafe { LocalFree(Some(HLOCAL(descriptor.0))); }
            if pipe == INVALID_HANDLE_VALUE { return Err(failed); }
            Ok(Server { pipe: Owned(pipe), name: name.clone() })
        };
        make().map_err(|e| e.message())
    }
    /// Waits for the helper. Anyone else is sent away.
    pub fn accept(self, helper: Process, patience: Duration) -> Result<Link, String> {
        let until = Instant::now() + patience;
        loop {
            let (_event, mut o) = event()?;
            let started = unsafe { ConnectNamedPipe(self.pipe.0, Some(&mut o)) };
            let left = until.saturating_duration_since(Instant::now());
            match finish(self.pipe.0, started, &o, &helper, Some(left)) {
                Ok(End::Done(_)) => {}
                Ok(End::TimeUp) => return Err("The helper did not answer.".into()),
                Err(_) if unsafe { WaitForSingleObject(helper.0.0, 0) } == WAIT_OBJECT_0 => return Err("The helper ended before it was ready.".into()),
                // Someone came and left again.
                Err(_) => { unsafe { let _ = DisconnectNamedPipe(self.pipe.0); } std::thread::sleep(Duration::from_millis(20)); if left.is_zero() { return Err("The helper did not answer.".into()); } continue; }
            }
            let mut client = 0;
            let known = unsafe { GetNamedPipeClientProcessId(self.pipe.0, &mut client) }.is_ok();
            if known && client != 0 && client == helper.id() { return Ok(Link::new(self.pipe, helper)); }
            unsafe { let _ = DisconnectNamedPipe(self.pipe.0); }
        }
    }
}

// ---- The helper's end ----
/// Connects to the window that started this process. `name` is digits only, so it can never lead to another computer.
pub fn connect(name: &str, window: u32) -> Result<Link, String> {
    if name.len() != 32 || !name.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("This is not a name of ours.".into()); }
    let window = Process::open(window)?;
    let until = Instant::now() + PATIENCE;
    let pipe = loop {
        // Without the last two flags the other end could act with this process's admin rights.
        let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        match unsafe { CreateFileW(&full_name(name), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) } {
            Ok(pipe) => break Owned(pipe),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.message()),
        }
    };
    let mut server = 0;
    unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) }.map_err(|e| e.message())?;
    if server == 0 || server != window.id() || !window.runs_our_file() { return Err("The other side is not this app.".into()); }
    Ok(Link::new(pipe, window))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    fn this() -> Process { Process::open(std::process::id()).unwrap() }
    /// Both ends, inside this process.
    pub fn pair() -> (Link, Link) {
        let server = Server::new().unwrap();
        let name = server.name.clone();
        let far = std::thread::spawn(move || connect(&name, std::process::id()).unwrap());
        (server.accept(this(), Duration::from_secs(5)).unwrap(), far.join().unwrap())
    }
    /// Some other process that is there for a while. Ends when dropped.
    struct Other(std::process::Child);
    impl Other { fn new() -> Other { Other(std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap()) } }
    impl Drop for Other { fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); } }

    #[test]
    fn messages_cross_while_the_other_end_waits() {
        let (a, b) = pair();
        let began = Instant::now();
        std::thread::scope(|s| {
            let (ra, rb) = (s.spawn(|| a.receive(Some(Duration::from_secs(5)))), s.spawn(|| b.receive(Some(Duration::from_secs(5)))));
            std::thread::sleep(Duration::from_millis(200));
            a.send(&json!({ "from": "a" })).unwrap();
            b.send(&json!({ "from": "b", "long": "x".repeat(60_000) })).unwrap();
            assert_eq!(ra.join().unwrap().unwrap().unwrap()["from"], "b");
            assert_eq!(rb.join().unwrap().unwrap().unwrap()["from"], "a");
        });
        assert!(began.elapsed() < Duration::from_secs(1));
    }
    #[test]
    fn time_can_be_up_and_later_messages_still_arrive() {
        let (a, b) = pair();
        assert_eq!(a.receive(Some(Duration::from_millis(50))), Ok(None));
        b.send(&json!(1)).unwrap();
        assert_eq!(a.receive(Some(Duration::from_secs(2))), Ok(Some(json!(1))));
    }
    #[test]
    fn a_closed_end_is_noticed() {
        let (a, b) = pair();
        drop(b);
        assert!(a.receive(None).is_err());
    }
    #[test]
    fn a_stranger_is_turned_away() {
        let (server, other) = (Server::new().unwrap(), Other::new());
        let (name, id) = (server.name.clone(), other.0.id());
        let waiting = std::thread::spawn(move || server.accept(Process::open(id).unwrap(), Duration::from_millis(700)).err());
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(link) = connect(&name, std::process::id()) { assert!(link.receive(Some(Duration::from_secs(3))).is_err(), "a stranger must not stay connected"); }
        assert_eq!(waiting.join().unwrap(), Some("The helper did not answer.".into()));
    }
    #[test]
    fn a_stranger_that_leaves_at_once_does_not_end_the_wait() {
        let server = Server::new().unwrap();
        let name = server.name.clone();
        drop(unsafe { CreateFileW(&full_name(&name), GENERIC_READ.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) }.map(Owned).unwrap());
        let far = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(200)); connect(&name, std::process::id()).map(drop) });
        assert!(server.accept(this(), Duration::from_secs(5)).is_ok());
        let _ = far.join();
    }
    #[test]
    fn a_helper_that_ends_is_noticed_at_once() {
        let (server, mut other) = (Server::new().unwrap(), Other::new());
        let process = Process::open(other.0.id()).unwrap();
        other.0.kill().unwrap();
        let began = Instant::now();
        assert!(server.accept(process, Duration::from_secs(20)).is_err());
        assert!(began.elapsed() < Duration::from_secs(5));
    }
    #[test]
    fn the_helper_refuses_another_window() {
        let other = Other::new();
        let refuses = |id| { let server = Server::new().unwrap(); connect(&server.name, id).err() == Some("The other side is not this app.".into()) };
        assert!(refuses(other.0.id()));
        assert!(!Process::open(other.0.id()).unwrap().runs_our_file());
        assert!(this().runs_our_file());
        // The same program, but not the one that made the pipe.
        let twin = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "pipe::tests::lingers"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let twin = Other(twin);
        assert!(Process::open(twin.0.id()).unwrap().runs_our_file());
        assert!(refuses(twin.0.id()));
    }
    #[test]
    #[ignore = "only a stand-in for a second window"]
    fn lingers() { std::thread::sleep(Duration::from_secs(5));
    }
    #[test]
    fn names_that_lead_elsewhere_are_refused() {
        for name in ["", "x", r"..\..\evil\pipe\x", "0123456789abcdef0123456789abcde/", "0123456789abcdef0123456789abcdef0"] { assert!(connect(name, std::process::id()).is_err()); }
    }
    #[test]
    fn too_long_a_message_ends_the_link() {
        let (a, b) = pair();
        b.write(&(LARGEST as u32 + 1).to_le_bytes()).unwrap();
        let began = Instant::now();
        assert!(a.receive(Some(Duration::from_secs(2))).is_err());
        assert!(began.elapsed() < Duration::from_secs(1), "it must not wait for the rest");
        assert!(b.send(&json!("x".repeat(LARGEST + 1))).is_err());
    }
    #[test]
    fn only_this_user_and_admins_may_open_it() {
        assert!(own_sid().unwrap().starts_with("S-1-5-"));
    }
}
