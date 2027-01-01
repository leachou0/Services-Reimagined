//! Puts the app into Program Files and takes it away again. The same file is app and setup: its name or "--uninstall" decides.
//!
//! `work` runs with admin rights. It takes no path from outside: Windows itself says where things go.
use crate::{commands, update};
use std::io::{ErrorKind, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{CloseHandle, WIN32_ERROR};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, HKEY_USERS, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_ProgramFiles, FOLDERID_System, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink};
use windows::core::{GUID, HSTRING, Interface, PWSTR};

const NAME: &str = crate::APP_NAME;
const FILE: &str = "ServicesReimagined.exe";
const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Services Reimagined";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode { App, Install, Remove }
/// Browsers may rename the setup file, for example to "Services-Reimagined-Setup (1).exe".
pub fn mode(exe: &Path, first: Option<&str>) -> Mode {
    if first == Some("--uninstall") { return Mode::Remove; }
    if exe.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup")) { Mode::Install } else { Mode::App }
}

/// What went wrong, as the number the part with admin rights ends with: the step in the upper half, Windows' error number in the lower.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Failed(pub u32);
pub const OPEN: Failed = Failed(1 << 16);
const NOT_INSTALLED: Failed = Failed(2 << 16);
const STEPS: [&str; 9] = ["The setup file could not be read.", "The program could not be copied.", "The Start menu entry could not be changed.", "Windows' list of installed apps could not be changed.", "The commands svc and service.msc could not be removed.", "The program's file could not be removed.",
    "GitHub could not be reached. Check your internet connection.", "The download was not the file that GitHub lists, so it was not installed.", "You have the latest version."];
#[derive(Clone, Copy)]
enum Step { Read = 3, Copy, Link, List, Commands, File, Offline, Damaged, Latest }
fn io(step: Step) -> impl Fn(std::io::Error) -> Failed { move |e| Failed((step as u32) << 16 | e.raw_os_error().unwrap_or(0) as u32 & 0xFFFF) }
fn win(step: Step) -> impl Fn(windows::core::Error) -> Failed {
    // Only 0x8007.... carries one of Windows' plain error numbers.
    move |e| Failed((step as u32) << 16 | if e.code().0 as u32 >> 16 == 0x8007 { e.code().0 as u32 & 0xFFFF } else { 0 })
}

pub fn trouble(what: update::Trouble) -> Failed {
    Failed((match what { update::Trouble::Offline => Step::Offline, update::Trouble::Damaged => Step::Damaged, update::Trouble::Latest => Step::Latest } as u32) << 16)
}
pub fn explain(code: u32) -> String {
    match (Failed(code), code >> 16) {
        (OPEN, _) => format!("{NAME} is open. Close it, then try again."),
        (NOT_INSTALLED, _) => "This copy was not installed by the setup. To remove it, delete its file.".into(),
        (_, step @ 3..=11) => {
            let why = match code & 0xFFFF { 0 => String::new(), n => format!(" {}", windows::core::Error::from_hresult(WIN32_ERROR(n).to_hresult()).message().trim()) };
            format!("{}{why}", STEPS[step as usize - 3])
        }
        _ => format!("It stopped unexpectedly (number {code:#x})."),
    }
}

/// Where everything goes.
struct Place { exe: PathBuf, link: PathBuf, hive: HKEY, list: String }
fn folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}
pub fn program() -> Option<PathBuf> { Some(folder(&FOLDERID_ProgramFiles)?.join(NAME).join(FILE)) }
fn place() -> Option<Place> { Some(Place { exe: program()?, link: folder(&FOLDERID_CommonPrograms)?.join(format!("{NAME}.lnk")), hive: HKEY_LOCAL_MACHINE, list: LIST.into() }) }
fn same(a: &Path, b: &Path) -> bool { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) }

/// The entry in Windows' list of installed apps.
fn list(to: &Place, size: usize, version: &str) -> windows::core::Result<()> {
    let write = |name: &str, kind, data: &[u8]| unsafe { RegSetKeyValueW(to.hive, &HSTRING::from(&to.list), &HSTRING::from(name), kind, Some(data.as_ptr().cast()), data.len() as u32) }.ok();
    let exe = to.exe.display();
    for (name, value) in [
        ("DisplayName", NAME.to_string()), ("DisplayVersion", version.into()), ("Publisher", "leachou0".into()),
        ("DisplayIcon", exe.to_string()), ("InstallLocation", to.exe.parent().unwrap_or(&to.exe).display().to_string()),
        ("UninstallString", format!("\"{exe}\" --uninstall")), ("URLInfoAbout", "https://github.com/leachou0/Services-Reimagined".into()),
    ] { write(name, REG_SZ.0, &value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>())?; }
    for (name, value) in [("EstimatedSize", (size / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)] { write(name, REG_DWORD.0, &value.to_le_bytes())?; }
    Ok(())
}
fn shortcut(at: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe)))?;
        link.SetDescription(windows::core::w!("Start, stop and change Windows services."))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
    }
}
/// Writes a file and waits until it is on the disk. Otherwise a power cut right after could leave an empty program.
fn write(file: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(file)?;
    file.write_all(data)?;
    file.sync_all()
}
fn gone(result: std::io::Result<()>) -> std::io::Result<()> { match result { Err(e) if e.kind() != ErrorKind::NotFound => Err(e), _ => Ok(()) } }
fn unlist(from: &Place) -> windows::core::Result<()> {
    match unsafe { RegDeleteTreeW(from.hive, &HSTRING::from(&from.list)) } { WIN32_ERROR(0 | 2) => Ok(()), e => e.ok() }
}

/// Copies the program, then adds it to the Start menu and the list. If a first install fails, nothing of it stays.
fn put(to: &Place, data: &[u8], open: bool) -> Result<(), Failed> {
    if open { return Err(OPEN); }
    let (fresh, home) = (!to.exe.exists(), to.exe.parent().unwrap_or(&to.exe));
    let new = to.exe.with_extension("new");
    let work = || {
        std::fs::create_dir_all(home).map_err(io(Step::Copy))?;
        // A new file takes the permissions of this folder. It is complete before it gets its name.
        write(&new, data).and_then(|()| std::fs::rename(&new, &to.exe)).map_err(io(Step::Copy))?;
        shortcut(&to.link, &to.exe).map_err(win(Step::Link))?;
        list(to, data.len(), env!("CARGO_PKG_VERSION")).map_err(win(Step::List))
    };
    work().inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
        if fresh {
            let _ = (std::fs::remove_file(&to.link), unlist(to), std::fs::remove_file(&to.exe), std::fs::remove_dir(home));
        }
    })
}
/// Removes everything but the file itself, which is still running. `last` sees to that one.
fn take(from: &Place, me: &Path, open: bool, last: impl FnOnce() -> Result<(), Failed>) -> Result<(), Failed> {
    if !same(me, &from.exe) { return Err(NOT_INSTALLED); }
    if open { return Err(OPEN); }
    // One that cannot go is a window that was open during an update.
    for old in old_copies(&from.exe) { gone(std::fs::remove_file(old)).map_err(|_| OPEN)?; }
    gone(std::fs::remove_file(&from.link)).map_err(io(Step::Link))?;
    last()?;
    // The very last step, so that after a failure it can be tried again from the list.
    unlist(from).map_err(win(Step::List))
}

/// What earlier updates left: the old program, if it was still open for longer than a minute.
fn old_copies(exe: &Path) -> Vec<PathBuf> {
    let Some(home) = exe.parent() else { return Vec::new() };
    let ours = |f: &Path| f.extension().is_some_and(|e| e == "old") && f.file_stem().and_then(|s| Path::new(s).file_stem()) == exe.file_stem();
    std::fs::read_dir(home).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| ours(f)).collect()
}
/// Puts a newer program in place while the old one runs. Windows lets a running program be renamed, so the old one steps aside.
/// Returns where the old one is now.
fn replace(to: &Place, me: &Path, data: &[u8]) -> Result<PathBuf, Failed> {
    if !same(me, &to.exe) { return Err(NOT_INSTALLED); }
    for old in old_copies(&to.exe) { let _ = std::fs::remove_file(old); }
    let (new, old) = (to.exe.with_extension("new"), to.exe.with_extension(format!("{}.old", std::process::id())));
    write(&new, data).and_then(|()| std::fs::rename(&to.exe, &old)).inspect_err(|_| { let _ = std::fs::remove_file(&new); }).map_err(io(Step::Copy))?;
    if let Err(e) = std::fs::rename(&new, &to.exe) {
        let _ = (std::fs::rename(&old, &to.exe), std::fs::remove_file(&new));
        return Err(io(Step::Copy)(e));
    }
    Ok(old)
}
/// Whether a window of this program, or its part with admin rights, is running. `except`: the setup's own processes.
fn in_use(exe: &Path, except: &[u32]) -> bool {
    let name = exe.file_name().unwrap_or_default().to_string_lossy().into_owned();
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut more, mut found) = (Process32FirstW(all, &mut one).is_ok(), false);
        while more && !found {
            let end = one.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            // If Windows does not say where it runs from, it may be ours.
            found = String::from_utf16_lossy(&one.szExeFile[..end]).eq_ignore_ascii_case(&name) && !except.contains(&one.th32ProcessID) && path_of(one.th32ProcessID).is_none_or(|p| same(&p, exe));
            more = Process32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}
fn path_of(process: u32) -> Option<PathBuf> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let (mut text, mut size) = (vec![0u16; 32768], 32768);
        let done = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut size);
        let _ = CloseHandle(handle);
        done.ok().map(|()| PathBuf::from(String::from_utf16_lossy(&text[..size as usize])))
    }
}

/// A program cannot delete its own file while it runs. A hidden command does it within a minute, as soon as that is possible.
/// With `file`, only that file goes, and `folder` only if it is empty then. Without, the whole folder goes.
fn erase_later(folder_path: &Path, file: Option<&Path>) -> std::io::Result<std::process::Child> {
    let system = folder(&FOLDERID_System).ok_or(ErrorKind::NotFound)?;
    // The paths travel as variables, so no character in them can change the command.
    let mut command = std::process::Command::new(system.join("cmd.exe"));
    command.raw_arg(if file.is_some() {
        r#"/d /v:off /c "for /l %i in (1,1,60) do @(del /f /q "%APP_FILE%" 2>nul & (if not exist "%APP_FILE%" (rmdir "%APP_DIR%" 2>nul & exit)) & "%APP_PING%" -n 2 127.0.0.1 >nul)""#
    } else {
        r#"/d /v:off /c "for /l %i in (1,1,60) do @(rmdir /s /q "%APP_DIR%" 2>nul & (if not exist "%APP_DIR%\" exit) & "%APP_PING%" -n 2 127.0.0.1 >nul)""#
    });
    command.env_clear().env("SystemRoot", system.parent().unwrap_or(&system)).env("APP_DIR", folder_path).env("APP_PING", system.join("ping.exe"));
    if let Some(file) = file { command.env("APP_FILE", file); }
    command.current_dir(&system).creation_flags(CREATE_NO_WINDOW).spawn()
}
/// Removes a folder of this person with all that is in it, once this program has ended.
pub fn erase_folder(path: &Path) { let _ = erase_later(path, None); }
/// Opens the installed app. Its own folder is the current one, so it does not hold on to the folder of the setup file.
pub fn open() -> std::io::Result<()> {
    let exe = program().ok_or(ErrorKind::NotFound)?;
    std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(&exe)).spawn().map(drop)
}
/// Whether this very program is the installed one. Only that one can update itself.
pub fn is_installed() -> bool { program().zip(std::env::current_exe().ok()).is_some_and(|(p, me)| same(&p, &me)) }
pub fn is_open() -> bool { program().is_some_and(|p| in_use(&p, &[std::process::id()])) }

#[derive(Clone, Copy, PartialEq)]
pub enum Job { Install, Remove, Update }
/// The part with admin rights. `window`: the process that asked, which may run from the installed file too. Returns the number to end with.
pub fn work(job: Job, window: u32) -> u32 {
    let Some(place) = place() else { return Failed((Step::Copy as u32) << 16).0 };
    let done = std::env::current_exe().map_err(io(Step::Read)).and_then(|me| {
        if job == Job::Update {
            // Said before the download, not after.
            if !same(&me, &place.exe) { return Err(NOT_INSTALLED); }
            let (version, data) = update::fetch().map_err(trouble)?;
            let old = replace(&place, &me, &data)?;
            // The new program is in place. What follows only tidies up.
            let _ = list(&place, data.len(), &version);
            let _ = erase_later(place.exe.parent().unwrap_or(&place.exe), Some(&old));
            return Ok(());
        }
        let open = in_use(&place.exe, &[window, std::process::id()]);
        if job == Job::Install { return std::fs::read(&me).map_err(io(Step::Read)).and_then(|data| put(&place, &data, open)); }
        take(&place, &me, open, || {
            commands::forget(HKEY_USERS, &place.exe.to_string_lossy()).map_err(win(Step::Commands))?;
            erase_later(place.exe.parent().unwrap_or(&place.exe), Some(&place.exe)).map(drop).map_err(io(Step::File))
        })
    });
    done.map_or_else(|f| f.0, |()| 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    struct Temp(PathBuf, Place);
    impl Temp {
        fn new(name: &str) -> Temp {
            let id = format!("ServicesAppTest-{}-{name}", std::process::id());
            let root = std::env::temp_dir().join(&id);
            std::fs::create_dir_all(root.join("start")).unwrap();
            let place = Place { exe: root.join("Pro & gram").join("App.exe"), link: root.join("start").join("App.lnk"), hive: HKEY_CURRENT_USER, list: format!(r"Software\{id}") };
            Temp(root, place)
        }
        fn listed(&self, name: &str) -> Option<String> {
            let (mut text, mut size) = (vec![0u16; 1024], 2048u32);
            unsafe { RegGetValueW(self.1.hive, &HSTRING::from(&self.1.list), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
            text.split(|&c| c == 0).next().map(String::from_utf16_lossy)
        }
        fn nothing_left(&self) -> bool { !self.1.exe.parent().unwrap().exists() && !self.1.link.exists() && self.listed("DisplayName").is_none() }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.1.list)); } } }
    fn soon(what: impl Fn() -> bool) -> bool { (0..100).any(|_| what() || { std::thread::sleep(std::time::Duration::from_millis(100)); false }) }

    #[test]
    fn the_name_of_the_file_decides() {
        for (file, first, want) in [
            (r"C:\x\Services-Reimagined-Setup.exe", None, Mode::Install), (r"C:\x\services-reimagined-setup (1).exe", None, Mode::Install),
            (r"C:\setup\ServicesReimagined.exe", None, Mode::App), (r"C:\x\ServicesReimagined.exe", Some("--uninstall"), Mode::Remove), (r"C:\x\ServicesReimagined.exe", Some("--dump"), Mode::App),
        ] { assert_eq!(mode(Path::new(file), first), want, "{file}"); }
    }
    #[test]
    fn installing_puts_everything_in_place_and_removing_leaves_nothing() {
        let t = Temp::new("whole");
        put(&t.1, b"one", false).unwrap();
        assert_eq!(std::fs::read(&t.1.exe).unwrap(), b"one");
        assert!(t.1.link.is_file());
        assert_eq!(t.listed("DisplayName").as_deref(), Some("Services Reimagined"));
        assert_eq!(t.listed("UninstallString"), Some(format!("\"{}\" --uninstall", t.1.exe.display())));
        put(&t.1, b"two", false).unwrap();
        assert_eq!(std::fs::read(&t.1.exe).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(t.1.exe.parent().unwrap()).unwrap().count(), 1, "no spare file stays");
        take(&t.1, &t.1.exe, false, || erase_later(t.1.exe.parent().unwrap(), Some(&t.1.exe)).map(drop).map_err(io(Step::File))).unwrap();
        assert!(soon(|| t.nothing_left()));
    }
    #[test]
    fn nothing_changes_while_the_app_is_open() {
        let t = Temp::new("open");
        assert_eq!(put(&t.1, b"one", true), Err(OPEN));
        assert!(t.nothing_left());
        put(&t.1, b"one", false).unwrap();
        assert_eq!(take(&t.1, &t.1.exe, true, || panic!("must not get here")), Err(OPEN));
        assert!(t.1.link.is_file() && t.listed("DisplayName").is_some());
    }
    #[test]
    fn a_copy_that_was_not_installed_removes_nothing() {
        let t = Temp::new("other");
        put(&t.1, b"one", false).unwrap();
        assert_eq!(take(&t.1, Path::new(r"D:\App.exe"), false, || panic!("must not get here")), Err(NOT_INSTALLED));
        assert!(t.1.link.is_file() && t.listed("DisplayName").is_some());
    }
    #[test]
    fn a_first_install_that_fails_leaves_nothing() {
        let t = Temp::new("fails");
        std::fs::remove_dir_all(t.0.join("start")).unwrap(); // nowhere for the Start menu entry
        assert_eq!(put(&t.1, b"one", false).unwrap_err().0 >> 16, Step::Link as u32);
        assert!(t.nothing_left());
    }
    #[test]
    fn a_removal_that_fails_stays_in_the_list() {
        let t = Temp::new("again");
        put(&t.1, b"one", false).unwrap();
        assert_eq!(take(&t.1, &t.1.exe, false, || Err(Failed(7))), Err(Failed(7)));
        assert!(t.listed("UninstallString").is_some());
        assert_eq!(take(&t.1, &t.1.exe, false, || Ok(())), Ok(()), "the missing Start menu entry does not stop the second try");
    }
    #[test]
    fn an_update_takes_the_place_of_the_running_program() {
        let t = Temp::new("update");
        // A real program that runs for a while.
        put(&t.1, &std::fs::read(r"C:\Windows\System32\PING.EXE").unwrap(), false).unwrap();
        let mut running = std::process::Command::new(&t.1.exe).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let old = replace(&t.1, &t.1.exe, b"newer");
        let (now, still) = (std::fs::read(&t.1.exe), running.try_wait().unwrap().is_none());
        let again = replace(&t.1, &t.1.exe, b"newest");
        running.kill().unwrap(); running.wait().unwrap();
        assert!(old.unwrap().is_file());
        assert!(again.is_err() || again.is_ok_and(|o| o.is_file()), "a second update meanwhile does no harm");
        assert_eq!((now.unwrap(), still), (b"newer".to_vec(), true));
        assert!(std::fs::read(&t.1.exe).is_ok(), "there is always a program");
        assert!(!t.1.exe.with_extension("new").exists());
        take(&t.1, &t.1.exe, false, || erase_later(t.1.exe.parent().unwrap(), Some(&t.1.exe)).map(drop).map_err(io(Step::File))).unwrap();
        assert!(soon(|| t.nothing_left()), "removing takes old copies too");
    }
    #[test]
    fn nothing_is_removed_while_an_old_copy_is_still_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = Temp::new("oldopen");
        put(&t.1, b"one", false).unwrap();
        let old = replace(&t.1, &t.1.exe, b"two").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&old).unwrap();
        assert_eq!(take(&t.1, &t.1.exe, false, || panic!("too early")), Err(OPEN));
        assert!(t.1.link.exists() && t.1.exe.exists());
        drop(held);
        take(&t.1, &t.1.exe, false, || Ok(())).unwrap();
        assert!(!old.exists() && !t.1.link.exists());
    }
    #[test]
    fn an_update_from_elsewhere_or_that_fails_changes_nothing() {
        let t = Temp::new("noupdate");
        put(&t.1, b"one", false).unwrap();
        assert_eq!(replace(&t.1, Path::new(r"D:\App.exe"), b"two"), Err(NOT_INSTALLED));
        std::fs::create_dir(t.1.exe.with_extension("new")).unwrap(); // the new file cannot be written
        assert!(replace(&t.1, &t.1.exe, b"two").is_err());
        assert_eq!(std::fs::read(&t.1.exe).unwrap(), b"one");
    }
    #[test]
    fn a_running_copy_is_noticed() {
        let me = std::env::current_exe().unwrap();
        assert!(in_use(&me, &[]));
        assert!(!in_use(&me, &[std::process::id()]));
        assert!(!in_use(&me.with_file_name("other.exe"), &[]));
        assert!(!in_use(&Path::new(r"D:\").join(me.file_name().unwrap()), &[]), "the same name in another folder");
    }
    #[test]
    fn other_files_in_the_folder_stay_but_data_goes_whole() {
        let t = Temp::new("erase");
        let (keep, data) = (t.0.join("keep"), t.0.join("da%ta ^&"));
        for d in [&keep, &data.join("in")] { std::fs::create_dir_all(d).unwrap(); std::fs::write(d.join("a.exe"), "").unwrap(); std::fs::write(d.join("b"), "").unwrap(); }
        erase_later(&keep, Some(&keep.join("a.exe"))).unwrap().wait().unwrap();
        assert!(!keep.join("a.exe").exists() && keep.join("b").exists());
        erase_later(&data, None).unwrap().wait().unwrap();
        assert!(!data.exists());
    }
    #[test]
    fn a_failure_is_said_in_words() {
        assert_eq!(explain(OPEN.0), "Services Reimagined is open. Close it, then try again.");
        assert_eq!(explain(io(Step::Copy)(std::io::Error::from_raw_os_error(112)).0), "The program could not be copied. There is not enough space on the disk.");
        assert_eq!(explain((Step::File as u32) << 16), "The program's file could not be removed.");
        assert_eq!(explain(trouble(update::Trouble::Latest).0), "You have the latest version.");
        assert_eq!(explain(0xC000_0409), "It stopped unexpectedly (number 0xc0000409).");
    }
}
