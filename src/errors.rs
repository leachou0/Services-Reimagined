//! Recent problems of one service, from Windows' own event log. Needs no admin rights.
use serde_json::{Value, json};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::EventLog::*;
use windows::core::{HSTRING, w};

/// The newest this many are shown.
const MOST: usize = 5;

/// One entry of the service manager. `values` are the parts of its message, in the order of that message.
#[derive(Clone, Debug, Default, PartialEq)]
struct Found { code: u32, level: u8, /** Milliseconds since 1970. */ time: u64, values: Vec<String>, /** The service's own name, which most entries carry beside the message. */ id: String }

/// Whether an entry is about this service. Never goes by the text, which is in the person's language.
fn is_about(e: &Found, id: &str, name: &str) -> bool {
    let same = |a: &str, b: &str| !a.is_empty() && a.to_lowercase() == b.to_lowercase();
    if !e.id.is_empty() { return same(&e.id, id); }
    // Other services and accounts can be in the message too, so the place counts.
    let at = match e.code { 7009 | 7011 => 1, 7032 => 2, _ => 0 };
    e.values.get(at).is_some_and(|v| same(v, name) || same(v, id))
}
/// Stored as "Name/4" or "Name", in two bytes for each letter.
fn name_in(data: &[u8]) -> String {
    let wide: Vec<u16> = data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&c| c != 0 && c != '/' as u16).collect();
    String::from_utf16_lossy(&wide)
}

struct Handle(EVT_HANDLE);
impl Drop for Handle { fn drop(&mut self) { let _ = unsafe { EvtClose(self.0) }; } }

/// The values of an entry, as Windows hands them out. They point into the buffer.
fn values<T>(context: &Handle, entry: &Handle, buffer: &mut Vec<u64>, read: impl FnOnce(&[EVT_VARIANT]) -> T) -> Option<T> {
    let (mut used, mut count) = (0, 0);
    let mut ask = |buffer: &mut Vec<u64>, used: &mut u32| unsafe { EvtRender(Some(context.0), entry.0, EvtRenderEventValues.0, (buffer.len() * 8) as u32, Some(buffer.as_mut_ptr().cast()), used, &mut count) };
    let mut done = ask(buffer, &mut used);
    if done.as_ref().is_err_and(|e| e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult()) { buffer.resize(used as usize / 8 + 1, 0); done = ask(buffer, &mut used); }
    done.ok()?;
    Some(read(unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<EVT_VARIANT>(), count as usize) }))
}
/// Gives every error and warning of the service manager to `visit`, newest first, until that returns false.
fn scan(mut visit: impl FnMut(Found, &Handle) -> bool) -> Result<(), String> {
    let why = |e: windows::core::Error| e.message();
    let query = w!("*[System[Provider[@Name='Service Control Manager'] and (Level=1 or Level=2 or Level=3)]]");
    unsafe {
        let all = Handle(EvtQuery(None, w!("System"), query, EvtQueryChannelPath.0 | EvtQueryReverseDirection.0).map_err(why)?);
        let about = Handle(EvtCreateRenderContext(None, EvtRenderContextSystem.0).map_err(why)?);
        let parts = Handle(EvtCreateRenderContext(None, EvtRenderContextUser.0).map_err(why)?);
        let mut buffer = vec![0u64; 1024];
        loop {
            let (mut next, mut count) = ([0isize; 64], 0);
            match EvtNext(all.0, &mut next, 5000, 0, &mut count) { Ok(()) => {} Err(e) if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() => return Ok(()), Err(e) => return Err(why(e)) }
            let entries: Vec<Handle> = next[..count as usize].iter().map(|h| Handle(EVT_HANDLE(*h))).collect();
            for entry in &entries {
                let Some(mut found) = values(&about, entry, &mut buffer, |v| {
                    let at = |i: EVT_SYSTEM_PROPERTY_ID| v.get(i.0 as usize).filter(|v| v.Type != EvtVarTypeNull.0 as u32).map(|v| v.Anonymous);
                    Some(Found {
                        code: at(EvtSystemEventID)?.UInt16Val.into(), level: at(EvtSystemLevel)?.ByteVal,
                        // Windows counts tenths of a microsecond since 1601.
                        time: (at(EvtSystemTimeCreated)?.FileTimeVal / 10_000).checked_sub(11_644_473_600_000)?, ..Default::default()
                    })
                }).flatten() else { continue };
                values(&parts, entry, &mut buffer, |v| for v in v {
                    if v.Type == EvtVarTypeString.0 as u32 && !v.Anonymous.StringVal.is_null() { found.values.push(v.Anonymous.StringVal.to_hstring().to_string_lossy()); }
                    else if v.Type == EvtVarTypeBinary.0 as u32 && !v.Anonymous.BinaryVal.is_null() { found.id = name_in(std::slice::from_raw_parts(v.Anonymous.BinaryVal, v.Count as usize)); }
                });
                if !visit(found, entry) { return Ok(()); }
            }
        }
    }
}
/// The text of an entry, in the language of Windows.
fn text(source: &Handle, entry: &Handle) -> Option<String> {
    let mut buffer = vec![0u16; 2048];
    loop {
        let mut used = 0;
        match unsafe { EvtFormatMessage(Some(source.0), Some(entry.0), 0, None, EvtFormatMessageEvent.0, Some(&mut buffer), &mut used) } {
            Ok(()) => return Some(String::from_utf16_lossy(buffer.split(|&c| c == 0).next()?).split_whitespace().collect::<Vec<_>>().join(" ")),
            Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && used as usize > buffer.len() => buffer.resize(used as usize, 0),
            Err(_) => return None,
        }
    }
}

/// The newest problems of a service, or why they could not be read.
pub fn recent(id: &str, name: &str) -> Result<Value, String> {
    let source = unsafe { EvtOpenPublisherMetadata(None, &HSTRING::from("Service Control Manager"), None, 0, 0) }.map(Handle).ok();
    let mut out = Vec::new();
    scan(|e, entry| {
        if is_about(&e, id, name) {
            let text = source.as_ref().and_then(|s| text(s, entry)).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("Event {}: {}", e.code, e.values.join(", ")));
            out.push(json!({ "time": e.time, "code": e.code, "warning": e.level == 3, "text": text }));
        }
        out.len() < MOST
    })?;
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(code: u32, values: &[&str], id: &str) -> Found { Found { code, level: 2, time: 1, values: values.iter().map(|v| v.to_string()).collect(), id: id.into() } }

    #[test]
    fn the_service_an_entry_is_about_is_not_always_named_first() {
        let about = |e: &Found| is_about(e, "Spooler", "Print Spooler");
        assert!(about(&e(7023, &["Print Spooler", "%%2"], "")));
        assert!(about(&e(7009, &["30000", "Print Spooler"], "")));
        assert!(about(&e(7011, &["30000", "spooler"], "")), "some entries use the service name");
        assert!(about(&e(7032, &["1056", "Restart", "Print Spooler"], "")));
        assert!(about(&e(7999, &["Print Spooler"], "")), "one that is not known yet");
    }
    #[test]
    fn a_service_that_others_need_is_not_blamed_for_them() {
        let failed = e(7001, &["Fax", "Print Spooler", "%%1058"], "");
        assert!(!is_about(&failed, "Spooler", "Print Spooler"));
        assert!(is_about(&failed, "Fax", "Fax"));
        assert!(!is_about(&e(7038, &["Fax", "Print Spooler", "%%5"], ""), "Spooler", "Print Spooler"), "an account with the same name");
    }
    #[test]
    fn the_name_beside_the_message_decides() {
        // Two services can have the same display name.
        let first = e(7034, &["Updater", "1"], "UpdaterA");
        assert!(is_about(&first, "updatera", "Updater"));
        assert!(!is_about(&first, "UpdaterB", "Updater"));
        assert!(!is_about(&e(7034, &[], ""), "", ""), "nothing matches nothing");
    }
    #[test]
    fn the_name_beside_the_message_ends_before_its_number() {
        let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        assert_eq!(name_in(&wide("Spooler/4\0")), "Spooler");
        assert_eq!(name_in(&wide("Steam Client Service\0\0")), "Steam Client Service");
        assert_eq!(name_in(&[1]), "");
    }
    #[test]
    fn real_entries_are_found_newest_first_with_their_text() {
        let mut all = Vec::new();
        scan(|e, _| { all.push(e); all.len() < 300 }).unwrap();
        assert!(all.is_sorted_by(|a, b| a.time >= b.time) && all.iter().all(|e| (1..=3).contains(&e.level) && e.time > 1_500_000_000_000));
        let Some(newest) = all.iter().find(|e| !e.id.is_empty()) else { return };
        let got = recent(&newest.id, "no such display name").unwrap();
        let got = got.as_array().unwrap();
        assert!((1..=MOST).contains(&got.len()));
        assert_eq!((&got[0]["time"], got[0]["text"].as_str().unwrap().len() > 20), (&json!(newest.time), true), "{}", got[0]);
        assert_eq!(recent("no such service", "no such service' or 1=1"), Ok(json!([])));
    }
}
