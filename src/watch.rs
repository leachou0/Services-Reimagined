//! Keeps the list current while the window is open.
//!
//! This looks once a second instead of subscribing to each service. A subscription needs an open handle, and Windows
//! does not finish deleting a service while any program holds one. Only watching must never get in the way of that.
use crate::reader::{self, Detail, Service, State};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Change { pub changed: Vec<State>, pub added: Vec<String>, pub removed: Vec<String> }
impl Change {
    pub fn is_empty(&self) -> bool { self.changed.is_empty() && self.added.is_empty() && self.removed.is_empty() }
    pub fn to_json(&self) -> Value {
        json!({ "changed": self.changed.iter().map(State::to_json).collect::<Vec<_>>(), "added": self.added, "removed": self.removed })
    }
}
pub fn diff(old: &[State], new: &[State]) -> Change {
    let mut before: HashMap<&str, &State> = old.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut out = Change::default();
    for s in new {
        match before.remove(s.id.as_str()) {
            None => out.added.push(s.id.clone()),
            Some(was) if was != s => out.changed.push(s.clone()),
            _ => {}
        }
    }
    out.removed = old.iter().filter(|s| before.contains_key(s.id.as_str())).map(|s| s.id.clone()).collect();
    out
}
/// What the page or a finished action asks of the thread that keeps the list.
#[derive(Clone, Copy)]
pub enum Job { Look, Reload { fully: bool }, /** Everything, but the page does not say so. */ Details }
/// Where the facts come from. Tests use their own.
pub trait Source {
    fn list(&self) -> Result<Vec<Service>, String>;
    fn states(&self) -> Result<Vec<State>, String>;
    fn details(&self, services: &[Service]) -> HashMap<String, Detail>;
}
pub struct Windows;
impl Source for Windows {
    fn list(&self) -> Result<Vec<Service>, String> { reader::list() }
    fn states(&self) -> Result<Vec<State>, String> { reader::states() }
    fn details(&self, services: &[Service]) -> HashMap<String, Detail> { reader::details(services) }
}
pub fn services_json(list: &[Service]) -> Value { list.iter().map(Service::to_json).collect() }
pub fn details_json(details: &HashMap<String, Detail>) -> Value { Value::Object(details.iter().map(|(id, d)| (id.clone(), d.to_json())).collect()) }

/// A page function and what to call it with.
pub type Message = (&'static str, Value);

/// Holds what the page shows. Reloads and small changes both go through here, one after the other. Each compares with
/// what was sent last, so an older answer can never stay on top of a newer one.
pub struct Keeper<S: Source> { source: S, pub services: Vec<Service>, pub details: HashMap<String, Detail> }
impl<S: Source> Keeper<S> {
    pub fn new(source: S, services: Vec<Service>, details: HashMap<String, Detail>) -> Self { Keeper { source, services, details } }

    /// Looks for changes since the last answer.
    pub fn tick(&mut self) -> Vec<Message> {
        let Ok(new) = self.source.states() else { return Vec::new() };
        let old: Vec<State> = self.services.iter().map(|s| State { id: s.id.clone(), state: s.state.clone(), pid: s.pid, can_stop: s.can_stop, can_pause: s.can_pause }).collect();
        let change = diff(&old, &new);
        if change.is_empty() { return Vec::new(); }
        self.services.retain(|s| !change.removed.contains(&s.id));
        for id in &change.removed { self.details.remove(id); }
        for c in &change.changed { if let Some(s) = self.services.iter_mut().find(|s| s.id == c.id) { s.state = c.state.clone(); s.pid = c.pid; s.can_stop = c.can_stop; s.can_pause = c.can_pause; } }
        let mut out = vec![("onChange", change.to_json())];
        // If this fails, the new ones are still missing here, so the next look finds them again.
        if !change.added.is_empty() && let Ok(all) = self.source.list() {
            let added: Vec<Service> = all.into_iter().filter(|s| change.added.contains(&s.id)).collect();
            let details = self.source.details(&added);
            out.push(("onAdded", json!({ "services": services_json(&added), "details": details_json(&details) })));
            self.services.extend(added);
            self.details.extend(details);
        }
        out
    }
    /// Reads everything again after a change that only shows in the details.
    pub fn reread(&mut self) -> Result<Message, String> {
        let (function, mut message) = self.reload(true)?;
        message["fully"] = json!(false);
        Ok((function, message))
    }
    /// Reads the list again. `fully` also reads all details, otherwise only those of new or changed services.
    pub fn reload(&mut self, fully: bool) -> Result<Message, String> {
        let list = self.source.list()?;
        let paths: HashMap<&str, &str> = self.services.iter().map(|s| (s.id.as_str(), s.path.as_str())).collect();
        let needed: Vec<Service> = list.iter().filter(|s| fully || paths.get(s.id.as_str()) != Some(&s.path.as_str())).cloned().collect();
        let details = self.source.details(&needed);
        let message = ("onReload", json!({ "services": services_json(&list), "details": details_json(&details), "fully": fully }));
        self.details.retain(|id, _| list.iter().any(|s| s.id == *id));
        self.details.extend(details);
        self.services = list;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(id: &str, state: &str, pid: u32) -> State { State { id: id.into(), state: state.into(), pid, ..Default::default() } }
    #[test]
    fn same_count_but_other_services_is_noticed() {
        let c = diff(&[s("a", "Running", 1), s("b", "Stopped", 0)], &[s("a", "Running", 1), s("c", "Stopped", 0)]);
        assert_eq!((c.added, c.removed, c.changed.len()), (vec!["c".to_string()], vec!["b".to_string()], 0));
    }
    #[test]
    fn a_restart_between_looks_is_noticed_by_its_pid() {
        assert_eq!(diff(&[s("a", "Running", 1)], &[s("a", "Running", 2)]).changed.len(), 1);
    }
    #[test]
    fn a_service_that_starts_to_accept_stop_is_a_change() {
        let (a, mut b) = (s("a", "Running", 1), s("a", "Running", 1));
        b.can_stop = true;
        assert_eq!(diff(&[a], std::slice::from_ref(&b)).changed.len(), 1);
        let mut k = keeper(vec![s("a", "Running", 1)]);
        *k.source.now.borrow_mut() = vec![b];
        k.tick();
        assert!(k.services[0].can_stop);
        assert!(k.tick().is_empty());
    }
    /// Answers from a script: what the services are at each moment.
    struct Fake { now: std::cell::RefCell<Vec<State>>, during_details: std::cell::RefCell<Option<Vec<State>>> }
    impl Source for Fake {
        fn list(&self) -> Result<Vec<Service>, String> { Ok(self.now.borrow().iter().map(|s| Service { id: s.id.clone(), state: s.state.clone(), pid: s.pid, can_stop: s.can_stop, can_pause: s.can_pause, ..Default::default() }).collect()) }
        fn states(&self) -> Result<Vec<State>, String> { Ok(self.now.borrow().clone()) }
        fn details(&self, all: &[Service]) -> HashMap<String, Detail> {
            if let Some(next) = self.during_details.borrow_mut().take() { *self.now.borrow_mut() = next; }
            all.iter().map(|s| (s.id.clone(), Detail::default())).collect()
        }
    }
    fn keeper(first: Vec<State>) -> Keeper<Fake> {
        let source = Fake { now: first.into(), during_details: None.into() };
        let services = source.list().unwrap();
        let details = source.details(&services);
        Keeper::new(source, services, details)
    }
    #[test]
    fn a_change_during_a_reload_is_sent_right_after() {
        let mut k = keeper(vec![s("a", "Running", 1), s("b", "Stopped", 0)]);
        *k.source.during_details.borrow_mut() = Some(vec![s("a", "Stopped", 0), s("c", "Running", 3)]);
        k.reload(true).unwrap();
        let sent = k.tick();
        assert!(sent.iter().any(|(f, v)| *f == "onChange" && v["changed"][0]["id"] == "a" && v["changed"][0]["state"] == "Stopped" && v["removed"][0] == "b"));
        assert!(sent.iter().any(|(f, v)| *f == "onAdded" && v["services"][0]["id"] == "c"));
        assert_eq!(k.services.iter().map(|s| (s.id.as_str(), s.state.as_str())).collect::<Vec<_>>(), [("a", "Stopped"), ("c", "Running")]);
        assert!(k.tick().is_empty());
    }
    #[test]
    fn a_failed_first_read_heals_by_itself() {
        let mut k = keeper(vec![]);
        *k.source.now.borrow_mut() = vec![s("a", "Running", 1)];
        assert!(k.tick().iter().any(|(f, v)| *f == "onAdded" && v["services"][0]["id"] == "a"));
    }
    #[test]
    fn a_quick_reload_reads_details_only_where_needed() {
        let mut k = keeper(vec![s("a", "Running", 1)]);
        *k.source.now.borrow_mut() = vec![s("a", "Running", 1), s("b", "Running", 2)];
        let (_, sent) = k.reload(false).unwrap();
        assert_eq!(sent["details"].as_object().unwrap().keys().collect::<Vec<_>>(), ["b"]);
    }
    #[test]
    fn details_can_be_read_again_without_saying_so() {
        let mut k = keeper(vec![s("a", "Running", 1)]);
        let (_, sent) = k.reread().unwrap();
        assert_eq!((sent["details"].as_object().unwrap().len(), &sent["fully"]), (1, &json!(false)));
    }
    #[test]
    fn nothing_new_is_empty() { assert!(diff(&[s("a", "Running", 1)], &[s("a", "Running", 1)]).is_empty()); }
}
