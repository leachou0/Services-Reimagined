//! What each action means: the order of things, the waiting, and every check. Knows nothing about Windows itself.
use crate::control::{self, Control, Startup};
use crate::guard;
use crate::reader::Start;
use serde_json::{Value, json};
use std::cell::Cell;

const LOOK_EVERY: u64 = 250;
const SLOW_AFTER: u64 = 30_000;
const GIVE_UP_AFTER: u64 = 300_000;

pub enum Act {
    Start { args: Vec<String> },
    /// `also`: the other services the person has seen would stop too.
    Stop { also: Vec<String> },
    Pause,
    Resume,
    Restart { also: Vec<String> },
    /// `seen`: what the person saw before changing it.
    Startup { to: Startup, seen: Startup },
}
pub struct Command { pub id: String, pub act: Act, /** The person has read what this can do. */ pub sure: bool }

#[derive(Debug, PartialEq)]
pub enum Answer {
    /// `exit`: it started, and ended again by itself.
    Done { old: Option<Startup>, exit: Option<u64> },
    /// More would stop than the person saw. Nothing was done.
    AlsoStops(Vec<String>),
    /// Another program changed the startup type. Nothing was done.
    ChangedMeanwhile(Startup),
    /// On the short list and not confirmed. Nothing was done.
    NeedsSure,
    /// `at` is the service that failed.
    Failed { code: u64, at: String, still_stopped: Vec<String> },
    TookTooLong { at: String, still_stopped: Vec<String> },
}
pub fn startup_json(s: Startup) -> Value { json!({ "start": format!("{:?}", s.start), "delayed": s.delayed }) }
impl Answer {
    pub fn to_json(&self) -> Value {
        match self {
            Answer::Done { old, exit } => json!({ "kind": "done", "old": old.map(startup_json), "exit": exit }),
            Answer::AlsoStops(users) => json!({ "kind": "also", "users": users }),
            Answer::ChangedMeanwhile(now) => json!({ "kind": "changed", "now": startup_json(*now) }),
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
pub fn parse_startup(v: &Value) -> Option<Startup> {
    let start = match v["start"].as_str()? { "Automatic" => Start::Automatic, "Manual" => Start::Manual, "Disabled" => Start::Disabled, _ => return None };
    let delayed = v["delayed"].as_bool()?;
    (!delayed || start == Start::Automatic).then_some(Startup { start, delayed })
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
        "startup" => Act::Startup { to: parse_startup(&v["to"])?, seen: parse_startup(&v["seen"])? },
        _ => return None,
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
        let done = Answer::Done { old: None, exit: None };
        match &command.act {
            Act::Start { args } => Ok(Answer::Done { old: None, exit: self.start(id, args).map_err(here)? }),
            Act::Pause | Act::Resume => {
                let (wanted, sent) = if matches!(command.act, Act::Pause) { ("Paused", self.c.pause(id)) } else { ("Running", self.c.resume(id)) };
                if let Err(code) = sent && code != control::NO_REPLY { return Err(fail(code)); }
                self.wait(id, |s| if s.state == wanted { Some(Ok(())) } else if s.state == "Stopped" { Some(Err(Trouble::Code(control::NOT_RUNNING as u64))) } else { None }).map_err(here)?;
                Ok(done)
            }
            Act::Stop { also } | Act::Restart { also } => {
                let restart = matches!(command.act, Act::Restart { .. });
                if restart && self.c.startup(id).map_err(fail)?.start == Start::Disabled { return Err(fail(control::DISABLED)); }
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
                    _ => Ok(Answer::Done { old: None, exit }),
                }
            }
            Act::Startup { to, seen } => {
                // Windows can keep an old delayed flag on types where it means nothing.
                let normal = |s: Startup| Startup { delayed: s.delayed && s.start == Start::Automatic, ..s };
                let old = normal(self.c.startup(id).map_err(fail)?);
                if old != normal(*seen) { return Err(Answer::ChangedMeanwhile(old)); }
                if to.start == Start::Disabled && !command.sure && guard::consequence(id).is_some() { return Err(Answer::NeedsSure); }
                self.c.set_startup(id, *to).map_err(fail)?;
                Ok(Answer::Done { old: Some(old), exit: None })
            }
        }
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
    use std::cell::Cell;

    fn act(id: &str, act: Act) -> Command { Command { id: id.into(), act, sure: false } }
    fn names(ids: &[&str]) -> Vec<String> { ids.iter().map(|i| i.to_string()).collect() }
    fn go(c: &Fake, command: Command) -> Answer { run(c, &command, &|| {}) }
    fn done() -> Answer { Answer::Done { old: None, exit: None } }
    /// b and c need a. Windows says: first c, then b.
    fn three() -> Fake { Fake::new(&["a", "b", "c"]).users("a", &["c", "b"]) }
    const MANUAL: Startup = Startup { start: Start::Manual, delayed: false };
    const OFF: Startup = Startup { start: Start::Disabled, delayed: false };
    const LATER: Startup = Startup { start: Start::Automatic, delayed: true };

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
        assert_eq!(go(&c(0), start()), Answer::Done { old: None, exit: Some(0) });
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
        assert_eq!(go(&c, act("a", Act::Startup { to: OFF, seen: MANUAL })), Answer::ChangedMeanwhile(LATER));
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn the_old_startup_is_returned() {
        let c = Fake::new(&["a"]);
        assert_eq!(go(&c, act("a", Act::Startup { to: LATER, seen: MANUAL })), Answer::Done { old: Some(MANUAL), exit: None });
        assert_eq!(c.calls(), "set a Automatic true");
    }
    #[test]
    fn a_leftover_delayed_flag_is_ignored() {
        let c = Fake::new(&["a"]).with("a", |o| o.startup = Startup { start: Start::Manual, delayed: true });
        assert_eq!(go(&c, act("a", Act::Startup { to: OFF, seen: MANUAL })), Answer::Done { old: Some(MANUAL), exit: None });
    }
    #[test]
    fn restart_is_refused_when_disabled() {
        let c = Fake::new(&["a"]).with("a", |o| o.startup = OFF);
        assert_eq!(go(&c, act("a", Act::Restart { also: vec![] })), Answer::Failed { code: 1058, at: "a".into(), still_stopped: vec![] });
        assert_eq!(c.calls(), "");
    }
    #[test]
    fn needed_services_want_a_yes() {
        let (stop, restart, disable) = (|| Act::Stop { also: vec![] }, || Act::Restart { also: vec![] }, || Act::Startup { to: OFF, seen: MANUAL });
        for (id, a) in [("EventLog", stop()), ("EventLog", restart()), ("EventLog", disable()), ("Appinfo", disable())] {
            let c = Fake::new(&[id]);
            let mut command = act(id, a);
            assert_eq!(run(&c, &command, &|| {}), Answer::NeedsSure);
            assert_eq!(c.calls(), "");
            command.sure = true;
            assert!(matches!(run(&c, &command, &|| {}), Answer::Done { .. }));
        }
        let c = Fake::new(&["Appinfo"]);
        assert!(matches!(go(&c, act("Appinfo", Act::Startup { to: LATER, seen: MANUAL })), Answer::Done { .. }), "only disabling is dangerous");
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
    fn a_removed_service_is_named() {
        assert_eq!(go(&Fake::new(&[]), act("a", Act::Start { args: vec![] })), Answer::Failed { code: 1060, at: "a".into(), still_stopped: vec![] });
    }
    #[test]
    fn parse_reads_good_commands() {
        let c = parse(&json!({ "do": "start", "id": "a", "args": ["x"], "sure": false })).unwrap();
        assert!(matches!(c.act, Act::Start { ref args } if args == &["x"]));
        let c = parse(&json!({ "do": "startup", "id": "a", "to": { "start": "Automatic", "delayed": true }, "seen": { "start": "Manual", "delayed": false }, "sure": true })).unwrap();
        assert!(c.sure && matches!(c.act, Act::Startup { to: LATER, seen: MANUAL }));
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
