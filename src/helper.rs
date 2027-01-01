//! The part that runs with admin rights. It has no window, writes no files and starts no programs.
//! It runs whole jobs, so closing the window cannot leave a restart half done.
//!
//! A panic would end the process in the middle of a job. So nothing here, in jobs.rs or in control.rs may panic.
use crate::control::{self, Control};
use crate::jobs::{self, Act, Command};
use crate::pipe::{self, Link};
use serde_json::json;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// For `--helper <name> <window's process id>`.
pub fn main(name: &str, window: &str) {
    let Ok(window) = window.parse() else { return };
    if let Ok(link) = pipe::connect(name, window) { serve(&link, &control::Windows::new(), Duration::from_secs(600)); }
}

struct Busy { /** Services some job is working on, in small letters. */ ids: Vec<String>, jobs: usize, since: Instant }
fn lock(busy: &Mutex<Busy>) -> MutexGuard<'_, Busy> { busy.lock().unwrap_or_else(|e| e.into_inner()) }

/// Every service this command touches.
fn touched(control: &impl Control, command: &Command) -> Vec<String> {
    let users = if matches!(command.act, Act::Stop { .. } | Act::Restart { .. }) { control.users(&command.id).unwrap_or_default() } else { Vec::new() };
    std::iter::once(&command.id).chain(&users).map(|id| id.to_lowercase()).collect()
}
/// Runs commands until the window closes, something unexpected arrives, or nothing was asked for the time `unused`.
/// Returns only after every job has ended.
pub fn serve(link: &Link, control: &(impl Control + Sync), unused: Duration) {
    let busy = Mutex::new(Busy { ids: Vec::new(), jobs: 0, since: Instant::now() });
    std::thread::scope(|scope| loop {
        let (working, rested) = { let b = lock(&busy); (b.jobs > 0, b.since.elapsed()) };
        if !working && rested >= unused { return; }
        let patience = if working { unused } else { unused - rested };
        let message = match link.receive(Some(patience.max(Duration::from_millis(1)))) { Ok(Some(m)) => m, Ok(None) => continue, Err(_) => return };
        let (Some(n), Some(command)) = (message["n"].as_u64(), jobs::parse(&message)) else { return };
        let mine = touched(control, &command);
        {
            let mut b = lock(&busy);
            if mine.iter().any(|id| b.ids.contains(id)) {
                drop(b);
                let _ = link.send(&json!({ "n": n, "answer": { "kind": "busy" } }));
                continue;
            }
            b.ids.extend(mine.iter().cloned());
            b.jobs += 1;
        }
        let busy = &busy;
        scope.spawn(move || {
            let answer = jobs::run(control, &command, &|| { let _ = link.send(&json!({ "n": n, "slow": true })); });
            {
                let mut b = lock(busy);
                b.ids.retain(|id| !mine.contains(id));
                b.jobs = b.jobs.saturating_sub(1);
                b.since = Instant::now();
            }
            // The window may be gone by now. The job is done either way.
            let _ = link.send(&json!({ "n": n, "answer": answer.to_json() }));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::fake::Fake;
    use crate::pipe::tests::pair;
    use serde_json::Value;

    const LONG: Duration = Duration::from_secs(30);
    fn answer(link: &Link) -> Value { link.receive(Some(Duration::from_secs(5))).unwrap().expect("an answer in time") }
    fn three() -> Fake {
        let mut f = Fake::new(&["a", "b", "c", "x"]).users("a", &["c", "b"]);
        f.pace = 200; // 500 made-up ms take 100 real ones
        f
    }

    #[test]
    fn a_command_is_answered() {
        let ((window, helper), c) = (pair(), three());
        std::thread::scope(|s| {
            s.spawn(|| serve(&helper, &c, LONG));
            window.send(&json!({ "n": 7, "do": "pause", "id": "x", "sure": false })).unwrap();
            let a = answer(&window);
            assert_eq!((&a["n"], &a["answer"]["kind"]), (&json!(7), &json!("done")));
            drop(window);
        });
        assert_eq!(c.calls(), "pause x");
    }
    #[test]
    fn closing_the_window_finishes_the_job() {
        let ((window, helper), c) = (pair(), three());
        std::thread::scope(|s| {
            s.spawn(|| serve(&helper, &c, LONG));
            window.send(&json!({ "n": 1, "do": "restart", "id": "a", "also": ["b", "c"], "sure": false })).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            assert!(!c.calls().contains("start"), "the restart must still be under way");
            drop(window);
        });
        assert_eq!(c.calls(), "stop c, stop b, stop a, start a, start b, start c");
    }
    #[test]
    fn nonsense_ends_the_helper() {
        for bad in [json!("x"), json!({ "n": 1, "do": "delete", "id": "a", "sure": true }), json!({ "do": "pause", "id": "a", "sure": true })] {
            let ((window, helper), c) = (pair(), three());
            window.send(&bad).unwrap();
            serve(&helper, &c, LONG);
            assert_eq!(c.calls(), "");
        }
    }
    #[test]
    fn unused_time_ends_it_but_not_during_a_job() {
        let ((_window, helper), c) = (pair(), three());
        let began = Instant::now();
        serve(&helper, &c, Duration::from_millis(200));
        assert!((200..1500).contains(&(began.elapsed().as_millis() as u64)));

        let ((window, helper), c) = (pair(), three());
        window.send(&json!({ "n": 1, "do": "restart", "id": "a", "also": ["b", "c"], "sure": false })).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| serve(&helper, &c, Duration::from_millis(50)));
            std::thread::sleep(Duration::from_millis(200));
            window.send(&json!({ "n": 2, "do": "pause", "id": "x", "sure": false })).unwrap();
            assert_eq!(answer(&window)["n"], 2, "it still listens while a job runs");
            assert_eq!(answer(&window)["answer"]["kind"], "done");
        });
        assert!(c.calls().ends_with("start c"));
    }
    #[test]
    fn two_jobs_for_the_same_service() {
        let ((window, helper), c) = (pair(), three());
        std::thread::scope(|s| {
            s.spawn(|| serve(&helper, &c, LONG));
            window.send(&json!({ "n": 1, "do": "restart", "id": "a", "also": ["b", "c"], "sure": false })).unwrap();
            window.send(&json!({ "n": 2, "do": "pause", "id": "B", "sure": false })).unwrap();
            window.send(&json!({ "n": 3, "do": "pause", "id": "x", "sure": false })).unwrap();
            let (first, second, third) = (answer(&window), answer(&window), answer(&window));
            assert_eq!((&first["n"], &first["answer"]["kind"]), (&json!(2), &json!("busy")));
            assert_eq!((&second["n"], &second["answer"]["kind"]), (&json!(3), &json!("done")), "others do not wait");
            assert_eq!((&third["n"], &third["answer"]["kind"]), (&json!(1), &json!("done")));
            drop(window);
        });
    }
}
