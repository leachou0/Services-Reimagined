//! The commands "svc" and "service.msc" for the Run box of Windows. They are entries of this person only, so they need no admin rights.
//! "services.msc" itself cannot be had this way: Windows always takes its own file first.

use serde_json::{Value, json};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyW, RegEnumKeyExW, RegGetValueW, RegSetKeyValueW};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result};

const ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
/// Windows adds ".exe" to a word without an ending, so "svc" is stored like this.
const NAMES: [&str; 2] = ["svc.exe", "service.msc"];

fn read(key: &str) -> Option<String> { read_in(HKEY_CURRENT_USER, key) }
fn read_in(hive: HKEY, key: &str) -> Option<String> {
    let mut text = vec![0u16; 4096];
    let mut size = (text.len() * 2) as u32;
    unsafe { RegGetValueW(hive, &HSTRING::from(key), None, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    text.split(|&c| c == 0).next().map(String::from_utf16_lossy)
}
fn write(key: &str, value: &str) -> Result<()> {
    let data: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), PCWSTR::null(), REG_SZ.0, Some(data.as_ptr().cast()), (data.len() * 2) as u32) }.ok()
}
/// Only a key without others below it can be removed this way.
fn remove(key: &str) -> Result<()> { unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)) }.ok() }

/// The same program, maybe in another folder.
fn ours(value: &str, exe: &str) -> bool {
    let name = |p: &str| p.trim_matches('"').rsplit('\\').next().unwrap_or("").to_lowercase();
    name(value) == name(exe)
}
fn state(root: &str, exe: &str) -> Value {
    let (mut here, mut taken) = (0, Vec::new());
    for name in NAMES {
        match read(&format!(r"{root}\{name}")) {
            Some(v) if v.eq_ignore_ascii_case(exe) => here += 1,
            Some(v) if !ours(&v, exe) => taken.push(name.trim_end_matches(".exe")),
            _ => {}
        }
    }
    json!({ "on": here > 0 && here + taken.len() == NAMES.len(), "taken": taken })
}
/// What belongs to another program stays as it is.
fn set(root: &str, exe: &str, on: bool) -> Result<()> {
    for name in NAMES {
        let key = format!(r"{root}\{name}");
        match read(&key) {
            Some(v) if !ours(&v, exe) => {}
            None if !on => {}
            _ => if on { write(&key, exe)? } else { remove(&key)? },
        }
    }
    Ok(())
}
/// Removes the commands that open exactly this file, for every signed-in person. For the part of the setup that has admin rights.
pub fn forget(hive: HKEY, exe: &str) -> Result<()> {
    for person in below(hive) { forget_in(hive, &format!(r"{person}\{ROOT}"), exe)?; }
    Ok(())
}
fn below(hive: HKEY) -> Vec<String> {
    (0..).map_while(|i| {
        let (mut name, mut size) = ([0u16; 256], 256);
        unsafe { RegEnumKeyExW(hive, i, Some(PWSTR(name.as_mut_ptr())), &mut size, None, None, None, None) }.is_ok().then(|| String::from_utf16_lossy(&name[..size as usize]))
    }).collect()
}
fn forget_in(hive: HKEY, root: &str, exe: &str) -> Result<()> {
    for name in NAMES {
        let key = format!(r"{root}\{name}");
        if read_in(hive, &key).is_some_and(|v| v.trim_matches('"').eq_ignore_ascii_case(exe)) { unsafe { RegDeleteKeyW(hive, &HSTRING::from(&key)) }.ok()?; }
    }
    Ok(())
}
/// Changes them if asked to, and says how they stand.
pub fn answer(on: Option<bool>) -> Value {
    let exe = match std::env::current_exe() { Ok(e) => e.to_string_lossy().into_owned(), Err(e) => return json!({ "on": false, "taken": [], "problem": e.to_string() }) };
    let done = on.map_or(Ok(()), |on| set(ROOT, &exe, on));
    let mut state = state(ROOT, &exe);
    if let Err(e) = done { state["problem"] = json!(e.message()); }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    struct Root(String);
    impl Root { fn new(name: &str) -> Root { Root(format!(r"Software\ServicesAppTest-{}-{name}", std::process::id())) } }
    impl Drop for Root { fn drop(&mut self) { for n in NAMES { let _ = remove(&format!(r"{}\{n}", self.0)); } let _ = remove(&self.0); } }
    const EXE: &str = r"C:\Program Files\İ x\App.exe";
    #[test]
    fn they_are_off_until_turned_on_and_leave_nothing_behind() {
        let r = Root::new("switch");
        assert_eq!(state(&r.0, EXE), json!({ "on": false, "taken": [] }));
        set(&r.0, EXE, true).unwrap();
        assert_eq!(state(&r.0, EXE), json!({ "on": true, "taken": [] }));
        for n in NAMES { assert_eq!(read(&format!(r"{}\{n}", r.0)).as_deref(), Some(EXE)); }
        set(&r.0, EXE, false).unwrap();
        assert_eq!(state(&r.0, EXE), json!({ "on": false, "taken": [] }));
        set(&r.0, EXE, false).unwrap();
    }
    #[test]
    fn a_command_of_another_program_is_never_touched() {
        let r = Root::new("taken");
        let svc = format!(r"{}\svc.exe", r.0);
        write(&svc, r"C:\other\tool.exe").unwrap();
        set(&r.0, EXE, true).unwrap();
        assert_eq!(state(&r.0, EXE), json!({ "on": true, "taken": ["svc"] }));
        set(&r.0, EXE, false).unwrap();
        assert_eq!((read(&svc).as_deref(), state(&r.0, EXE)), (Some(r"C:\other\tool.exe"), json!({ "on": false, "taken": ["svc"] })));
    }
    #[test]
    fn removing_the_app_takes_only_what_opens_that_very_file() {
        let r = Root::new("forget");
        set(&r.0, r"D:\portable\app.exe", true).unwrap();
        forget_in(HKEY_CURRENT_USER, &r.0, EXE).unwrap();
        assert_eq!(state(&r.0, r"D:\portable\app.exe")["on"], true, "another copy of the app keeps them");
        set(&r.0, EXE, true).unwrap();
        forget_in(HKEY_CURRENT_USER, &r.0, &EXE.replace("App", "aPP")).unwrap();
        for n in NAMES { assert_eq!(read(&format!(r"{}\{n}", r.0)), None); }
        assert!(below(windows::Win32::System::Registry::HKEY_USERS).iter().any(|p| p.starts_with("S-1-5-21-")), "signed-in people are found");
    }
    #[test]
    fn after_the_app_moved_they_are_off_and_can_be_turned_on_again() {
        let r = Root::new("moved");
        set(&r.0, r"D:\old\app.EXE", true).unwrap();
        assert_eq!(state(&r.0, EXE), json!({ "on": false, "taken": [] }));
        set(&r.0, EXE, true).unwrap();
        assert_eq!(state(&r.0, EXE)["on"], true);
    }
}
