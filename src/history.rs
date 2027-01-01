//! The list of changes, and snapshots of every startup type. Both belong to the window; the helper writes no files.
//!
//! A change gets one line before it is sent and one when it has ended. If the app dies in between, the first line is
//! still there, so no change is ever missing from the list.
use crate::reader::Service;
use crate::setting::{Setting, Startup};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::SystemInformation::GetLocalTime;

const FILE: &str = "changes.jsonl";
const SNAPSHOTS: &str = "snapshots";
const KEEP: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Random, so two open windows never use the same one.
    pub key: String,
    /// Seconds since 1970.
    pub time: u64,
    pub id: String,
    pub name: String,
    pub old: Setting,
    pub new: Setting,
    /// The entry this one takes back.
    pub undoes: Option<String>,
    /// False if the app never learned how it ended.
    pub certain: bool,
    pub undone: bool,
}
impl Entry {
    pub fn new(id: &str, name: &str, old: Setting, new: Setting, undoes: Option<String>) -> Result<Entry, String> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Ok(Entry { key: crate::pipe::random()?, time, id: id.into(), name: name.into(), old, new, undoes, certain: false, undone: false })
    }
    fn read(v: &Value) -> Option<Entry> {
        let text = |k: &str| v[k].as_str().map(str::to_string);
        // Lines from before there were other kinds do not name theirs.
        let kind = if v["kind"].is_null() { "startup" } else { v["kind"].as_str()? };
        Some(Entry { key: text("key")?, time: v["time"].as_u64()?, id: text("id")?, name: text("name")?, old: Setting::parse(kind, &v["old"])?, new: Setting::parse(kind, &v["new"])?, undoes: text("undoes"), certain: false, undone: false })
    }
    pub fn to_json(&self) -> Value {
        json!({ "key": self.key, "time": self.time, "id": self.id, "name": self.name, "kind": self.new.kind(), "old": self.old.to_json(), "new": self.new.to_json(),
            "undoes": self.undoes, "certain": self.certain, "undone": self.undone })
    }
}
fn add(folder: &Path, line: &Value) -> Result<(), String> {
    let write = || {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(FILE))?;
        // Starts with a line break, in case the line before was cut off. One write, so two windows do not mix their lines.
        file.write_all(format!("\n{line}\n").as_bytes())?;
        file.sync_data()
    };
    write().map_err(|e| e.to_string())
}
/// Notes a change that is about to be made.
pub fn begin(folder: &Path, entry: &Entry) -> Result<(), String> {
    let mut line = entry.to_json();
    if let Some(line) = line.as_object_mut() { line.remove("certain"); line.remove("undone"); }
    add(folder, &line)
}
/// Notes how it ended.
pub fn finish(folder: &Path, key: &str, made: bool) -> Result<(), String> { add(folder, &json!({ "key": key, "made": made })) }

/// Newest first. Changes that were not made are left out. Lines that cannot be read are skipped.
pub fn load(folder: &Path) -> Vec<Entry> {
    let text = std::fs::read(folder.join(FILE)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let (mut entries, mut ends) = (Vec::new(), HashMap::new());
    for line in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        if let (Some(key), Some(made)) = (line["key"].as_str(), line["made"].as_bool()) { ends.insert(key.to_string(), made); }
        else if let Some(entry) = Entry::read(&line) { entries.push(entry); }
    }
    entries.retain(|e| ends.get(&e.key) != Some(&false));
    for e in &mut entries { e.certain = ends.contains_key(&e.key); }
    let undone: HashSet<String> = entries.iter().filter(|e| e.certain).filter_map(|e| e.undoes.clone()).collect();
    for e in &mut entries { e.undone = undone.contains(&e.key); }
    entries.reverse();
    entries
}

/// Saves the startup types under a name the person chose. These are kept until the person deletes them.
pub fn keep_snapshot(folder: &Path, name: &str, services: &[Service]) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) { return Err("The name must have 1 to 80 characters.".into()); }
    save_snapshot(folder, services, Some(name), &format!("saved-{}.json", crate::pipe::random()?))
}
/// The names of the snapshot files. Whatever the page asks for must be one of these, so it can never reach another file.
fn snapshot_files(folder: &Path) -> Vec<String> {
    let all = std::fs::read_dir(folder.join(SNAPSHOTS)).into_iter().flatten().flatten();
    all.filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.is_ascii() && (is_automatic(n) || n.starts_with("saved-") && n.ends_with(".json"))).collect()
}
fn snapshot_file(folder: &Path, key: &str) -> Result<PathBuf, String> {
    if snapshot_files(folder).iter().any(|n| n == key) { Ok(folder.join(SNAPSHOTS).join(key)) } else { Err("This snapshot no longer exists.".into()) }
}
/// One snapshot. Startup types that cannot be read are left out.
pub fn read_snapshot(folder: &Path, key: &str) -> Result<Value, String> {
    let file = snapshot_file(folder, key)?;
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let all = saved["services"].as_object().ok_or("This snapshot is damaged.")?;
    let services: Map<String, Value> = all.iter().filter_map(|(id, s)| Some((id.clone(), Setting::parse("startup", s)?.to_json()))).collect();
    // Older ones do not hold their time.
    let changed = || Some(std::fs::metadata(&file).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs());
    let time = saved["time"].as_u64().or_else(changed).unwrap_or(0);
    Ok(json!({ "key": key, "name": saved["name"].as_str(), "time": time, "services": services }))
}
/// All of them, newest first. Damaged ones are left out.
pub fn snapshots(folder: &Path) -> Value {
    let mut all: Vec<Value> = snapshot_files(folder).iter().filter_map(|key| read_snapshot(folder, key).ok()).collect();
    for s in &mut all { s["count"] = json!(s["services"].as_object().map_or(0, Map::len)); if let Some(s) = s.as_object_mut() { s.remove("services"); } }
    all.sort_by_key(|s| std::cmp::Reverse(s["time"].as_u64()));
    Value::Array(all)
}
pub fn delete_snapshot(folder: &Path, key: &str) -> Result<(), String> { std::fs::remove_file(snapshot_file(folder, key)?).map_err(|e| e.to_string()) }

/// Saves the startup type of every service. Keeps the newest 20 of these files and leaves all others alone.
pub fn snapshot(folder: &Path, services: &[Service]) -> Result<(), String> {
    let t = unsafe { GetLocalTime() };
    save_snapshot(folder, services, None, &format!("auto-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}.json", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds))
}
fn is_automatic(name: &str) -> bool {
    name.len() == 29 && name.starts_with("auto-") && name.ends_with(".json") && name[5..24].char_indices().all(|(i, c)| if i == 8 || i == 15 { c == '-' } else { c.is_ascii_digit() })
}
fn save_snapshot(folder: &Path, services: &[Service], title: Option<&str>, name: &str) -> Result<(), String> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let folder = folder.join(SNAPSHOTS);
    let all: Map<String, Value> = services.iter().filter(|s| !s.per_user).filter_map(|s| Some((s.id.clone(), Setting::Startup(Startup { start: s.start?, delayed: s.delayed }).to_json()))).collect();
    let save = || {
        std::fs::create_dir_all(&folder)?;
        let mut file = std::fs::File::create(folder.join(name))?;
        file.write_all(json!({ "name": title, "time": time, "services": all }).to_string().as_bytes())?;
        file.sync_data()
    };
    // Half a file would be of no use, and nobody would see it in the app.
    if let Err(e) = save() { let _ = std::fs::remove_file(folder.join(name)); return Err(e.to_string()); }
    let mut old: Vec<String> = std::fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|f| f.file_name().into_string().ok()).filter(|n| n.is_ascii() && is_automatic(n)).collect();
    old.sort();
    for name in old.iter().rev().skip(KEEP) { let _ = std::fs::remove_file(folder.join(name)); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Start;

    const MANUAL: Startup = Startup { start: Start::Manual, delayed: false };
    const LATER: Startup = Startup { start: Start::Automatic, delayed: true };
    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder { let f = std::env::temp_dir().join(format!("services-app-history-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&f); std::fs::create_dir_all(&f).unwrap(); Folder(f) }
    }
    impl Drop for Folder { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn entry(id: &str) -> Entry { Entry::new(id, "A \"name\"\nİ", Setting::Startup(MANUAL), Setting::Startup(LATER), None).unwrap() }
    fn ids(f: &Folder) -> Vec<String> { load(&f.0).into_iter().map(|e| e.id).collect() }

    #[test]
    fn entries_come_back_newest_first() {
        let f = Folder::new("order");
        assert!(load(&f.0).is_empty(), "no file yet");
        let (a, b) = (entry("a"), entry("b"));
        for e in [&a, &b] { begin(&f.0, e).unwrap(); finish(&f.0, &e.key, true).unwrap(); }
        assert_eq!(load(&f.0), [Entry { certain: true, ..b }, Entry { certain: true, ..a }]);
    }
    #[test]
    fn lines_from_step_2_still_load() {
        let f = Folder::new("before");
        std::fs::write(f.0.join(FILE), concat!(r#"{"id":"a","key":"k1","name":"A","new":{"delayed":false,"start":"Disabled"},"old":{"delayed":true,"start":"Automatic"},"time":5,"undoes":null}"#, "\n\n", r#"{"key":"k1","made":true}"#, "\n")).unwrap();
        let all = load(&f.0);
        assert_eq!((all.len(), &all[0].old, all[0].certain), (1, &Setting::Startup(LATER), true));
    }
    #[test]
    fn all_kinds_come_back() {
        use crate::setting::{Login, Recovery, Step};
        let f = Folder::new("kinds");
        let login = |a: &str| Setting::Login(Login { account: a.into(), desktop: false });
        let recovery = |ms| Setting::Recovery(Recovery { reset: 9, steps: vec![(Step::Restart, ms)], ..Default::default() });
        let all = [Entry::new("a", "A", login("LocalSystem"), login(r".\Ann"), None).unwrap(), Entry::new("b", "B", recovery(1), recovery(1500), None).unwrap(), entry("c")];
        for e in &all { begin(&f.0, e).unwrap(); }
        let mut back = load(&f.0);
        back.reverse();
        assert_eq!(back, all);
        assert_eq!(all.each_ref().map(|e| e.to_json()["kind"].clone()), ["account", "recovery", "startup"]);
    }
    #[test]
    fn changes_that_were_not_made_are_left_out_and_unfinished_ones_are_kept() {
        let f = Folder::new("ends");
        let (a, b) = (entry("a"), entry("b"));
        begin(&f.0, &a).unwrap(); begin(&f.0, &b).unwrap();
        finish(&f.0, &a.key, false).unwrap();
        let all = load(&f.0);
        assert_eq!((all.len(), all[0].id.as_str(), all[0].certain), (1, "b", false));
    }
    #[test]
    fn broken_lines_do_not_hide_later_ones() {
        let f = Folder::new("broken");
        begin(&f.0, &entry("a")).unwrap();
        std::fs::OpenOptions::new().append(true).open(f.0.join(FILE)).unwrap().write_all(b"{\"key\":\"cut of\xff").unwrap();
        begin(&f.0, &entry("b")).unwrap();
        assert_eq!(ids(&f), ["b", "a"]);
    }
    #[test]
    fn two_writers_lose_nothing() {
        let f = Folder::new("two");
        std::thread::scope(|s| for _ in 0..2 { s.spawn(|| for _ in 0..50 { begin(&f.0, &entry("x")).unwrap(); }); });
        assert_eq!(load(&f.0).len(), 100);
    }
    #[test]
    fn an_undo_marks_the_first_entry() {
        let f = Folder::new("undo");
        let a = entry("a");
        let back = Entry::new("a", "A", a.new.clone(), a.old.clone(), Some(a.key.clone())).unwrap();
        for e in [&a, &back] { begin(&f.0, e).unwrap(); }
        assert!(!load(&f.0)[1].undone, "not before it is certain");
        finish(&f.0, &back.key, true).unwrap();
        let all = load(&f.0);
        assert!(all[1].undone && !all[0].undone);
    }
    #[test]
    fn a_folder_that_cannot_be_written_is_an_error() {
        assert!(begin(Path::new(r"C:\no\such\folder"), &entry("a")).is_err());
        assert!(snapshot(Path::new("C:\\bad\0name"), &[]).is_err());
    }
    fn two() -> [Service; 3] {
        let s = |id: &str, per_user| Service { id: id.into(), start: Some(Start::Automatic), delayed: true, per_user, ..Default::default() };
        [s("a", false), s("b", false), s("CDPUserSvc_1a2b3", true)]
    }
    #[test]
    fn a_named_snapshot_comes_back_and_can_be_deleted() {
        let f = Folder::new("named");
        assert_eq!(snapshots(&f.0), json!([]), "no folder yet");
        keep_snapshot(&f.0, "  Clean \"install\" İ  ", &two()).unwrap();
        let list = snapshots(&f.0);
        let one = &list[0];
        assert_eq!((&one["name"], &one["count"], list.as_array().unwrap().len()), (&json!("Clean \"install\" İ"), &json!(2), 1), "{list}");
        assert!(one["time"].as_u64().unwrap() > 1_700_000_000);
        let key = one["key"].as_str().unwrap();
        // Services that Windows makes for each user get another name at each sign-in.
        assert_eq!(read_snapshot(&f.0, key).unwrap()["services"], json!({ "a": LATER_JSON(), "b": LATER_JSON() }));
        delete_snapshot(&f.0, key).unwrap();
        assert_eq!(snapshots(&f.0), json!([]));
    }
    #[allow(non_snake_case)]
    fn LATER_JSON() -> Value { Setting::Startup(LATER).to_json() }
    #[test]
    fn automatic_ones_of_earlier_versions_are_listed_newest_first() {
        let f = Folder::new("older");
        std::fs::create_dir_all(f.0.join(SNAPSHOTS)).unwrap();
        let put = |name: &str, text: &str| std::fs::write(f.0.join(SNAPSHOTS).join(name), text).unwrap();
        put("auto-20260101-000000-000.json", r#"{"services":{"a":{"start":"Manual","delayed":false},"b":{"start":"Nonsense"}}}"#);
        put("saved-1.json", r#"{"name":"Mine","time":9999999999,"services":{"a":{"start":"Manual","delayed":false}}}"#);
        put("saved-2.json", "cut of"); put("notes.txt", "x"); put("auto-20260101-000000-001.json", r#"{"no":1}"#);
        let list = snapshots(&f.0);
        let keys: Vec<_> = list.as_array().unwrap().iter().map(|s| (s["key"].as_str().unwrap(), &s["name"])).collect();
        assert_eq!(keys, [("saved-1.json", &json!("Mine")), ("auto-20260101-000000-000.json", &Value::Null)]);
        assert_eq!(read_snapshot(&f.0, "auto-20260101-000000-000.json").unwrap()["services"], json!({ "a": Setting::Startup(MANUAL).to_json() }), "what cannot be read is left out");
    }
    #[test]
    fn only_files_in_the_folder_can_be_read_or_deleted() {
        let f = Folder::new("outside");
        keep_snapshot(&f.0, "x", &two()).unwrap();
        std::fs::write(f.0.join("secret.json"), r#"{"services":{}}"#).unwrap();
        let notes = f.0.join(SNAPSHOTS).join("notes.txt");
        std::fs::write(&notes, "x").unwrap();
        for bad in ["../secret.json", r"..\secret.json", "", ".", "nope.json", "notes.txt", f.0.join("secret.json").to_str().unwrap()] {
            assert!(read_snapshot(&f.0, bad).is_err() && delete_snapshot(&f.0, bad).is_err(), "{bad}");
        }
        assert!(f.0.join("secret.json").exists() && notes.exists());
    }
    #[test]
    fn a_snapshot_needs_a_name() {
        let f = Folder::new("names");
        for bad in ["", "   ", "a\nb", &"x".repeat(81)] { assert!(keep_snapshot(&f.0, bad, &two()).is_err(), "{bad:?}"); }
        keep_snapshot(&f.0, &"İ".repeat(80), &two()).unwrap();
        assert_eq!(snapshots(&f.0).as_array().unwrap().len(), 1);
    }
    #[test]
    fn snapshots_hold_every_startup_type_and_only_old_automatic_ones_go() {
        let f = Folder::new("snapshots");
        std::fs::create_dir_all(f.0.join(SNAPSHOTS)).unwrap();
        for other in ["mine.json", "auto-notes.json"] { std::fs::write(f.0.join(SNAPSHOTS).join(other), "x").unwrap(); }
        let services = [Service { id: "a".into(), start: Some(Start::Automatic), delayed: true, ..Default::default() }, Service { id: "b".into(), ..Default::default() }];
        for i in 0..23 { save_snapshot(&f.0, &services, None, &format!("auto-20270101-0000{i:02}-000.json")).unwrap(); }
        let mut names: Vec<String> = std::fs::read_dir(f.0.join(SNAPSHOTS)).unwrap().map(|n| n.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!((names.len(), names[0].as_str()), (22, "auto-20270101-000003-000.json"));
        assert!(names.contains(&"mine.json".into()) && names.contains(&"auto-notes.json".into()));
        let saved: Value = serde_json::from_slice(&std::fs::read(f.0.join(SNAPSHOTS).join(&names[0])).unwrap()).unwrap();
        assert_eq!(saved["services"], json!({ "a": { "start": "Automatic", "delayed": true } }));
        snapshot(&f.0, &services).unwrap();
        assert!(std::fs::read_dir(f.0.join(SNAPSHOTS)).unwrap().flatten().any(|n| !n.file_name().to_string_lossy().starts_with("auto-20270101-0000") && is_automatic(&n.file_name().to_string_lossy())));
    }
}
