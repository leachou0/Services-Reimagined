//! What the page asks for, turned into commands for the helper, and answers turned into what the page shows.
//! A change of the startup type is written into the change list before it is sent.
use crate::client::{self, Client, NoStart, Outcome};
use crate::history::{self, Entry};
use crate::pipe::Link;
use crate::reader::{self, Service};
use crate::setting::{Setting, Startup};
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
    if what != "startup" {
        return Ok(json!({ "do": what, "id": id, "sure": sure, "also": message["also"], "args": client::split_args(message["args"].as_str().unwrap_or("")) }));
    }
    let (Some(to), Some(seen)) = (Setting::parse(what, &message["to"]), Setting::parse(what, &message["seen"])) else { return Err("This startup type is unknown.".into()) };
    if !*saved {
        world.list().and_then(|all| history::snapshot(folder, &all)).map_err(|e| format!("Nothing was changed, because the startup types could not be saved first. {e}"))?;
        *saved = true;
    }
    let entry = Entry::new(id, &name, seen.clone(), to.clone(), message["undoes"].as_str().map(str::to_string))?;
    history::begin(folder, &entry).map_err(|e| format!("Nothing was changed, because the list of changes could not be saved. {e}"))?;
    Ok(json!({ "do": what, "id": id, "sure": sure, "to": to.to_json(), "seen": seen.to_json(), "undoes": entry.undoes, "key": entry.key }))
}
/// What the startup type is now, if that can be read.
fn startup_now(world: &impl World, id: &str) -> Option<Setting> {
    let s = world.list().ok()?.into_iter().find(|s| s.id == id)?;
    Some(Setting::Startup(Startup { start: s.start?, delayed: s.delayed }))
}
fn ended(folder: &std::path::Path, world: &impl World, command: &Value, outcome: Outcome) {
    let id = command["id"].as_str().unwrap_or("");
    let name = |id: &str| world.name_of(id).unwrap_or_else(|| id.to_string());
    if outcome == Outcome::Slow { return world.to_page("onSlow", json!({ "id": id })); }
    let startup = command["do"] == "startup";
    if startup && let Some(key) = command["key"].as_str() {
        let made = match &outcome {
            Outcome::Declined | Outcome::NoHelper(_) => Some(false),
            Outcome::Answer(a) if a["kind"] == "done" => Some(true),
            Outcome::Answer(a) if a["kind"] != "failed" => Some(false),
            // A failure or a lost helper leaves it open what happened. Windows knows.
            _ => startup_now(world, id).and_then(|now| if Setting::parse("startup", &command["to"]).is_some_and(|s| s.same(&now)) { Some(true) } else if Setting::parse("startup", &command["seen"]).is_some_and(|s| s.same(&now)) { Some(false) } else { None }),
        };
        // If this line cannot be written, the entry stays in the list as uncertain. That is still true.
        if let Some(made) = made { let _ = history::finish(folder, key, made); }
        show_changes(folder, world);
    }
    world.refresh(if startup { Job::Reload { fully: false } } else { Job::Look });
    answer(world, command, match outcome {
        Outcome::Declined => json!({ "kind": "declined" }),
        Outcome::NoHelper(e) => json!({ "kind": "none", "text": format!("The part with admin rights could not start. Nothing was changed. {e}") }),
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
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);
    struct Fake { page: Mutex<Sender<(&'static str, Value)>>, start: Mutex<Result<Start, String>> }
    impl World for Fake {
        fn to_page(&self, function: &'static str, value: Value) { let _ = self.page.lock().unwrap().send((function, value)); }
        fn refresh(&self, _: Job) {}
        fn name_of(&self, id: &str) -> Option<String> { (id == "a" || id == "b").then(|| format!("Service {id}")) }
        fn list(&self) -> Result<Vec<Service>, String> { self.start.lock().unwrap().clone().map(|s| vec![Service { id: "a".into(), start: Some(s), ..Default::default() }]) }
    }
    struct Bench { folder: PathBuf, world: Arc<Fake>, page: Receiver<(&'static str, Value)>, actions: Actions, helper: Option<Link> }
    impl Bench {
        fn new(name: &str, helper: bool) -> Bench {
            let folder = std::env::temp_dir().join(format!("services-app-actions-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let (to, page) = channel();
            let world = Arc::new(Fake { page: Mutex::new(to), start: Mutex::new(Ok(Start::Manual)) });
            let (near, far) = pair();
            let near = Mutex::new(helper.then_some(near));
            let actions = Actions::new(folder.clone(), world.clone(), move || near.lock().unwrap().take().ok_or(NoStart::Declined));
            Bench { folder, world, page, actions, helper: helper.then_some(far) }
        }
        fn disable(&self) { self.actions.ask(json!({ "do": "startup", "id": "a", "to": { "start": "Disabled", "delayed": false }, "seen": { "start": "Manual", "delayed": false }, "sure": false })); }
        fn command(&self) -> Value { self.helper.as_ref().unwrap().receive(Some(SOON)).unwrap().unwrap() }
        fn reply(&self, to: &Value, answer: Value) { self.helper.as_ref().unwrap().send(&json!({ "n": to["n"], "answer": answer })).unwrap(); }
        fn answer(&self) -> Value { loop { let (f, v) = self.page.recv_timeout(SOON).unwrap(); if f == "onAnswer" { return v["answer"].clone(); } } }
        fn entries(&self) -> Vec<Entry> { history::load(&self.folder) }
    }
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
