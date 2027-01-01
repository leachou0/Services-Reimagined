//! What the page asks for, turned into commands for the helper, and answers turned into what the page shows.
//! A change of a setting is written into the change list before it is sent.
use crate::accounts;
use crate::client::{self, Client, NoStart, Outcome};
use crate::history::{self, Entry};
use crate::jobs;
use crate::pipe::Link;
use crate::reader::{self, Service};
use crate::setting::{Login, Recovery, Setting, Startup};
use crate::watch::Job;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

/// What this needs from the rest of the app. Tests use their own.
pub trait World: Send + Sync + 'static {
    fn to_page(&self, function: &'static str, value: Value);
    fn refresh(&self, job: Job);
    fn name_of(&self, id: &str) -> Option<String>;
    fn list(&self) -> Result<Vec<Service>, String> { reader::list() }
    fn recovery(&self, id: &str) -> Option<Recovery> { reader::recovery_now(id) }
}
pub struct Actions(Sender<Value>);
impl Actions {
    pub fn new(folder: PathBuf, world: Arc<impl World>, start: impl Fn() -> Result<Link, NoStart> + Send + 'static) -> Actions {
        let (to, asked) = channel::<Value>();
        // Files and lists take a moment, so this is not done on the window's thread.
        std::thread::spawn(move || {
            let client = { let (folder, world) = (folder.clone(), world.clone()); Client::new(start, move |command, outcome| ended(&folder, &*world, command, outcome)) };
            let mut saved = false;
            while let Ok(message) = asked.recv() {
                if message["do"] == "changes" { show_changes(&folder, &*world); continue; }
                if message["do"] == "accounts" { world.to_page("onAccounts", json!(accounts::suggestions())); continue; }
                if snapshot_work(&folder, &*world, &message) { continue; }
                match prepare(&folder, &*world, &message, &mut saved) {
                    Ok(command) => client.send(command),
                    Err(why) => answer(&*world, &message, json!({ "kind": "none", "text": why })),
                }
            }
        });
        Actions(to)
    }
    pub fn ask(&self, message: Value) { let _ = self.0.send(message); }
}
/// Whatever has to do with snapshots. None of it needs admin rights. False if the message is about something else.
fn snapshot_work(folder: &std::path::Path, world: &impl World, message: &Value) -> bool {
    let (key, show) = (message["key"].as_str().unwrap_or(""), || world.to_page("onSnapshots", history::snapshots(folder)));
    let (done, trouble) = match message["do"].as_str().unwrap_or("") {
        "snapshots" => (Ok(()), ""),
        "save_snapshot" => (world.list().and_then(|all| history::keep_snapshot(folder, message["name"].as_str().unwrap_or(""), &all)), "The snapshot could not be saved."),
        "delete_snapshot" => (history::delete_snapshot(folder, key), "The snapshot could not be deleted."),
        "open_snapshot" => match history::read_snapshot(folder, key) { Ok(one) => { world.to_page("onSnapshot", one); return true; } Err(e) => (Err(e), "The snapshot could not be read.") },
        _ => return false,
    };
    if let Err(why) = done { world.to_page("notify", json!(format!("{trouble} {why}"))); } else { show(); }
    true
}
fn show_changes(folder: &std::path::Path, world: &impl World) {
    world.to_page("onChanges", history::load(folder).iter().map(Entry::to_json).collect());
}
fn answer(world: &impl World, command: &Value, answer: Value) {
    world.to_page("onAnswer", json!({ "id": command["id"], "do": command["do"], "to": command["to"], "undoes": command["undoes"], "answer": answer }));
}

/// Turns a message into a command for the helper. The error says why nothing was done.
fn prepare(folder: &std::path::Path, world: &impl World, message: &Value, saved: &mut bool) -> Result<Value, String> {
    let id = message["id"].as_str().unwrap_or("");
    let name = world.name_of(id).ok_or("This service no longer exists.")?;
    let sure = message["sure"] == true;
    let what = message["do"].as_str().unwrap_or("");
    if !is_setting(what) {
        return accepted(json!({ "do": what, "id": id, "sure": sure, "also": message["also"], "args": client::split_args(message["args"].as_str().unwrap_or("")) }));
    }
    let (Some(to), Some(seen)) = (Setting::parse(what, &message["to"]), Setting::parse(what, &message["seen"])) else { return Err("Nothing was changed, because this setting could not be read.".into()) };
    let mut command = json!({ "do": what, "id": id, "sure": sure, "to": to.to_json(), "seen": seen.to_json() });
    // Beside the setting, never in it. So it cannot end up in the list.
    if !message["password"].is_null() { command["password"] = message["password"].clone(); }
    let mut command = accepted(command)?;
    if !*saved {
        world.list().and_then(|all| history::snapshot(folder, &all)).map_err(|e| format!("Nothing was changed, because the startup types could not be saved first. {e}"))?;
        *saved = true;
    }
    let entry = Entry::new(id, &name, seen.clone(), to.clone(), message["undoes"].as_str().map(str::to_string))?;
    history::begin(folder, &entry).map_err(|e| format!("Nothing was changed, because the list of changes could not be saved. {e}"))?;
    command["undoes"] = json!(entry.undoes);
    command["key"] = json!(entry.key);
    Ok(command)
}
/// The helper ends when it gets something it does not expect, so such a command stops here.
fn accepted(command: Value) -> Result<Value, String> {
    if jobs::parse(&command).is_some() { Ok(command) } else { Err("Nothing was done. Something in it is missing, too long, or not possible.".into()) }
}
fn is_setting(what: &str) -> bool { matches!(what, "startup" | "account" | "recovery") }
/// What the setting is now, if that can be read.
fn setting_now(world: &impl World, id: &str, kind: &str) -> Option<Setting> {
    if kind == "recovery" { return world.recovery(id).map(Setting::Recovery); }
    let s = world.list().ok()?.into_iter().find(|s| s.id == id)?;
    if kind == "account" { return (!s.account.is_empty()).then_some(Setting::Login(Login { account: s.account, desktop: s.desktop })); }
    Some(Setting::Startup(Startup { start: s.start?, delayed: s.delayed }))
}
/// Whether a change was made, as far as Windows can tell. `failed`: the helper said that it was not.
fn was_made(world: &impl World, id: &str, command: &Value, failed: bool) -> Option<bool> {
    let kind = command["do"].as_str()?;
    let (to, seen) = (Setting::parse(kind, &command["to"])?, Setting::parse(kind, &command["seen"])?);
    // A new password alone does not show.
    if to.same(&seen) { return failed.then_some(false); }
    let now = setting_now(world, id, kind)?;
    if now.same(&to) { Some(true) } else if now.same(&seen) { Some(false) } else { None }
}
fn ended(folder: &std::path::Path, world: &impl World, command: &Value, outcome: Outcome) {
    let id = command["id"].as_str().unwrap_or("");
    let name = |id: &str| world.name_of(id).unwrap_or_else(|| id.to_string());
    if outcome == Outcome::Slow { return world.to_page("onSlow", json!({ "id": id })); }
    let what = command["do"].as_str().unwrap_or("");
    if is_setting(what) && let Some(key) = command["key"].as_str() {
        let made = match &outcome {
            Outcome::Declined | Outcome::NoHelper(_) => Some(false),
            Outcome::Answer(a) if a["kind"] == "done" => Some(true),
            Outcome::Answer(a) if a["kind"] != "failed" => Some(false),
            // A failure or a lost helper leaves it open what happened. Windows knows.
            other => was_made(world, id, command, *other != Outcome::Lost),
        };
        // If this line cannot be written, the entry stays in the list as uncertain. That is still true.
        if let Some(made) = made { let _ = history::finish(folder, key, made); }
        show_changes(folder, world);
    }
    // Recovery is among the details, which a quick reload leaves out.
    world.refresh(match what { "recovery" => Job::Details, _ if is_setting(what) => Job::Reload { fully: false }, _ => Job::Look });
    answer(world, command, match outcome {
        Outcome::Declined => json!({ "kind": "declined" }),
        Outcome::NoHelper(e) => json!({ "kind": "none", "no_helper": true, "text": format!("The part with admin rights could not start. Nothing was changed. {e}") }),
        Outcome::Answer(mut a) => {
            if a["kind"] == "failed" || a["kind"] == "late" {
                let at = name(a["at"].as_str().unwrap_or(""));
                a["text"] = json!(if a["kind"] == "late" { format!("{at} is still working on it after 5 minutes. The app stopped waiting.") } else { client::explain(a["code"].as_u64().unwrap_or(0), &at, command["do"] == "start" || command["do"] == "restart") });
                a["stopped"] = a["stopped"].as_array().into_iter().flatten().filter_map(Value::as_str).map(name).collect();
            }
            a
        }
        _ => json!({ "kind": "lost" }),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipe::tests::pair;
    use crate::reader::Start;
    use crate::setting::Step;
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);
    struct Fake { page: Mutex<Sender<(&'static str, Value)>>, start: Mutex<Result<Start, String>>, account: Mutex<String>, recovery: Mutex<Option<Recovery>>, asked: Mutex<Vec<bool>> }
    impl World for Fake {
        fn to_page(&self, function: &'static str, value: Value) { let _ = self.page.lock().unwrap().send((function, value)); }
        fn refresh(&self, job: Job) { if !matches!(job, Job::Look) { self.asked.lock().unwrap().push(matches!(job, Job::Details)); } }
        fn recovery(&self, _: &str) -> Option<Recovery> { self.recovery.lock().unwrap().clone() }
        fn name_of(&self, id: &str) -> Option<String> { (id == "a" || id == "b").then(|| format!("Service {id}")) }
        fn list(&self) -> Result<Vec<Service>, String> { self.start.lock().unwrap().clone().map(|s| vec![Service { id: "a".into(), start: Some(s), account: self.account.lock().unwrap().clone(), ..Default::default() }]) }
    }
    struct Bench { folder: PathBuf, world: Arc<Fake>, page: Receiver<(&'static str, Value)>, actions: Actions, helper: Option<Link> }
    impl Bench {
        fn new(name: &str, helper: bool) -> Bench {
            let folder = std::env::temp_dir().join(format!("services-app-actions-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let (to, page) = channel();
            let world = Arc::new(Fake { page: Mutex::new(to), start: Mutex::new(Ok(Start::Manual)), account: Mutex::new("LocalSystem".into()), recovery: Mutex::new(Some(Recovery::default())), asked: Mutex::default() });
            let (near, far) = pair();
            let near = Mutex::new(helper.then_some(near));
            let actions = Actions::new(folder.clone(), world.clone(), move || near.lock().unwrap().take().ok_or(NoStart::Declined));
            Bench { folder, world, page, actions, helper: helper.then_some(far) }
        }
        fn disable(&self) { self.actions.ask(json!({ "do": "startup", "id": "a", "to": { "start": "Disabled", "delayed": false }, "seen": { "start": "Manual", "delayed": false }, "sure": false })); }
        fn account(&self, to: &str, seen: &str) { self.actions.ask(json!({ "do": "account", "id": "a", "to": { "account": to, "desktop": false }, "seen": { "account": seen, "desktop": false }, "password": "hunter2", "sure": false })); }
        fn recover(&self) { self.actions.ask(json!({ "do": "recovery", "id": "a", "to": restart(1500).to_json(), "seen": Setting::Recovery(Recovery::default()).to_json(), "sure": false })); }
        /// Everything in the folder, as one text.
        fn files(&self) -> String { fn read(f: &std::path::Path) -> String { std::fs::read_dir(f).unwrap().flatten().map(|e| if e.path().is_dir() { read(&e.path()) } else { String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned() }).collect() } read(&self.folder) }
        fn command(&self) -> Value { self.helper.as_ref().unwrap().receive(Some(SOON)).unwrap().unwrap() }
        fn reply(&self, to: &Value, answer: Value) { self.helper.as_ref().unwrap().send(&json!({ "n": to["n"], "answer": answer })).unwrap(); }
        fn answer(&self) -> Value { loop { let (f, v) = self.page.recv_timeout(SOON).unwrap(); if f == "onAnswer" { return v["answer"].clone(); } } }
        fn entries(&self) -> Vec<Entry> { history::load(&self.folder) }
    }
    fn restart(ms: u32) -> Setting { Setting::Recovery(Recovery { reset: 60, steps: vec![(Step::Restart, ms)], ..Default::default() }) }
    impl Drop for Bench { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.folder); } }

    #[test]
    fn a_change_is_in_the_list_before_the_helper_has_it() {
        let b = Bench::new("before", true);
        b.disable();
        let command = b.command();
        let e = &b.entries()[0];
        let type_of = |start| Setting::Startup(Startup { start, delayed: false });
        assert_eq!((e.certain, &e.old, &e.new, e.name.as_str()), (false, &type_of(Start::Manual), &type_of(Start::Disabled), "Service a"));
        assert_eq!(std::fs::read_dir(b.folder.join("snapshots")).unwrap().count(), 1);
        b.reply(&command, json!({ "kind": "done", "old": null, "exit": null }));
        assert_eq!(b.answer()["kind"], "done");
        assert!(b.entries()[0].certain);
    }
    #[test]
    fn nothing_is_sent_if_it_cannot_be_noted() {
        let b = Bench::new("nofile", true);
        std::fs::create_dir(b.folder.join("changes.jsonl")).unwrap(); // a folder in the file's place
        b.disable();
        assert!(b.answer()["text"].as_str().unwrap().starts_with("Nothing was changed"));
        assert_eq!(b.helper.as_ref().unwrap().receive(Some(Duration::from_millis(100))), Ok(None));
    }
    #[test]
    fn nothing_is_sent_without_a_snapshot() {
        let b = Bench::new("nosnap", true);
        *b.world.start.lock().unwrap() = Err("no list".into());
        b.disable();
        assert!(b.answer()["text"].as_str().unwrap().contains("no list"));
        assert!(b.entries().is_empty());
    }
    #[test]
    fn declined_and_refused_changes_leave_no_entry() {
        let b = Bench::new("declined", false);
        b.disable();
        assert_eq!(b.answer()["kind"], "declined");
        assert!(b.entries().is_empty());
        let b = Bench::new("sure", true);
        b.disable();
        b.reply(&b.command(), json!({ "kind": "sure" }));
        assert_eq!(b.answer()["kind"], "sure");
        assert!(b.entries().is_empty());
    }
    #[test]
    fn a_lost_helper_leaves_what_windows_says() {
        // (startup type afterwards, entries in the list, certain)
        for (i, (now, count, certain)) in [(Ok(Start::Disabled), 1, true), (Ok(Start::Manual), 0, false), (Ok(Start::Automatic), 1, false), (Err("?".to_string()), 1, false)].into_iter().enumerate() {
            let mut b = Bench::new(&format!("lost{i}"), true);
            b.disable();
            b.command();
            *b.world.start.lock().unwrap() = now;
            b.helper = None;
            assert_eq!(b.answer()["kind"], "lost");
            let all = b.entries();
            assert_eq!((all.len(), all.first().is_some_and(|e| e.certain)), (count, certain), "case {i}");
        }
    }
    #[test]
    fn a_lost_helper_leaves_what_windows_says_for_the_others_too() {
        let login = |a: &str| Setting::Login(Login { account: a.into(), desktop: false });
        // (account afterwards, asked for, seen, entries, certain)
        for (i, (now, to, seen, count, certain)) in [(r".\Ann", r".\Ann", "LocalSystem", 1, true), ("LocalSystem", r".\Ann", "", 0, false), (r".\Bob", r".\Ann", "LocalSystem", 1, false), (r".\Ann", r".\Ann", r".\Ann", 1, false)].into_iter().enumerate() {
            let mut b = Bench::new(&format!("lostaccount{i}"), true);
            b.account(to, seen);
            b.command();
            *b.world.account.lock().unwrap() = now.into();
            b.helper = None;
            assert_eq!(b.answer()["kind"], "lost");
            let all = b.entries();
            assert_eq!((all.len(), all.first().is_some_and(|e| e.certain)), (count, certain), "case {i}");
            if let Some(e) = all.first() { assert_eq!(e.new, login(to)); }
        }
        for (i, (now, count, certain)) in [(Some(restart(1500)), 1, true), (Some(Setting::Recovery(Recovery::default())), 0, false), (Some(restart(1)), 1, false), (None, 1, false)].into_iter().enumerate() {
            let mut b = Bench::new(&format!("lostrecovery{i}"), true);
            b.recover();
            b.command();
            *b.world.recovery.lock().unwrap() = now.map(|s| match s { Setting::Recovery(r) => r, _ => unreachable!() });
            b.helper = None;
            b.answer();
            let all = b.entries();
            assert_eq!((all.len(), all.first().is_some_and(|e| e.certain)), (count, certain), "case {i}");
            assert_eq!(*b.world.asked.lock().unwrap(), [true], "recovery is among the details");
        }
    }
    #[test]
    fn a_password_is_never_written_or_sent_back() {
        for (i, end) in [Some(json!({ "kind": "done", "granted": true })), Some(json!({ "kind": "failed", "code": 1326, "at": "a" })), Some(json!({ "kind": "changed", "now": {} })), None].into_iter().enumerate() {
            let mut b = Bench::new(&format!("secret{i}"), true);
            b.account(r".\Ann", "LocalSystem");
            let command = b.command();
            assert_eq!(command["password"], "hunter2");
            assert!(b.files().contains("Ann") && !b.files().contains("hunter2"));
            match end { Some(end) => b.reply(&command, end), None => b.helper = None }
            let mut sent = String::new();
            loop { let (f, v) = b.page.recv_timeout(SOON).unwrap(); sent += &v.to_string(); if f == "onAnswer" { break; } }
            assert!(!sent.contains("hunter2") && !b.files().contains("hunter2"));
        }
        let b = Bench::new("secretdeclined", false);
        b.account(r".\Ann", "LocalSystem");
        assert_eq!(b.answer()["kind"], "declined");
        assert!(b.entries().is_empty() && !b.files().contains("hunter2"));
    }
    #[test]
    fn a_failed_new_password_leaves_no_entry() {
        let b = Bench::new("newpassword", true);
        *b.world.account.lock().unwrap() = r".\Ann".into();
        b.account(r".\Ann", r".\Ann");
        b.reply(&b.command(), json!({ "kind": "failed", "code": 1326, "at": "a" }));
        b.answer();
        assert!(b.entries().is_empty());
    }
    #[test]
    fn the_first_change_of_any_kind_saves_one_snapshot() {
        let b = Bench::new("onesnapshot", true);
        b.account(r".\Ann", "LocalSystem");
        b.reply(&b.command(), json!({ "kind": "done" }));
        b.answer();
        b.disable();
        b.reply(&b.command(), json!({ "kind": "done" }));
        b.answer();
        assert_eq!(std::fs::read_dir(b.folder.join("snapshots")).unwrap().count(), 1);
    }
    #[test]
    fn an_unreadable_setting_is_not_changed() {
        let b = Bench::new("unread", true);
        b.actions.ask(json!({ "do": "recovery", "id": "a", "to": restart(1).to_json(), "seen": null, "sure": true }));
        assert!(b.answer()["text"].as_str().unwrap().starts_with("Nothing was changed"));
        assert!(b.entries().is_empty());
    }
    #[test]
    fn what_the_helper_would_refuse_is_not_noted_or_sent() {
        // The helper ends at anything unexpected, which would look like a lost connection.
        let b = Bench::new("refused", true);
        b.actions.ask(json!({ "do": "account", "id": "a", "to": { "account": r".\Ann", "desktop": false }, "seen": { "account": "LocalSystem", "desktop": false }, "password": "x".repeat(513), "sure": true }));
        assert!(b.answer()["text"].as_str().unwrap().starts_with("Nothing was"));
        b.actions.ask(json!({ "do": "recovery", "id": "a", "to": { "reset": 1, "steps": [[3, 0]], "program": "", "message": "", "on_errors": false }, "seen": Setting::Recovery(Recovery::default()).to_json(), "sure": true }));
        assert!(b.answer()["text"].as_str().unwrap().starts_with("Nothing was"));
        b.actions.ask(json!({ "do": "start", "id": "a", "args": "x ".repeat(65), "sure": true }));
        assert!(b.answer()["text"].as_str().unwrap().starts_with("Nothing was"));
        assert!(b.entries().is_empty());
        assert_eq!(b.helper.as_ref().unwrap().receive(Some(Duration::from_millis(100))), Ok(None));
    }
    #[test]
    fn snapshots_are_saved_opened_and_deleted() {
        let b = Bench::new("snapshots", false);
        let next = || b.page.recv_timeout(SOON).unwrap();
        b.actions.ask(json!({ "do": "snapshots" }));
        assert_eq!(next(), ("onSnapshots", json!([])));
        b.actions.ask(json!({ "do": "save_snapshot", "name": "Mine" }));
        let (f, list) = next();
        assert_eq!((f, &list[0]["name"]), ("onSnapshots", &json!("Mine")));
        b.actions.ask(json!({ "do": "open_snapshot", "key": list[0]["key"] }));
        let (f, one) = next();
        assert_eq!((f, &one["key"], &one["services"]["a"]["start"]), ("onSnapshot", &list[0]["key"], &json!("Manual")));
        b.actions.ask(json!({ "do": "delete_snapshot", "key": list[0]["key"] }));
        assert_eq!(next(), ("onSnapshots", json!([])));
        b.actions.ask(json!({ "do": "open_snapshot", "key": list[0]["key"] }));
        assert_eq!(next().0, "notify", "it says why");
        *b.world.start.lock().unwrap() = Err("no list".into());
        b.actions.ask(json!({ "do": "save_snapshot", "name": "Mine" }));
        let (f, why) = next();
        assert!(f == "notify" && why.as_str().unwrap().contains("no list"));
    }
    #[test]
    fn users_of_this_pc_are_offered() {
        let b = Bench::new("accounts", true);
        b.actions.ask(json!({ "do": "accounts" }));
        let (f, v) = b.page.recv_timeout(SOON).unwrap();
        assert!(f == "onAccounts" && !v.as_array().unwrap().is_empty());
    }
    #[test]
    fn failures_name_services_as_the_page_shows_them() {
        let b = Bench::new("failed", true);
        b.actions.ask(json!({ "do": "restart", "id": "a", "also": ["b"], "sure": false }));
        let command = b.command();
        assert_eq!((&command["do"], &command["also"]), (&json!("restart"), &json!(["b"])));
        b.reply(&command, json!({ "kind": "failed", "code": 1069, "at": "b", "stopped": ["b"] }));
        let a = b.answer();
        assert_eq!((a["text"].as_str().unwrap().starts_with("Service b"), &a["stopped"]), (true, &json!(["Service b"])));
    }
    #[test]
    fn start_parameters_are_split_and_never_written() {
        let b = Bench::new("args", true);
        b.actions.ask(json!({ "do": "start", "id": "a", "args": "-p \"s e c\"", "sure": false }));
        assert_eq!(b.command()["args"], json!(["-p", "s e c"]));
        assert_eq!(std::fs::read_dir(&b.folder).unwrap().count(), 0);
    }
    #[test]
    fn a_removed_service_is_not_sent() {
        let b = Bench::new("gone", true);
        b.actions.ask(json!({ "do": "pause", "id": "zzz", "sure": false }));
        assert_eq!(b.answer()["text"], "This service no longer exists.");
    }
}
