//! Tools for checking the app: what the reader sees, and how long a start takes.
use crate::reader;
use serde_json::{Map, Value, json};
use std::io::Write;

/// Prints everything the reader sees, for tools/compare.ps1.
pub fn dump() {
    let out = match reader::list() {
        Ok(list) => {
            let details: Map<String, Value> = reader::details(&list).iter().map(|(id, d)| (id.clone(), d.to_json())).collect();
            json!({ "list": list.iter().map(|s| s.to_json()).collect::<Vec<_>>(), "details": details })
        }
        Err(e) => json!({ "error": e }),
    };
    let _ = std::io::stdout().write_all(out.to_string().as_bytes());
}
