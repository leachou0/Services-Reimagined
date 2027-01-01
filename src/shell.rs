//! Small jobs Windows does for the app: copying text, showing a file in its folder and opening a page in the browser.
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Error, HSTRING, Result, w};

pub fn copy(owner: isize, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(Some(HWND(owner as _)))?;
        let done = (|| {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let at = GlobalLock(memory).cast::<u16>();
            if at.is_null() { let _ = GlobalFree(Some(memory)); return Err(Error::from_thread()); }
            at.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
            let _ = GlobalUnlock(memory);
            // From here on the clipboard owns the memory, unless it refuses it.
            if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(memory.0))) { let _ = GlobalFree(Some(memory)); return Err(e); }
            Ok(())
        })();
        let _ = CloseClipboard();
        done
    }
}
/// Opens the folder with the file selected. Blocks for a moment, so never call it on the window's thread.
pub fn show_in_folder(file: &str) -> std::result::Result<(), String> {
    if file.is_empty() { return Err("Windows does not say where this service's file is.".into()); }
    if std::fs::metadata(file).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) { return Err(format!("This file no longer exists: {file}")); }
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let item = ILCreateFromPathW(&HSTRING::from(file));
        let result = if item.is_null() { Err(Error::from_thread()) } else { SHOpenFolderAndSelectItems(item, None, 0) };
        if !item.is_null() { ILFree(Some(item)); }
        if started { CoUninitialize(); }
        result.map_err(|e| format!("The folder could not be opened. {}", e.message()))
    }
}

/// The pages this app can open, by name. The page never sends an address.
pub fn link(name: &str) -> Option<&'static str> {
    match name { "author" => Some("https://guns.lol/leachou0"), "tinderust" => Some("https://github.com/leachou0/Tinderust"), "release" => Some("https://github.com/leachou0/Services-Reimagined/releases/latest"), _ => None }
}
/// Opens one of them in the browser. Can take a moment, so never call it on the window's thread.
pub fn open_link(name: &str) -> std::result::Result<(), String> {
    let Some(address) = link(name) else { return Ok(()) };
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        // More than 32 means that it worked.
        let worked = ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL).0 as usize > 32;
        if started { CoUninitialize(); }
        if worked { Ok(()) } else { Err(format!("The browser could not be opened. The address is {address}")) }
    }
}

#[cfg(test)]
mod tests {
    use super::{link, show_in_folder};
    #[test]
    fn only_known_pages_can_be_opened() {
        for (name, url) in [("author", "https://guns.lol/leachou0"), ("tinderust", "https://github.com/leachou0/Tinderust")] { assert_eq!(link(name), Some(url)); }
        for other in ["", "https://example.com", "C:\\Windows\\notepad.exe", "Author"] { assert_eq!(link(other), None); }
    }
    #[test]
    fn missing_files_are_named() {
        assert_eq!(show_in_folder(r"C:\no\such.exe"), Err(r"This file no longer exists: C:\no\such.exe".into()));
        assert!(show_in_folder("").is_err());
    }
}
