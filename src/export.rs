//! Saves the list as a file.
use crate::reader::{Detail, Service, Start};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, w};

type Row<'a> = (&'a Service, Option<&'a Detail>);
const COLUMNS: [&str; 8] = ["Name", "Service name", "Status", "Startup type", "PID", "Account", "Path", "Description"];

fn values((s, d): &Row) -> [String; 8] {
    let triggered = d.is_some_and(|d| d.triggers > 0) && s.start != Some(Start::Disabled);
    let start = s.start.map_or("Unavailable".into(), |t| format!("{t:?}{}", if s.delayed { " (delayed)" } else if triggered { " (trigger)" } else { "" }));
    let pid = if s.pid == 0 { String::new() } else { s.pid.to_string() };
    [s.name.clone(), s.id.clone(), s.state.clone(), start, pid, s.account.clone(), s.path.clone(), d.and_then(|d| d.about.clone()).unwrap_or_default()]
}
/// One CSV value. A leading ' stops spreadsheets from running text as a formula.
fn cell(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{value}") } else { value.to_string() };
    if value.contains([',', '"', '\n', '\r']) { format!("\"{}\"", value.replace('"', "\"\"")) } else { value }
}
// Both start with a byte order mark, so Excel and Notepad read every language correctly.
pub fn csv(rows: &[Row]) -> String {
    let lines = rows.iter().map(|r| values(r).iter().map(|v| cell(v)).collect::<Vec<_>>().join(",") + "\r\n");
    format!("\u{feff}{}\r\n{}", COLUMNS.join(","), lines.collect::<String>())
}
pub fn text(rows: &[Row]) -> String {
    let lines = rows.iter().map(|r| values(r).iter().map(|v| v.replace(['\t', '\r', '\n'], " ")).collect::<Vec<_>>().join("\t") + "\r\n");
    format!("\u{feff}{}\r\n{}", COLUMNS.join("\t"), lines.collect::<String>())
}

/// Writes the services with these ids, in this order. Returns how many there were.
pub fn save(file: &Path, as_csv: bool, ids: &[String], services: &[Service], details: &HashMap<String, Detail>) -> Result<usize, String> {
    let by_id: HashMap<&str, &Service> = services.iter().map(|s| (s.id.as_str(), s)).collect();
    let rows: Vec<Row> = ids.iter().filter_map(|id| by_id.get(id.as_str()).map(|s| (*s, details.get(id)))).collect();
    std::fs::write(file, if as_csv { csv(&rows) } else { text(&rows) }).map_err(|e| e.to_string())?;
    Ok(rows.len())
}

/// Asks where to save. None if the person cancels. Blocks, so never call it on the window's thread.
pub fn ask(owner: isize, csv: bool) -> Result<Option<PathBuf>, String> {
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let answer = pick(owner, csv);
        if started { CoUninitialize(); }
        match answer {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) => Err(e.message()),
        }
    }
}
unsafe fn pick(owner: isize, csv: bool) -> windows::core::Result<PathBuf> {
    unsafe {
        let window: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let (kind, name, end) = if csv {
            (COMDLG_FILTERSPEC { pszName: w!("CSV, for spreadsheets"), pszSpec: w!("*.csv") }, w!("services.csv"), w!("csv"))
        } else {
            (COMDLG_FILTERSPEC { pszName: w!("Text, separated by tabs"), pszSpec: w!("*.txt") }, w!("services.txt"), w!("txt"))
        };
        window.SetFileTypes(&[kind])?;
        window.SetFileName(name)?;
        window.SetDefaultExtension(end)?;
        window.SetTitle(&HSTRING::from("Export services"))?;
        window.Show(Some(HWND(owner as _)))?;
        let path = window.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let out = PathBuf::from(String::from_utf16_lossy(path.as_wide()));
        CoTaskMemFree(Some(path.0 as _));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_cells_are_safe() {
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\"\nnow"), "\"say \"\"hi\"\"\nnow\"");
        for bad in ["=1+1", "+1", "-1", "@x"] { assert_eq!(cell(bad), format!("'{bad}")); }
    }
    #[test]
    fn csv_starts_with_the_byte_mark_and_headers() {
        assert!(csv(&[]).starts_with("\u{feff}Name,Service name,Status,Startup type,PID,Account,Path,Description\r\n"));
    }
    #[test]
    fn a_disabled_service_never_claims_to_start_by_trigger() {
        let s = Service { start: Some(Start::Disabled), ..Default::default() };
        assert_eq!(values(&(&s, Some(&Detail { triggers: 2, ..Default::default() })))[3], "Disabled");
    }
    #[test]
    fn saved_files_hold_the_asked_rows_in_order() {
        let all = ["a", "b", "c"].map(|id| Service { id: id.into(), name: id.to_uppercase(), ..Default::default() });
        let file = std::env::temp_dir().join(format!("services-app-test-{}.csv", std::process::id()));
        let ids = ["c", "gone", "a"].map(String::from);
        assert_eq!(save(&file, true, &ids, &all, &Default::default()), Ok(2));
        let saved = std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(saved.lines().skip(1).map(|l| &l[..3]).collect::<Vec<_>>(), ["C,c", "A,a"]);
        assert!(save(std::path::Path::new(r"C:\no\such\x.csv"), true, &ids, &all, &Default::default()).is_err());
    }
    #[test]
    fn rows_carry_every_column() {
        let s = Service { id: "X".into(), name: "My X".into(), state: "Running".into(), pid: 7, start: Some(Start::Automatic), delayed: true, path: "C:\\x.exe".into(), account: "LocalSystem".into(), ..Default::default() };
        let d = Detail { about: Some("Does\tthings\r\nwell".into()), ..Default::default() };
        assert!(csv(&[(&s, Some(&d))]).ends_with("\r\nMy X,X,Running,Automatic (delayed),7,LocalSystem,C:\\x.exe,\"Does\tthings\r\nwell\"\r\n"));
        assert!(text(&[(&s, Some(&d))]).ends_with("\r\nMy X\tX\tRunning\tAutomatic (delayed)\t7\tLocalSystem\tC:\\x.exe\tDoes things  well\r\n"));
    }
}
