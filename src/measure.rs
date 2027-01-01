//! Tools for checking the app: what the reader sees, and how long a start takes.
use crate::reader;
use serde_json::{Map, Value, json};
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::sync::Mutex;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

static MARKS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());

/// Milliseconds since Windows created this process.
fn age() -> f64 {
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 10_000.0;
    let (mut born, mut a, mut b, mut c) = Default::default();
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut born, &mut a, &mut b, &mut c);
        ticks(GetSystemTimePreciseAsFileTime()) - ticks(born)
    }
}
/// Notes when a step of the start was reached.
pub fn mark(name: &str) {
    if let Ok(mut marks) = MARKS.lock() && marks.len() < 50 { marks.push((name.into(), age())); }
}
/// A value other programs cannot guess, new for each page.
pub fn nonce() -> String { (0..2).map(|i| format!("{:016x}", RandomState::new().hash_one((i, age().to_bits())))).collect() }

pub fn save(file: &str, page: &Value) {
    let marks: Map<String, Value> = MARKS.lock().map(|m| m.iter().map(|(n, t)| (n.clone(), json!(t.round()))).collect()).unwrap_or_default();
    let _ = std::fs::write(file, json!({ "marks": marks, "page": page }).to_string());
}
/// Windows may stop drawing a covered window. A measurement never waits forever for that.
pub fn give_up_later() {
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(20)); std::process::exit(1); });
}

/// Prints everything the reader sees, for tools/compare.ps1.
pub fn dump() {
    let out = match reader::list() {
        Ok(list) => {
            let details = reader::details(&list);
            let began = std::time::Instant::now();
            let files: Vec<String> = details.values().map(|d| d.file.clone()).collect();
            let signatures = crate::trust::Checked::default().update(&files, false, crate::trust::check);
            // As a list: PowerShell cannot read names that differ only in case.
            let signatures: Vec<Value> = signatures.iter().flat_map(|s| s.as_object()).flatten().map(|(file, s)| json!({ "file": file, "is": s })).collect();
            let took = began.elapsed().as_millis() as u64;
            let details: Map<String, Value> = details.iter().map(|(id, d)| (id.clone(), d.to_json())).collect();
            json!({ "signatures": signatures, "signatures_ms": took, "list": list.iter().map(|s| s.to_json()).collect::<Vec<_>>(), "details": details })
        }
        Err(e) => json!({ "error": e }),
    };
    let _ = std::io::stdout().write_all(out.to_string().as_bytes());
}
