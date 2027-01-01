//! Keeps the list current while the window is open.
//!
//! This looks once a second instead of subscribing to each service. A subscription needs an open handle, and Windows
//! does not finish deleting a service while any program holds one. Only watching must never get in the way of that.
use crate::reader::{self, State};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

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
/// Calls `send` with every change after `first`. Rests while `resting` is set, such as when the window is minimized.
pub fn start(first: Vec<State>, resting: Arc<AtomicBool>, send: impl Fn(Change) + Send + 'static) {
    std::thread::spawn(move || {
        let mut last = first;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if resting.load(Ordering::Relaxed) { continue; }
            let Ok(now) = reader::states() else { continue };
            let change = diff(&last, &now);
            last = now;
            if !change.is_empty() { send(change); }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(id: &str, state: &str, pid: u32) -> State { State { id: id.into(), state: state.into(), pid } }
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
    fn nothing_new_is_empty() { assert!(diff(&[s("a", "Running", 1)], &[s("a", "Running", 1)]).is_empty()); }
}
