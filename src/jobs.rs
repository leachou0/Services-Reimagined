//! What each action means: the order of things, the waiting, and every check. Knows nothing about Windows itself.
use crate::control::{self, Control};
use crate::guard;
use crate::reader::Start;
use crate::setting::{Kind, Setting, Startup, Step, kind_of};
use serde_json::{Value, json};
use std::cell::Cell;

const LOOK_EVERY: u64 = 250;
const SLOW_AFTER: u64 = 30_000;
const GIVE_UP_AFTER: u64 = 300_000;

/// A password. It cannot be printed, not even by mistake.
pub struct Secret(pub String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("Secret") }
}
#[derive(Debug)]
pub enum Act {
    Start { args: Vec<String> },
    /// `also`: the other services the person has seen would stop too.
    Stop { also: Vec<String> },
    Pause,
    Resume,
    Restart { also: Vec<String> },
    /// `seen`: what the person saw before changing it.
    Change { to: Setting, seen: Setting, password: Option<Secret> },
}
#[derive(Debug)]
pub struct Command { pub id: String, pub act: Act, /** The person has read what this can do. */ pub sure: bool }

#[derive(Debug, PartialEq)]
pub enum Answer {
    /// `exit`: it started, and ended again by itself.
    /// `granted`: the account was given the right to log on as a service.
    Done { old: Option<Setting>, exit: Option<u64>, granted: bool },
    /// More would stop than the person saw. Nothing was done.
    AlsoStops(Vec<String>),
    /// Another program changed the same setting. Nothing was done.
    ChangedMeanwhile(Setting),
    /// The account has a password and none was sent. Nothing was done.
    NeedsPassword,
    /// On the short list and not confirmed. Nothing was done.
    NeedsSure,
    /// `at` is the service that failed.
    Failed { code: u64, at: String, still_stopped: Vec<String> },
    TookTooLong { at: String, still_stopped: Vec<String> },
}
impl Answer {
    pub fn to_json(&self) -> Value {
        match self {
            Answer::Done { old, exit, granted } => json!({ "kind": "done", "old": old.as_ref().map(Setting::to_json), "exit": exit, "granted": granted }),
            Answer::AlsoStops(users) => json!({ "kind": "also", "users": users }),
            Answer::ChangedMeanwhile(now) => json!({ "kind": "changed", "now": now.to_json() }),
            Answer::NeedsPassword => json!({ "kind": "password" }),
            Answer::NeedsSure => json!({ "kind": "sure" }),
            Answer::Failed { code, at, still_stopped } => json!({ "kind": "failed", "code": code, "at": at, "stopped": still_stopped }),
            Answer::TookTooLong { at, still_stopped } => json!({ "kind": "late", "at": at, "stopped": still_stopped }),
        }
    }
}

// ---- Reading a command ----
fn good_id(id: &str) -> bool { !id.is_empty() && id.chars().count() <= 256 && !id.contains(['/', '\\', '\0']) }
fn texts(v: &Value, most: usize, good: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let list = v.as_array().filter(|l| l.len() <= most)?;
    list.iter().map(|t| t.as_str().filter(|t| good(t)).map(str::to_string)).collect()
}
/// `Some(None)`: no password was sent. None: it may not be there, or is not one.
fn password(v: &Value, to: &Setting) -> Option<Option<Secret>> {
    if v.is_null() { return Some(None); }
    let Setting::Login(login) = to else { return None };
    if kind_of(&login.account) != Kind::Normal { return None; }
    v.as_str().filter(|p| !p.contains('\0') && p.chars().count() <= 512).map(|p| Some(Secret(p.into())))
}
/// None for anything unexpected.
pub fn parse(v: &Value) -> Option<Command> {
    let id = v["id"].as_str().filter(|id| good_id(id))?.to_string();
    let sure = v["sure"].as_bool()?;
    let also = || texts(&v["also"], 1000, good_id);
    let act = match v["do"].as_str()? {
        "start" => Act::Start { args: texts(&v["args"], 64, |a| !a.contains('\0')).filter(|a| a.iter().map(|a| a.chars().count()).sum::<usize>() <= 8000)? },
        "stop" => Act::Stop { also: also()? },
        "pause" => Act::Pause,
        "resume" => Act::Resume,
        "restart" => Act::Restart { also: also()? },
        kind => {
            let to = Setting::parse(kind, &v["to"]).filter(Setting::allowed)?;
            Act::Change { seen: Setting::parse(kind, &v["seen"])?, password: password(&v["password"], &to)?, to }
        }
    };
    Some(Command { id, act, sure })
}

// ---- Doing it ----
/// Why one service did not get where it should.
enum Trouble { Code(u64), Late }
impl From<u32> for Trouble {
    fn from(code: u32) -> Self { Trouble::Code(code as u64) }
}
fn answer(trouble: Trouble, at: &str, still_stopped: Vec<String>) -> Answer {
    match trouble {
        Trouble::Code(code) => Answer::Failed { code, at: at.into(), still_stopped },
        Trouble::Late => Answer::TookTooLong { at: at.into(), still_stopped },
    }
}
struct Job<'a, C: Control> { c: &'a C, began: u64, said: Cell<bool>, slow: &'a dyn Fn() }
impl<C: Control> Job<'_, C> {
    /// Waits until `there` has an answer for the service's state.
    fn wait<T>(&self, id: &str, there: impl Fn(&control::Status) -> Option<Result<T, Trouble>>) -> Result<T, Trouble> {
        let from = self.c.elapsed();
        loop {
            if let Some(end) = there(&self.c.status(id)?) { return end; }
            let now = self.c.elapsed();
            if now - from >= GIVE_UP_AFTER { return Err(Trouble::Late); }
            if now - self.began >= SLOW_AFTER && !self.said.replace(true) { (self.slow)(); }
            self.c.rest(LOOK_EVERY);
        }
    }
    fn stop(&self, id: &str) -> Result<(), Trouble> {
        match self.c.status(id)?.state {
            "Stopped" => return Ok(()),
            "Stopping" => {}
            _ => match self.c.stop(id) { Ok(()) | Err(control::NOT_RUNNING | control::NO_REPLY) => {} Err(e) => return Err(e.into()) },
        }
        self.wait(id, |s| (s.state == "Stopped").then_some(Ok(())))
    }
    /// Gives the exit number if the service ended again by itself.
    fn start(&self, id: &str, args: &[String]) -> Result<Option<u64>, Trouble> {
        match self.c.start(id, args) { Ok(()) => {} Err(control::ALREADY_RUNNING) if args.is_empty() => {} Err(e) => return Err(e.into()) }
        self.wait(id, |s| match s.state {
            "Running" | "Paused" => Some(Ok(None)),
            "Stopped" if s.exit == 0 => Some(Ok(Some(0))),
            "Stopped" => Some(Err(Trouble::Code(s.exit))),
            _ => None,
        })
    }
    /// Starts services one after the other. One that fails or is slow does not keep the rest from starting.
    fn start_all<'i>(&self, ids: impl Iterator<Item = &'i String>) -> (Option<(Trouble, String)>, Vec<String>) {
        let (mut first, mut stopped, mut late) = (None, Vec::new(), false);
        for id in ids {
            let result = if late { self.c.start(id, &[]).map_err(Trouble::from) } else { self.start(id, &[]).map(drop) };
            if let Err(trouble) = result {
                match trouble { Trouble::Late => late = true, Trouble::Code(c) if c == control::ALREADY_RUNNING as u64 => continue, _ => stopped.push(id.clone()) }
                if first.is_none() { first = Some((trouble, id.clone())); }
            }
        }
        (first, stopped)
    }
    /// Stops the users, then the service. If one refuses, those already stopped are started again.
    fn stop_with(&self, id: &str, users: &[String]) -> Result<(), Answer> {
        let order: Vec<&String> = users.iter().collect();
        for (i, one) in order.iter().map(|u| u.as_str()).chain([id]).enumerate() {
            let Err(trouble) = self.stop(one) else { continue };
            let before = order[..i.min(order.len())].iter().rev().copied();
            // A service still stopping after 5 minutes may hold up everything that needs it, so nothing more is tried.
            let stopped = match trouble { Trouble::Late => before.cloned().collect(), Trouble::Code(_) => self.start_all(before).1 };
            return Err(answer(trouble, one, stopped));
        }
        Ok(())
    }
    fn run(&self, command: &Command) -> Result<Answer, Answer> {
        let id = command.id.as_str();
        let here = |t: Trouble| answer(t, id, Vec::new());
        let fail = |code: u32| here(code.into());
        let done = Answer::Done { old: None, exit: None, granted: false };
        match &command.act {
            Act::Start { args } => Ok(Answer::Done { old: None, exit: self.start(id, args).map_err(here)?, granted: false }),
            Act::Pause | Act::Resume => {
                let (wanted, sent) = if matches!(command.act, Act::Pause) { ("Paused", self.c.pause(id)) } else { ("Running", self.c.resume(id)) };
                if let Err(code) = sent && code != control::NO_REPLY { return Err(fail(code)); }
                self.wait(id, |s| if s.state == wanted { Some(Ok(())) } else if s.state == "Stopped" { Some(Err(Trouble::Code(control::NOT_RUNNING as u64))) } else { None }).map_err(here)?;
                Ok(done)
            }
            Act::Stop { also } | Act::Restart { also } => {
                let restart = matches!(command.act, Act::Restart { .. });
                if restart && matches!(self.c.setting(id, "startup").map_err(fail)?, Setting::Startup(Startup { start: Start::Disabled, .. })) { return Err(fail(control::DISABLED)); }
                let users = self.c.users(id).map_err(fail)?;
                if users.iter().any(|u| !also.iter().any(|a| a.to_lowercase() == u.to_lowercase())) { return Err(Answer::AlsoStops(users)); }
                if !command.sure && users.iter().map(String::as_str).chain([id]).any(|i| guard::consequence(i).is_some()) { return Err(Answer::NeedsSure); }
                self.stop_with(id, &users)?;
                if !restart { return Ok(done); }
                let everyone = || std::iter::once(id.to_string()).chain(users.iter().rev().cloned());
                let exit = match self.start(id, &[]) {
                    Ok(exit) => exit,
                    Err(Trouble::Late) => {
                        let (_, stopped) = self.start_all(users.iter().rev());
                        return Err(answer(Trouble::Late, id, stopped));
                    }
                    Err(code) => return Err(answer(code, id, everyone().collect())),
                };
                match self.start_all(users.iter().rev()) {
                    (Some((trouble, at)), stopped) => Err(answer(trouble, &at, stopped)),
                    _ => Ok(Answer::Done { old: None, exit, granted: false }),
                }
            }
            Act::Change { to, seen, password } => {
                if self.c.per_user(id).map_err(fail)? { return Err(fail(control::PER_USER)); }
                let old = self.c.setting(id, to.kind()).map_err(fail)?;
                if !old.same(seen) { return Err(Answer::ChangedMeanwhile(old)); }
                if password.is_none() && matches!(to, Setting::Login(l) if kind_of(&l.account) == Kind::Normal) { return Err(Answer::NeedsPassword); }
                if !command.sure && risky(id, to) { return Err(Answer::NeedsSure); }
                let granted = self.c.set(id, to, password.as_ref()).map_err(fail)?;
                Ok(Answer::Done { old: Some(old), exit: None, granted })
            }
        }
    }
}
/// Whether the person must have read what this can do.
fn risky(id: &str, to: &Setting) -> bool {
    match to {
        Setting::Startup(s) => s.start == Start::Disabled && guard::consequence(id).is_some(),
        Setting::Login(_) => guard::consequence(id).is_some(),
        Setting::Recovery(r) => r.has(Step::Program) || r.has(Step::Reboot),
    }
}
/// Runs one command to its end. `slow` is called once if it takes more than 30 seconds.
pub fn run(c: &impl Control, command: &Command, slow: &dyn Fn()) -> Answer {
    let job = Job { c, began: c.elapsed(), said: Cell::new(false), slow };
    job.run(command).unwrap_or_else(|other| other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::fake::Fake;
    use crate::setting::{Login, Recovery, Startup};
    use std::cell::Cell;

    fn act(id: &str, act: Act) -> Command { Command { id: id.into(), act, sure: false } }
    fn names(ids: &[&str]) -> Vec<String> { ids.iter().map(|i| i.to_string()).collect() }
    fn go(c: &Fake, command: Command) -> Answer { run(c, &command, &|| {}) }
    fn done() -> Answer { Answer::Done { old: None, exit: None, granted: false } }
    /// b and c need a. Windows says: first c, then b.
    fn three() -> Fake { Fake::new(&["a", "b", "c"]).users("a", &["c", "b"]) }
    const MANUAL: Startup = Startup { start: Start::Manual, delayed: false };
    const OFF: Startup = Startup { start: Start::Disabled, delayed: false };
    const LATER: Startup = Startup { start: Start::Automatic, delayed: true };

    fn change(to: Startup, seen: Startup) -> Act { Act::Change { to: Setting::Startup(to), seen: Setting::Startup(seen), password: None } }
    fn login(account: &str) -> Setting { Setting::Login(Login { account: account.into(), desktop: false }) }
    fn account(to: &str, seen: &str, password: Option<&str>) -> Act { Act::Change { to: login(to), seen: login(seen), password: password.map(|p| Secret(p.into())) } }
    fn recovery(step: Step) -> Setting { Setting::Recovery(Recovery { reset: 60, steps: vec![(step, 1000)], program: "x.exe".into(), ..Default::default() }) }
    fn recover(step: Step) -> Act { Act::Change { to: recovery(step), seen: Setting::Recovery(Recovery::default()), password: None } }

    #[test]
    fn restart_stops_users_first_and_starts_them_last() {
        let c = three();
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), done());
        assert_eq!(c.calls(), "stop c, stop b, stop a, start a, start b, start c");
    }
    #[test]
    fn a_new_user_since_the_question_stops_nothing() {
        for a in [Act::Stop { also: names(&["b"]) }, Act::Restart { also: names(&["b"]) }] {
            let c = three();
            assert_eq!(go(&c, act("a", a)), Answer::AlsoStops(names(&["c", "b"])));
            assert_eq!(c.calls(), "");
        }
    }
    #[test]
    fn fewer_users_than_shown_is_fine() {
        let c = three().with("c", |o| o.state = "Stopped");
        assert_eq!(go(&c, act("a", Act::Stop { also: names(&["b", "c"]) })), done());
        assert_eq!(c.calls(), "stop b, stop a");
    }
    #[test]
    fn names_are_compared_without_case() {
        assert_eq!(go(&three(), act("a", Act::Stop { also: names(&["B", "C"]) })), done());
    }
    #[test]
    fn unknown_users_stop_nothing() {
        let c = three();
        c.inside.lock().unwrap().users_error = 5;
        assert_eq!(go(&c, act("a", Act::Stop { also: names(&["b", "c"]) })), Answer::Failed { code: 5, at: "a".into(), still_stopped: vec![] });
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn a_failed_stop_starts_the_stopped_users_again() {
        let c = three().with("a", |o| o.stop_error = 1052);
        assert_eq!(go(&c, act("a", Act::Stop { also: names(&["b", "c"]) })), Answer::Failed { code: 1052, at: "a".into(), still_stopped: vec![] });
        assert_eq!(c.calls(), "stop c, stop b, stop a, start b, start c");
    }
    #[test]
    fn a_user_that_will_not_start_is_named_and_the_rest_starts() {
        let c = three().with("b", |o| o.start_error = 1058);
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), Answer::Failed { code: 1058, at: "b".into(), still_stopped: names(&["b"]) });
        assert!(c.calls().ends_with("start a, start b, start c"));
    }
    #[test]
    fn if_the_service_itself_will_not_start_its_users_are_named() {
        let c = three().with("a", |o| o.start_error = 1069);
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), Answer::Failed { code: 1069, at: "a".into(), still_stopped: names(&["a", "b", "c"]) });
    }
    #[test]
    fn slow_is_said_once_after_30_s_and_the_wait_goes_on() {
        let c = Fake::new(&["a"]).with("a", |o| o.stop_ms = 40_000);
        let (said, at) = (Cell::new(0), Cell::new(0));
        let answer = run(&c, &act("a", Act::Stop { also: vec![] }), &|| { said.set(said.get() + 1); at.set(c.elapsed()); });
        assert_eq!((answer, said.get()), (done(), 1));
        assert!((30_000..31_000).contains(&at.get()));
    }
    #[test]
    fn no_reply_in_time_is_not_a_failure() {
        let c = three().with("a", |o| { o.stop_error = 1053; o.stop_ms = 40_000; });
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), done());
        assert_eq!(c.calls(), "stop c, stop b, stop a, start a, start b, start c");
        let c = Fake::new(&["a"]).with("a", |o| o.pause_error = 1053);
        assert_eq!((go(&c, act("a", Act::Pause)), go(&c, act("a", Act::Resume))), (done(), done()));
    }
    #[test]
    fn it_gives_up_after_5_minutes() {
        let c = three().with("a", |o| o.stop_ms = 900_000);
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), Answer::TookTooLong { at: "a".into(), still_stopped: names(&["b", "c"]) });
        assert_eq!(c.calls(), "stop c, stop b, stop a");
    }
    #[test]
    fn a_slow_start_does_not_leave_the_others_stopped() {
        let c = three().with("b", |o| o.start_ms = 900_000);
        assert_eq!(go(&c, act("a", Act::Restart { also: names(&["b", "c"]) })), Answer::TookTooLong { at: "b".into(), still_stopped: vec![] });
        assert!(c.calls().ends_with("start b, start c"));
    }
    #[test]
    fn ending_by_itself_is_not_a_failure_but_an_error_is() {
        let c = |ends| Fake::new(&["a"]).with("a", |o| { o.state = "Stopped"; o.ends = Some(ends); });
        let start = || act("a", Act::Start { args: vec![] });
        assert_eq!(go(&c(0), start()), Answer::Done { old: None, exit: Some(0), granted: false });
        assert_eq!(go(&c(1067), start()), Answer::Failed { code: 1067, at: "a".into(), still_stopped: vec![] });
    }
    #[test]
    fn start_passes_its_parameters_and_says_if_they_came_too_late() {
        let c = Fake::new(&["a"]).with("a", |o| o.state = "Stopped");
        assert_eq!(go(&c, act("a", Act::Start { args: names(&["-x", "y z"]) })), done());
        assert_eq!(c.calls(), "start a -x y z");
        assert_eq!(go(&c, act("a", Act::Start { args: vec![] })), done(), "already running is what was asked for");
        assert_eq!(go(&c, act("a", Act::Start { args: names(&["-x"]) })), Answer::Failed { code: 1056, at: "a".into(), still_stopped: vec![] });
    }
    #[test]
    fn pause_and_resume() {
        let c = Fake::new(&["a"]);
        assert_eq!((go(&c, act("a", Act::Pause)), go(&c, act("a", Act::Resume))), (done(), done()));
        assert_eq!(c.calls(), "pause a, resume a");
    }
    #[test]
    fn a_change_by_others_is_not_overwritten() {
        let c = Fake::new(&["a"]).with("a", |o| o.startup = LATER);
        assert_eq!(go(&c, act("a", change(OFF, MANUAL))), Answer::ChangedMeanwhile(Setting::Startup(LATER)));
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn the_old_startup_is_returned() {
        let c = Fake::new(&["a"]);
        assert_eq!(go(&c, act("a", change(LATER, MANUAL))), Answer::Done { old: Some(Setting::Startup(MANUAL)), exit: None, granted: false });
        assert_eq!(c.calls(), "set a Automatic true");
    }
    #[test]
    fn a_leftover_delayed_flag_is_ignored() {
        let c = Fake::new(&["a"]).with("a", |o| o.startup = Startup { start: Start::Manual, delayed: true });
        assert_eq!(go(&c, act("a", change(OFF, MANUAL))), Answer::Done { old: Some(Setting::Startup(Startup { start: Start::Manual, delayed: true })), exit: None, granted: false });
    }
    #[test]
    fn restart_is_refused_when_disabled() {
        let c = Fake::new(&["a"]).with("a", |o| o.startup = OFF);
        assert_eq!(go(&c, act("a", Act::Restart { also: vec![] })), Answer::Failed { code: 1058, at: "a".into(), still_stopped: vec![] });
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn needed_services_want_a_yes() {
        let (stop, restart, disable) = (|| Act::Stop { also: vec![] }, || Act::Restart { also: vec![] }, || change(OFF, MANUAL));
        for (id, a) in [("EventLog", stop()), ("EventLog", restart()), ("EventLog", disable()), ("Appinfo", disable())] {
            let c = Fake::new(&[id]);
            let mut command = act(id, a);
            assert_eq!(run(&c, &command, &|| {}), Answer::NeedsSure);
            assert_eq!(c.calls(), "");
            command.sure = true;
            assert!(matches!(run(&c, &command, &|| {}), Answer::Done { .. }));
        }
        let c = Fake::new(&["Appinfo"]);
        assert!(matches!(go(&c, act("Appinfo", change(LATER, MANUAL))), Answer::Done { .. }), "only disabling is dangerous");
    }
    #[test]
    fn a_needed_user_also_wants_a_yes() {
        for a in [Act::Stop { also: names(&["EventLog"]) }, Act::Restart { also: names(&["EventLog"]) }] {
            let c = Fake::new(&["x", "EventLog"]).users("x", &["EventLog"]);
            assert_eq!(go(&c, act("x", a)), Answer::NeedsSure);
            assert_eq!(c.calls(), "");
        }
    }
    #[test]
    fn an_account_changed_by_others_is_not_overwritten() {
        let c = Fake::new(&["a"]);
        assert_eq!(go(&c, act("a", account(r".\Ann", r"NT AUTHORITY\LocalService", Some("p")))), Answer::ChangedMeanwhile(login("LocalSystem")));
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn a_normal_account_needs_a_password() {
        let c = Fake::new(&["a"]);
        assert_eq!(go(&c, act("a", account(r".\Ann", "LocalSystem", None))), Answer::NeedsPassword);
        assert_eq!(c.calls(), "");
        assert_eq!(go(&c, act("a", account(r".\Ann", "LocalSystem", Some("")))), Answer::Done { old: Some(login("LocalSystem")), exit: None, granted: true }, "empty is a password too");
        assert_eq!(go(&c, act("a", account(r".\Ann", r".\Ann", Some("new")))), Answer::Done { old: Some(login(r".\Ann")), exit: None, granted: true }, "a new password alone is a change");
        assert_eq!(go(&c, act("a", account(r"NT SERVICE\a", r".\ann", None))), Answer::Done { old: Some(login(r".\Ann")), exit: None, granted: false });
        assert_eq!(c.calls(), r"account a .\Ann false, account a .\Ann false, account a NT SERVICE\a false");
    }
    #[test]
    fn needed_services_want_a_yes_for_the_account() {
        let c = Fake::new(&["Dhcp"]);
        let mut command = act("Dhcp", account(r"NT AUTHORITY\LocalService", "LocalSystem", None));
        assert_eq!(go(&c, Command { id: "Dhcp".into(), act: account(r"NT AUTHORITY\LocalService", "LocalSystem", None), sure: false }), Answer::NeedsSure);
        assert_eq!(c.calls(), "");
        command.sure = true;
        assert!(matches!(go(&c, command), Answer::Done { .. }));
    }
    #[test]
    fn programs_and_restarts_of_the_computer_want_a_yes() {
        for step in [Step::Program, Step::Reboot] {
            let c = Fake::new(&["a"]);
            assert_eq!(go(&c, act("a", recover(step))), Answer::NeedsSure);
            assert_eq!(c.calls(), "");
            assert!(matches!(go(&c, Command { id: "a".into(), act: recover(step), sure: true }), Answer::Done { .. }));
        }
        for step in [Step::Restart, Step::Nothing, Step::OwnRestart] { assert!(matches!(go(&Fake::new(&["a"]), act("a", recover(step))), Answer::Done { .. })); }
    }
    #[test]
    fn per_user_services_are_refused() {
        for a in [change(LATER, MANUAL), account(r"NT SERVICE\a", "LocalSystem", None), recover(Step::Restart)] {
            let c = Fake::new(&["a"]).with("a", |o| o.per_user = true);
            assert_eq!(go(&c, act("a", a)), Answer::Failed { code: control::PER_USER as u64, at: "a".into(), still_stopped: vec![] });
            assert_eq!(c.calls(), "");
        }
    }
    #[test]
    fn the_password_is_never_printed() {
        let command = || act("a", account(r".\Ann", "LocalSystem", Some("hunter2")));
        let c = Fake::new(&["a"]);
        let answers = [go(&c, command()), go(&c, command()), go(&Fake::new(&[]), command())];
        assert!(matches!(answers, [Answer::Done { .. }, Answer::ChangedMeanwhile(_), Answer::Failed { .. }]));
        for a in &answers { assert!(!a.to_json().to_string().contains("hunter2") && !format!("{a:?}").contains("hunter2")); }
        assert!(!format!("{:?}", command()).contains("hunter2"));
    }
    #[test]
    fn parse_reads_account_and_recovery() {
        let (system, ann) = (json!({ "account": "LocalSystem", "desktop": true }), json!({ "account": r".\Ann", "desktop": false }));
        let c = parse(&json!({ "do": "account", "id": "a", "to": ann, "seen": system, "password": "p", "sure": true })).unwrap();
        assert!(matches!(c.act, Act::Change { password: Some(Secret(ref p)), .. } if p == "p"));
        assert!(parse(&json!({ "do": "account", "id": "a", "to": ann, "seen": system, "sure": true })).is_some(), "the answer then asks for the password");
        let (good, lost) = (json!({ "reset": 1, "steps": [[1, 5]], "program": "", "message": "", "on_errors": false }), json!({ "reset": 1, "steps": [[3, 5]], "program": "", "message": "", "on_errors": false }));
        assert!(parse(&json!({ "do": "recovery", "id": "a", "to": good, "seen": lost, "sure": false })).is_some(), "a service may already be stored that way");
        for bad in [
            json!({ "do": "recovery", "id": "a", "to": lost, "seen": good, "sure": true }), json!({ "do": "recovery", "id": "a", "to": good, "seen": good, "password": "p", "sure": true }),
            json!({ "do": "recovery", "id": "a", "to": good, "sure": true }), json!({ "do": "recovery", "id": "a", "to": ann, "seen": ann, "sure": true }),
            json!({ "do": "account", "id": "a", "to": system, "seen": ann, "password": "p", "sure": true }), json!({ "do": "account", "id": "a", "to": ann, "seen": system, "password": 5, "sure": true }),
            json!({ "do": "account", "id": "a", "to": ann, "seen": system, "password": "a\0", "sure": true }), json!({ "do": "account", "id": "a", "to": ann, "seen": system, "password": "x".repeat(513), "sure": true }),
            json!({ "do": "account", "id": "a", "to": { "account": r".\Ann", "desktop": true }, "seen": system, "password": "p", "sure": true }),
        ] { assert!(parse(&bad).is_none(), "{bad}"); }
    }
    #[test]
    fn a_removed_service_is_named() {
        assert_eq!(go(&Fake::new(&[]), act("a", Act::Start { args: vec![] })), Answer::Failed { code: 1060, at: "a".into(), still_stopped: vec![] });
    }
    #[test]
    fn parse_reads_good_commands() {
        let c = parse(&json!({ "do": "start", "id": "a", "args": ["x"], "sure": false })).unwrap();
        assert!(matches!(c.act, Act::Start { ref args } if args == &["x"]));
        let c = parse(&json!({ "do": "startup", "id": "a", "to": { "start": "Automatic", "delayed": true }, "seen": { "start": "Manual", "delayed": false }, "sure": true })).unwrap();
        assert!(c.sure && matches!(c.act, Act::Change { to: Setting::Startup(LATER), seen: Setting::Startup(MANUAL), password: None }));
        for what in ["stop", "restart"] { assert!(parse(&json!({ "do": what, "id": "a", "also": ["b"], "sure": false })).is_some()); }
        for what in ["pause", "resume"] { assert!(parse(&json!({ "do": what, "id": "a", "sure": false })).is_some()); }
    }
    #[test]
    fn parse_refuses_anything_else() {
        let long = "x".repeat(257);
        let many: Vec<String> = (0..65).map(|i| i.to_string()).collect();
        let good = json!({ "start": "Manual", "delayed": false });
        for bad in [
            json!(null), json!([]), json!({ "do": "delete", "id": "a", "sure": true }), json!({ "do": "pause", "sure": true }), json!({ "do": "pause", "id": "a" }),
            json!({ "do": "pause", "id": "", "sure": true }), json!({ "do": "pause", "id": long, "sure": true }), json!({ "do": "pause", "id": "a/b", "sure": true }),
            json!({ "do": "pause", "id": "a\\b", "sure": true }), json!({ "do": "pause", "id": "a\0b", "sure": true }), json!({ "do": "pause", "id": 5, "sure": true }),
            json!({ "do": "start", "id": "a", "sure": true }), json!({ "do": "start", "id": "a", "args": many, "sure": true }),
            json!({ "do": "start", "id": "a", "args": ["x".repeat(8001)], "sure": true }), json!({ "do": "start", "id": "a", "args": ["a\0b"], "sure": true }), json!({ "do": "start", "id": "a", "args": [1], "sure": true }),
            json!({ "do": "stop", "id": "a", "sure": true }), json!({ "do": "stop", "id": "a", "also": ["a/b"], "sure": true }),
            json!({ "do": "startup", "id": "a", "to": { "start": "Boot", "delayed": false }, "seen": good, "sure": true }),
            json!({ "do": "startup", "id": "a", "to": { "start": "Manual", "delayed": true }, "seen": good, "sure": true }),
            json!({ "do": "startup", "id": "a", "to": good, "sure": true }),
        ] { assert!(parse(&bad).is_none(), "{bad}"); }
    }
}
