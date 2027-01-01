//! The window's side of the helper: starts it at the first change, passes commands on and brings answers back.
use crate::pipe::{Link, Process, Server};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, mpsc::{Receiver, Sender, channel}};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_CANCELLED, HLOCAL, HWND, LocalFree};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows::Win32::UI::Shell::{CommandLineToArgvW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Still working after 30 seconds. An answer follows.
    Slow,
    Answer(Value),
    /// The person said no to UAC. Nothing was done.
    Declined,
    /// The helper could not be started. Nothing was done.
    NoHelper(String),
    /// The helper is gone. The command may or may not have been carried out.
    Lost,
}
pub enum NoStart { Declined, Failed(String) }

/// Commands that wait for an answer, by number.
type Open = Arc<Mutex<HashMap<u64, Value>>>;
fn lock(open: &Open) -> MutexGuard<'_, HashMap<u64, Value>> { open.lock().unwrap_or_else(|e| e.into_inner()) }

#[derive(Clone)]
pub struct Client(Sender<Value>);
impl Client {
    /// `start` makes the connection. `tell` gets each command back with what became of it.
    pub fn new(start: impl Fn() -> Result<Link, NoStart> + Send + 'static, tell: impl Fn(&Value, Outcome) + Send + Sync + 'static) -> Client {
        let (to, commands) = channel();
        std::thread::spawn(move || work(commands, start, Arc::new(tell)));
        Client(to)
    }
    pub fn send(&self, command: Value) { let _ = self.0.send(command); }
}
fn work(commands: Receiver<Value>, start: impl Fn() -> Result<Link, NoStart>, tell: Arc<impl Fn(&Value, Outcome) + Send + Sync + 'static>) {
    let mut current: Option<(Arc<Link>, Open)> = None;
    let mut last = 0u64;
    while let Ok(first) = commands.recv() {
        // A connection that ended is only held by this thread.
        if current.as_ref().is_some_and(|(link, _)| Arc::strong_count(link) == 1) { current = None; }
        let mut waiting = vec![first];
        if current.is_none() {
            let started = start();
            waiting.extend(commands.try_iter()); // given while UAC was open
            match started {
                Ok(link) => {
                    let (link, open) = (Arc::new(link), Open::default());
                    current = Some((link.clone(), open.clone()));
                    let tell = tell.clone();
                    std::thread::spawn(move || listen(link, open, &*tell));
                }
                Err(why) => {
                    let outcome = match why { NoStart::Declined => Outcome::Declined, NoStart::Failed(e) => Outcome::NoHelper(e) };
                    for command in &waiting { tell(command, outcome.clone()); }
                    continue;
                }
            }
        }
        let Some((link, open)) = &current else { continue };
        for command in waiting {
            last += 1;
            let mut message = command.clone();
            message["n"] = json!(last);
            lock(open).insert(last, command);
            // If sending fails, the listening thread may have ended already, so this answers in its place.
            if link.send(&message).is_err() && let Some(command) = lock(open).remove(&last) { tell(&command, Outcome::Lost); }
        }
    }
}
/// Brings answers back until the helper is gone.
fn listen(link: Arc<Link>, open: Open, tell: &impl Fn(&Value, Outcome)) {
    while let Ok(message) = link.receive(None) {
        let Some(message) = message else { continue };
        let n = message["n"].as_u64().unwrap_or(0);
        if message["slow"] == true {
            let command = lock(&open).get(&n).cloned();
            if let Some(command) = command { tell(&command, Outcome::Slow); }
        } else {
            let command = lock(&open).remove(&n);
            if let Some(command) = command { tell(&command, Outcome::Answer(message["answer"].clone())); }
        }
    }
    // First let go of the connection, so that the next command starts a new helper.
    drop(link);
    let left: Vec<Value> = lock(&open).drain().map(|(_, c)| c).collect();
    for command in left { tell(&command, Outcome::Lost); }
}

/// Starts this same file as admin. Windows asks the person first.
pub fn start_helper(owner: isize) -> Result<Link, NoStart> {
    let server = Server::new().map_err(NoStart::Failed)?;
    let helper = elevate(owner, &format!("--helper {} {}", server.name, std::process::id()))?;
    server.accept(helper, Duration::from_secs(20)).map_err(NoStart::Failed)
}
/// Starts this same file as admin, with these parameters. Call it on a thread that does little else.
pub fn elevate(owner: isize, parameters: &str) -> Result<Process, NoStart> {
    let failed = |e: String| NoStart::Failed(e);
    let file = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    let (file, folder) = (HSTRING::from(file.as_os_str()), HSTRING::from(std::env::var_os("SystemRoot").unwrap_or_default().as_os_str()));
    let parameters = HSTRING::from(parameters);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(owner as _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        // Stays on for this thread, which does nothing else.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        if let Err(e) = ShellExecuteExW(&mut info) { return Err(if e.code() == ERROR_CANCELLED.to_hresult() { NoStart::Declined } else { failed(e.message()) }); }
    }
    if info.hProcess.is_invalid() { return Err(failed("Windows gave no access to it.".into())); }
    Ok(Process::from_handle(info.hProcess))
}

/// Splits start parameters the way Windows does.
pub fn split_args(text: &str) -> Vec<String> {
    if text.trim().is_empty() { return Vec::new(); }
    let mut count = 0;
    // The first word follows other rules, so a stand-in takes its place.
    let list = unsafe { CommandLineToArgvW(&HSTRING::from(format!("x {}", text.replace('\0', " "))), &mut count) };
    if list.is_null() { return Vec::new(); }
    let out = unsafe { std::slice::from_raw_parts(list, count as usize) }.iter().skip(1).map(|p| String::from_utf16_lossy(unsafe { p.as_wide() })).collect();
    unsafe { LocalFree(Some(HLOCAL(list.cast()))); }
    out
}
/// Windows' error number in plain words. `name` is the service's name as shown.
/// `starting`: the action was, or included, a start.
pub fn explain(code: u64, name: &str, starting: bool) -> String {
    if code & crate::control::OWN_NUMBER != 0 { return format!("{name} ended with its own error number {}.", code as u32); }
    if code == crate::control::DRIVER_NEEDS_IT as u64 { return format!("A running driver needs {name}, so this app does not stop it. Nothing was stopped."); }
    if code == crate::control::PER_USER as u64 { return format!("Windows makes {name} for each user, so it cannot be changed here."); }
    if code == crate::control::NOT_FOUND_ELSEWHERE as u64 { return "This account was not found, or its company network cannot be reached. Nothing was changed.".into(); }
    let windows_says = |code: u32| windows::core::Error::from_hresult(windows::Win32::Foundation::WIN32_ERROR(code).to_hresult()).message().trim().trim_end_matches('.').to_string();
    if code as u32 & 0xFFFF_0000 == crate::control::UNCHECKED { let code = code as u32 & 0xFFFF; return format!("The account could not be checked, so nothing was changed: {} (error {code}).", windows_says(code)); }
    match code {
        5 if starting => format!("Windows denied access to {name}. Its account may not be allowed to use its files, or Windows protects it."),
        5 => format!("Windows does not allow this for {name}, even for an admin. Some services are protected."),
        1051 => format!("Other running services need {name}. Try again."),
        1052 => format!("{name} does not accept this."),
        1053 => format!("{name} did not answer Windows in time."),
        1056 => format!("{name} is already running, so the parameters were not used."),
        1058 => format!("{name} is disabled, or a device it needs is missing."),
        1057 => "There is no such user account. Nothing was changed.".into(),
        1060 => format!("{name} no longer exists."),        1061 => format!("{name} is busy and cannot do this right now."),
        1062 => format!("{name} is not running."),
        1067 => format!("{name} ended unexpectedly."),
        1068 => format!("A service that {name} needs could not start."),
        1069 => format!("{name} could not sign in with its account. The password may have changed."),
        1072 => format!("{name} is about to be deleted. Close other programs that show services, or restart Windows."),
        1079 if starting => format!("{name} shares its process with other services, and they all must use the same account."),
        1079 => format!("{name} shares its process with other services, and they all must use the same account. Nothing was changed."),
        1311 => "The company network that knows this account cannot be reached, so the password could not be checked. Nothing was changed.".into(),
        1326 => "The account name or password is wrong. Nothing was changed.".into(),
        1327 => "Windows does not let this account sign in, for example because its password is empty. Nothing was changed.".into(),
        1330 => "The password of this account has expired. Nothing was changed.".into(),
        1331 => "This account is turned off. Nothing was changed.".into(),
        1385 => "A Windows policy forbids this account to log on as a service. Nothing was changed.".into(),
        1793 => "This account has expired. Nothing was changed.".into(),
        1907 => "This account must first change its password. Nothing was changed.".into(),
        1909 => "This account is locked after too many wrong passwords. Try again later. Nothing was changed.".into(),
        _ => format!("{name}: {}. (error {code})", windows_says(code as u32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_start_never_says_that_nothing_was_changed() {
        assert!(!explain(1079, "X", true).contains("Nothing was changed") && explain(1079, "X", true).contains("same account"));
        assert!(explain(1079, "X", false).contains("Nothing was changed"));
    }
    #[test]
    fn account_problems_are_told_apart() {
        let all = [1057, 1079, 1311, 1326, 1327, 1330, 1331, 1385, 1907, 1909, crate::control::PER_USER as u64, crate::control::NOT_FOUND_ELSEWHERE as u64, crate::control::UNCHECKED as u64 | 53];
        assert!(explain(crate::control::NOT_FOUND_ELSEWHERE as u64, "X", false).contains("network cannot be reached"));
        let texts: std::collections::HashSet<String> = all.iter().map(|&c| explain(c, "Print Spooler", false)).collect();
        for t in &texts { assert!(!t.starts_with(|c: char| c.is_ascii_digit()) && t.ends_with('.') && !t.contains("(error 1"), "{t}"); }
        assert!(texts.len() >= 10 && texts.iter().filter(|t| t.contains("password")).count() >= 4, "{texts:#?}");
    }
    use crate::pipe::tests::pair;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SOON: Duration = Duration::from_secs(5);
    fn act(id: &str) -> Value { json!({ "do": "pause", "id": id, "sure": false }) }

    #[test]
    fn declined_answers_every_waiting_command() {
        let (to, got) = channel();
        let (go, gate) = channel::<()>();
        let client = Client::new(move || { let _ = gate.recv(); Err(NoStart::Declined) }, move |c, o| { let _ = to.send((c["id"].clone(), o)); });
        for id in ["a", "b", "c"] { client.send(act(id)); }
        go.send(()).unwrap();
        for id in ["a", "b", "c"] { assert_eq!(got.recv_timeout(SOON).unwrap(), (json!(id), Outcome::Declined)); }
    }
    #[test]
    fn answers_find_their_command() {
        let (to, got) = channel();
        let (window, helper) = pair();
        let ends = Mutex::new(Some(window));
        let client = Client::new(move || Ok(ends.lock().unwrap().take().unwrap()), move |c, o| { let _ = to.send((c["id"].clone(), o)); });
        client.send(act("a")); client.send(act("b"));
        let (a, b) = (helper.receive(Some(SOON)).unwrap().unwrap(), helper.receive(Some(SOON)).unwrap().unwrap());
        assert_eq!((&a["id"], &b["id"]), (&json!("a"), &json!("b")));
        helper.send(&json!({ "n": b["n"], "answer": { "kind": "done" } })).unwrap();
        helper.send(&json!({ "n": a["n"], "slow": true })).unwrap();
        helper.send(&json!({ "n": a["n"], "answer": { "kind": "busy" } })).unwrap();
        assert_eq!(got.recv_timeout(SOON).unwrap(), (json!("b"), Outcome::Answer(json!({ "kind": "done" }))));
        assert_eq!(got.recv_timeout(SOON).unwrap(), (json!("a"), Outcome::Slow));
        assert_eq!(got.recv_timeout(SOON).unwrap(), (json!("a"), Outcome::Answer(json!({ "kind": "busy" }))));
    }
    #[test]
    fn a_lost_helper_answers_open_commands_and_the_next_one_starts_a_new_helper() {
        let (to, got) = channel();
        let (near, far): (Vec<_>, Vec<_>) = [pair(), pair()].into_iter().unzip();
        let (near, starts) = (Mutex::new(near), Arc::new(AtomicUsize::new(0)));
        let count = starts.clone();
        let client = Client::new(move || { count.fetch_add(1, Ordering::SeqCst); Ok(near.lock().unwrap().remove(0)) }, move |c, o| { let _ = to.send((c["id"].clone(), o)); });
        let mut far = far.into_iter();
        let first = far.next().unwrap();
        client.send(act("a"));
        first.receive(Some(SOON)).unwrap().unwrap();
        drop(first);
        assert_eq!(got.recv_timeout(SOON).unwrap(), (json!("a"), Outcome::Lost));
        client.send(act("b"));
        let second = far.next().unwrap();
        assert_eq!(second.receive(Some(SOON)).unwrap().unwrap()["id"], "b");
        assert_eq!(starts.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn parameters_are_split_like_windows_does() {
        assert_eq!(split_args(r#"-a "b c" \"d"#), ["-a", "b c", "\"d"]);
        assert!(split_args("").is_empty() && split_args("  ").is_empty());
        assert_eq!(split_args(" x"), ["x"]);
    }
    #[test]
    fn errors_are_explained_in_plain_words() {
        for code in [5, 1051, 1052, 1053, 1056, 1058, 1060, 1061, 1062, 1067, 1068, 1069, 1072] {
            let text = explain(code, "Print Spooler", false);
            assert!(text.contains("Print Spooler") && !text.contains(&code.to_string()), "{text}");
        }
        let other = explain(1450, "X", false);
        assert!(other.contains("1450") && other.len() > 25, "{other}");
        assert_eq!(explain(7 | crate::control::OWN_NUMBER, "X", true), "X ended with its own error number 7.");
        assert!(explain(5, "X", true).contains("account") && !explain(5, "X", false).contains("account"), "a start can fail because of the account");
        assert!(explain(crate::control::DRIVER_NEEDS_IT as u64, "X", false).contains("driver"));
    }
}
