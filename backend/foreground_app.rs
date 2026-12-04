use std::path::Path;

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetShellWindow, GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindow, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_RESTORE, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

use crate::backend::apps_discovery::resolve_match_keys_for_source;
use crate::backend::settings_store::normalize_source_keys;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub exe_name: String,
    pub match_keys: Vec<String>,
}

pub enum ForegroundSnapshot {
    SelfWindow { hwnd: isize },
    Minimized { hwnd: isize },
    OtherApp { hwnd: isize, identity: Option<ProcessIdentity> },
    Unavailable { hwnd: isize },
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub fn current_foreground_state_key() -> (isize, bool) {
    let hwnd = unsafe { GetForegroundWindow() };
    let raw = hwnd.0 as isize;
    let minimized = if hwnd.0.is_null() {
        false
    } else {
        unsafe { IsIconic(hwnd).as_bool() }
    };
    (raw, minimized)
}

pub fn read_foreground_snapshot() -> ForegroundSnapshot {
    let hwnd = unsafe { GetForegroundWindow() };
    let raw = hwnd.0 as isize;
    if hwnd.0.is_null() {
        return ForegroundSnapshot::Unavailable { hwnd: 0 };
    }

    if unsafe { IsIconic(hwnd).as_bool() } {
        return ForegroundSnapshot::Minimized { hwnd: raw };
    }

    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return ForegroundSnapshot::Unavailable { hwnd: raw };
    }
    if pid == std::process::id() {
        return ForegroundSnapshot::SelfWindow { hwnd: raw };
    }

    let identity = resolve_window_process_identity(hwnd, pid);
    ForegroundSnapshot::OtherApp {
        hwnd: raw,
        identity,
    }
}

pub fn identity_matches_source(identity: &ProcessIdentity, source_app_id: &str) -> bool {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return false;
    }

    let source_keys = resolve_match_keys_for_source(trimmed);
    if source_keys.is_empty() {
        return false;
    }

    identity
        .match_keys
        .iter()
        .any(|pk| source_keys.iter().any(|sk| sk == pk))
}

pub fn activate_source_window(
    source_app_id: &str,
    track_title: Option<&str>,
) -> Result<bool, String> {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }

    let source_keys = resolve_match_keys_for_source(trimmed);
    if source_keys.is_empty() {
        return Ok(false);
    }

    let mut ctx = EnumWindowsContext {
        self_pid: std::process::id(),
        source_keys,
        candidates: Vec::new(),
        z_counter: 0,
    };

    unsafe {
        let ptr = (&mut ctx as *mut EnumWindowsContext) as isize;
        let _ = EnumWindows(Some(enum_windows_proc), LPARAM(ptr));
    }

    if ctx.candidates.is_empty() {
        eprintln!(
            "[MUSIC-FOREGROUND] activate_source_window: no matching visible window found for source_id={:?}",
            trimmed
        );
        return Ok(false);
    }

    let normalized_track = track_title
        .map(|t| t.trim().to_lowercase())
        .filter(|t| t.len() >= 2);

    ctx.candidates.sort_by_key(|c| {
        let title_lower = c.title.to_lowercase();
        let title_tier: u8 = if let Some(ref track) = normalized_track {
            if title_lower.contains(track) {
                0
            } else if !c.title.is_empty() {
                1
            } else {
                2
            }
        } else if !c.title.is_empty() {
            1
        } else {
            2
        };
        (title_tier, c.z_order)
    });

    let target = ctx.candidates[0].hwnd;
    let target_title = ctx.candidates[0].title.clone();
    let activated = bring_window_to_foreground(target);
    eprintln!(
        "[MUSIC-FOREGROUND] activate_source_window: source_id={:?} candidates={} chosen_hwnd=0x{:x} title={:?} activated={}",
        trimmed,
        ctx.candidates.len(),
        target.0 as usize,
        target_title,
        activated
    );
    Ok(activated)
}

fn bring_window_to_foreground(hwnd: HWND) -> bool {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let _ = BringWindowToTop(hwnd);
        if SetForegroundWindow(hwnd).as_bool() {
            return true;
        }

        let current_fg = GetForegroundWindow();
        let fg_tid = if !current_fg.0.is_null() {
            GetWindowThreadProcessId(current_fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();

        if fg_tid != 0 && fg_tid != cur_tid {
            let attached = AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let ok = SetForegroundWindow(hwnd).as_bool();
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
            if ok {
                return true;
            }
        }

        GetForegroundWindow() == hwnd
    }
}

struct WindowCandidate {
    hwnd: HWND,
    title: String,
    z_order: usize,
}

struct EnumWindowsContext {
    self_pid: u32,
    source_keys: Vec<String>,
    candidates: Vec<WindowCandidate>,
    z_counter: usize,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumWindowsContext);
    let z_order = ctx.z_counter;
    ctx.z_counter += 1;

    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }

    if GetWindow(hwnd, GW_OWNER).is_ok() {
        return BOOL(1);
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if (ex_style & (WS_EX_TOOLWINDOW.0 as i32)) != 0 {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.self_pid {
        return BOOL(1);
    }

    let Some(identity) = resolve_window_process_identity(hwnd, pid) else {
        return BOOL(1);
    };

    let matches = identity
        .match_keys
        .iter()
        .any(|pk| ctx.source_keys.iter().any(|sk| sk == pk));

    if matches {
        let title = read_window_title(hwnd);
        ctx.candidates.push(WindowCandidate {
            hwnd,
            title,
            z_order,
        });
    }

    BOOL(1)
}

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
        .trim()
        .to_string()
}

fn resolve_window_process_identity(hwnd: HWND, pid: u32) -> Option<ProcessIdentity> {
    let mut identity = read_process_identity(pid)?;
    if identity.exe_name == "applicationframehost.exe" {
        if let Some(child_pid) = find_hosted_uwp_child_pid(hwnd, pid) {
            if let Some(child_identity) = read_process_identity(child_pid) {
                identity = child_identity;
            }
        }
    }
    Some(identity)
}

struct ChildPidSearch {
    host_pid: u32,
    found_pid: Option<u32>,
}

fn find_hosted_uwp_child_pid(parent: HWND, host_pid: u32) -> Option<u32> {
    let mut search = ChildPidSearch {
        host_pid,
        found_pid: None,
    };
    unsafe {
        let ptr = (&mut search as *mut ChildPidSearch) as isize;
        let _ = EnumChildWindows(Some(parent), Some(enum_child_pid_proc), LPARAM(ptr));
    }
    search.found_pid
}

unsafe extern "system" fn enum_child_pid_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = &mut *(lparam.0 as *mut ChildPidSearch);
    let mut child_pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut child_pid));
    if child_pid != 0 && child_pid != search.host_pid {
        search.found_pid = Some(child_pid);
        return BOOL(0);
    }
    BOOL(1)
}

pub fn read_process_identity(pid: u32) -> Option<ProcessIdentity> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let _guard = HandleGuard(handle);

    let mut path_buf = [0u16; 1024];
    let mut path_len = path_buf.len() as u32;
    let exe_path = unsafe {
        if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path_buf.as_mut_ptr()),
            &mut path_len,
        )
        .is_ok()
            && path_len > 0
        {
            Some(String::from_utf16_lossy(&path_buf[..path_len as usize]))
        } else {
            None
        }
    };

    let exe_name = exe_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let mut match_keys = Vec::new();
    if let Some(ref path) = exe_path {
        for k in normalize_source_keys(path) {
            if !match_keys.contains(&k) {
                match_keys.push(k);
            }
        }
        // Also merge any discovered app keys (e.g. Store AUMID <-> desktop exe).
        for k in resolve_match_keys_for_source(path) {
            if !match_keys.contains(&k) {
                match_keys.push(k);
            }
        }
    }

    let mut aumid_len: u32 = 256;
    let mut aumid_buf = vec![0u16; aumid_len as usize];
    let aumid_res = unsafe {
        GetApplicationUserModelId(
            handle,
            &mut aumid_len,
            Some(PWSTR(aumid_buf.as_mut_ptr())),
        )
    };
    if aumid_res == ERROR_SUCCESS && aumid_len > 1 {
        let len_no_null = (aumid_len as usize).saturating_sub(1);
        let aumid = String::from_utf16_lossy(&aumid_buf[..len_no_null]);
        for k in resolve_match_keys_for_source(&aumid) {
            if !match_keys.contains(&k) {
                match_keys.push(k);
            }
        }
    }

    if exe_name.is_empty() && match_keys.is_empty() {
        return None;
    }

    Some(ProcessIdentity {
        pid,
        exe_name,
        match_keys,
    })
}


fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr.is_ok() && cloaked != 0
}

fn read_window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn is_shell_or_desktop_window(hwnd: HWND) -> bool {
    let shell_hwnd = unsafe { GetShellWindow() };
    if !shell_hwnd.0.is_null() && hwnd == shell_hwnd {
        return true;
    }

    let class_name = read_window_class_name(hwnd);
    matches!(
        class_name.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "Windows.UI.Core.CoreWindow"
            | "IME"
            | "MSCTFIME UI"
            | "EdgeUiInputTopWndClass"
            | "EdgeUiInputWndClass"
            | "Xaml_WindowedPopupClass"
            | "ForegroundStaging"
            | "DummyDWMListenerWindow"
    )
}

fn is_desktop_surface_window(hwnd: HWND) -> bool {
    let shell_hwnd = unsafe { GetShellWindow() };
    if !shell_hwnd.0.is_null() && hwnd == shell_hwnd {
        return true;
    }
    let class_name = read_window_class_name(hwnd);
    class_name == "Progman"
}

fn is_real_app_window(hwnd: HWND, self_pid: u32) -> bool {
    if !unsafe { IsWindowVisible(hwnd).as_bool() } || unsafe { IsIconic(hwnd).as_bool() } {
        return false;
    }

    // Owned windows (dialogs/popups/tooltips) belong to a parent top-level window.
    if unsafe { GetWindow(hwnd, GW_OWNER).is_ok() } {
        return false;
    }

    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 || (ex_style & WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }

    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == self_pid {
        return false;
    }

    if is_shell_or_desktop_window(hwnd) || is_window_cloaked(hwnd) {
        return false;
    }

    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect).is_err() }
        || (rect.right - rect.left) <= 1
        || (rect.bottom - rect.top) <= 1
    {
        return false;
    }

    // Must have either a window title or standard app frame/appwindow styles.
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    let has_app_chrome = (ex_style & WS_EX_APPWINDOW.0) != 0
        || (style & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0;
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 && !has_app_chrome {
        return false;
    }

    true
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopVisibilityInfo {
    pub desktop_visible: bool,
    pub fg_hwnd: isize,
    pub fg_class: String,
    pub fg_exe: Option<String>,
    pub blocking_window: Option<String>,
    pub reason: String,
}

struct PrimaryAppWindowCheck {
    self_pid: u32,
    primary_monitor: HMONITOR,
    found_visible_app: bool,
    blocking_desc: Option<String>,
}

unsafe extern "system" fn check_primary_app_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut PrimaryAppWindowCheck);

    // EnumWindows walks in Z-order (top to bottom). If the desktop surface
    // (Progman / GetShellWindow) is reached before any app window, Win+D / desktop
    // is on top.
    if is_desktop_surface_window(hwnd) && IsWindowVisible(hwnd).as_bool() {
        return BOOL(0);
    }

    if !is_real_app_window(hwnd, ctx.self_pid) {
        return BOOL(1);
    }

    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
    if monitor == ctx.primary_monitor {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let class_name = read_window_class_name(hwnd);
        let title = read_window_title(hwnd);
        let exe = read_process_identity(pid).map(|i| i.exe_name);
        ctx.found_visible_app = true;
        ctx.blocking_desc = Some(format!(
            "hwnd=0x{:x} class={:?} exe={:?} title={:?}",
            hwnd.0 as usize, class_name, exe, title
        ));
        return BOOL(0);
    }

    BOOL(1)
}

/// Evaluates whether the Windows desktop on the primary monitor is actually visible
/// and returns structured diagnostic details.
pub fn inspect_desktop_visibility() -> DesktopVisibilityInfo {
    let self_pid = std::process::id();
    let fg = unsafe { GetForegroundWindow() };
    let fg_hwnd = fg.0 as isize;
    let fg_class = if fg.0.is_null() {
        String::new()
    } else {
        read_window_class_name(fg)
    };

    let mut fg_pid: u32 = 0;
    if !fg.0.is_null() {
        unsafe {
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        }
    }
    let fg_exe = if fg_pid != 0 {
        read_process_identity(fg_pid).map(|i| i.exe_name)
    } else {
        None
    };

    if !fg.0.is_null() && is_real_app_window(fg, self_pid) {
        let fg_title = read_window_title(fg);
        return DesktopVisibilityInfo {
            desktop_visible: false,
            fg_hwnd,
            fg_class: fg_class.clone(),
            fg_exe: fg_exe.clone(),
            blocking_window: Some(format!(
                "fg hwnd=0x{:x} class={:?} exe={:?} title={:?}",
                fg.0 as usize, fg_class, fg_exe, fg_title
            )),
            reason: "foreground_app_active".to_string(),
        };
    }

    let primary_monitor =
        unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };

    let mut check = PrimaryAppWindowCheck {
        self_pid,
        primary_monitor,
        found_visible_app: false,
        blocking_desc: None,
    };

    unsafe {
        let ptr = (&mut check as *mut PrimaryAppWindowCheck) as isize;
        let _ = EnumWindows(Some(check_primary_app_window_proc), LPARAM(ptr));
    }

    if check.found_visible_app {
        DesktopVisibilityInfo {
            desktop_visible: false,
            fg_hwnd,
            fg_class,
            fg_exe,
            blocking_window: check.blocking_desc,
            reason: "primary_monitor_app_visible".to_string(),
        }
    } else {
        DesktopVisibilityInfo {
            desktop_visible: true,
            fg_hwnd,
            fg_class,
            fg_exe,
            blocking_window: None,
            reason: "desktop_exposed".to_string(),
        }
    }
}

/// Returns `true` only when the Windows desktop on the primary monitor is actually
/// visible and no normal application window is active or open over it.
pub fn is_desktop_visible() -> bool {
    inspect_desktop_visibility().desktop_visible
}
