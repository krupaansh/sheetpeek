//! `sheetpeek.exe --hotkey`: waits in the background. Alt+Q in Arke opens the
//! selected spreadsheet. The selection is read through Arke's own API, so the
//! clipboard is never touched.
use std::path::Path;

const TYPES: [&str; 7] = ["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv"];

/// First spreadsheet selected in the active window, tab and pane of a `state` reply.
pub fn selected_sheet(reply: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(reply.trim()).ok()?;
    let active = |v: &serde_json::Value, key: &str| {
        v[key].as_array()?.iter().find(|x| x["active"] == true).cloned()
    };
    let pane = active(&active(&active(&v, "windows")?, "tabs")?, "panes")?;
    pane["selection"]
        .as_array()?
        .iter()
        .filter_map(|p| p.as_str())
        .find(|p| {
            Path::new(p)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| TYPES.iter().any(|t| t.eq_ignore_ascii_case(e)))
        })
        .map(str::to_string)
}

#[cfg(windows)]
pub use win::run;

#[cfg(not(windows))]
pub fn run() {
    eprintln!("The hotkey works on Windows only.");
}

#[cfg(windows)]
mod win {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND};
    use windows_sys::Win32::System::Threading::{
        CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    static WARNED: AtomicBool = AtomicBool::new(false);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn message(text: &str) {
        let (t, c) = (wide(text), wide("SheetPeek"));
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_SETFOREGROUND) };
    }

    fn is_arke(hwnd: HWND) -> bool {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "ArkeWindow"
    }

    /// Hold Alt+Q only while Arke is in front, so other programs keep it.
    fn update(hwnd: HWND) {
        let want = is_arke(hwnd);
        if want == REGISTERED.load(Ordering::Relaxed) {
            return;
        }
        if want {
            let ok = unsafe { RegisterHotKey(std::ptr::null_mut(), 1, MOD_ALT | MOD_NOREPEAT, u32::from(b'Q')) } != 0;
            REGISTERED.store(ok, Ordering::Relaxed);
            if !ok && !WARNED.swap(true, Ordering::Relaxed) {
                message("Alt+Q is already used by another program.");
            }
        } else {
            unsafe { UnregisterHotKey(std::ptr::null_mut(), 1) };
            REGISTERED.store(false, Ordering::Relaxed);
        }
    }

    unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
        update(hwnd);
    }

    fn process_path(hwnd: HWND) -> Option<String> {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    fn open_selection() {
        let hwnd = unsafe { GetForegroundWindow() };
        if !is_arke(hwnd) {
            return;
        }
        let Some(arke) = process_path(hwnd) else {
            return message("Could not find Arke. Is it running as administrator?");
        };
        let out = Command::new(arke)
            .args(["--api", r#"{"v":1,"cmd":"state"}"#])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let reply = match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
            _ => return message("Arke did not answer. Please update Arke and try again."),
        };
        let Some(file) = super::selected_sheet(&reply) else { return };
        match std::env::current_exe().and_then(|exe| Command::new(exe).arg(&file).spawn()) {
            // Let the new window come to the front.
            Ok(child) => unsafe {
                AllowSetForegroundWindow(child.id());
            },
            Err(e) => message(&format!("Could not open the viewer: {e}")),
        }
    }

    pub fn run() {
        unsafe {
            let name = wide("Local\\SheetPeekHotkey");
            let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            update(GetForegroundWindow());
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    open_selection();
                } else {
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_from_active_window_tab_and_pane() {
        let reply = r#"{"v":1,"windows":[
          {"active":false,"tabs":[{"active":true,"panes":[{"active":true,"selection":["C:\\old.xlsx"]}]}]},
          {"active":true,"tabs":[{"active":true,"panes":[
            {"active":false,"selection":["C:\\other.xlsx"]},
            {"active":true,"selection":["C:\\a.pdf","C:\\Downloads\\दाम list.XLSX"]}]}]}]}"#;
        assert_eq!(selected_sheet(reply).unwrap(), "C:\\Downloads\\दाम list.XLSX");
        assert_eq!(selected_sheet(r#"{"v":1,"windows":[]}"#), None);
        assert_eq!(selected_sheet("garbage"), None);
    }
}
