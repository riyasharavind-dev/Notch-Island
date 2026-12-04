use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::{Arc, RwLock};
use std::thread;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::core::{w, GUID};
use windows::Win32::Foundation::{
    ERROR_SUCCESS, HANDLE, HINSTANCE, HLOCAL, HWND, LocalFree, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerReadDCValueIndex,
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
    SYSTEM_POWER_STATUS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, RegisterClassW,
    SetTimer, TranslateMessage, DEVICE_NOTIFY_WINDOW_HANDLE, HWND_MESSAGE, MSG,
    PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DESTROY,
    WM_POWERBROADCAST, WM_TIMER, WNDCLASSW,
};

/// GUID_BATTERY_SUBGROUP: {E73A048D-BF27-4F12-9731-8B2076E8891F}
const GUID_BATTERY_SUBGROUP: GUID = GUID::from_u128(0xe73a048d_bf27_4f12_9731_8b2076e8891f);

/// GUID_BATTERY_DISCHARGE_LEVEL_0 (Critical battery level): {9A66D8D7-4FF7-4EF9-B5A2-5A326CA2A469}
const GUID_BATTERY_DISCHARGE_LEVEL_0: GUID =
    GUID::from_u128(0x9a66d8d7_4ff7_4ef9_b5a2_5a326ca2a469);

/// GUID_BATTERY_DISCHARGE_LEVEL_1 (Low battery level): {8183BA9A-E910-48DA-8769-14AE6DC1170A}
const GUID_BATTERY_DISCHARGE_LEVEL_1: GUID =
    GUID::from_u128(0x8183ba9a_e910_48da_8769_14ae6dc1170a);

/// GUID_ACDC_POWER_SOURCE: {5D3E9A59-E9D5-4B00-A6BD-FF34FF516548}
const GUID_ACDC_POWER_SOURCE: GUID = GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548);

/// GUID_BATTERY_PERCENTAGE_REMAINING: {A7AD8041-B45A-4CAE-87A3-EECBB468A9E1}
const GUID_BATTERY_PERCENTAGE_REMAINING: GUID =
    GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1);

/// GUID_POWER_SAVING_STATUS: {E00958C0-C213-4ACE-AC77-FECCED2EEEA5}
const GUID_POWER_SAVING_STATUS: GUID = GUID::from_u128(0xe00958c0_c213_4ace_ac77_fecced2eeea5);

/// GUID_POWERSCHEME_PERSONALITY: {245D8541-3943-4422-B025-13A784F679B7}
const GUID_POWERSCHEME_PERSONALITY: GUID =
    GUID::from_u128(0x245d8541_3943_4422_b025_13a784f679b7);

const REFRESH_TIMER_ID: usize = 1;
const FALLBACK_REFRESH_MS: u32 = 2_000;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatteryStatePayload {
    pub battery_present: bool,
    pub percentage: Option<u8>,
    pub ac_online: bool,
    pub is_charging: bool,
    pub is_discharging: bool,
    pub is_fully_charged: bool,
    pub battery_saver: bool,
    pub low_threshold: Option<u8>,
    pub critical_threshold: Option<u8>,
    pub estimated_remaining_seconds: Option<u32>,
    pub estimated_time_to_full_seconds: Option<u32>,
    pub thresholds_error: Option<String>,
    pub power_status_error: Option<String>,
}

impl Default for BatteryStatePayload {
    fn default() -> Self {
        Self {
            battery_present: false,
            percentage: None,
            ac_online: false,
            is_charging: false,
            is_discharging: false,
            is_fully_charged: false,
            battery_saver: false,
            low_threshold: None,
            critical_threshold: None,
            estimated_remaining_seconds: None,
            estimated_time_to_full_seconds: None,
            thresholds_error: None,
            power_status_error: None,
        }
    }
}

pub struct BatteryMonitorState {
    latest: RwLock<BatteryStatePayload>,
}

impl BatteryMonitorState {
    pub fn get_latest(&self) -> BatteryStatePayload {
        self.latest.read().map(|g| g.clone()).unwrap_or_default()
    }

    fn set_latest(&self, payload: BatteryStatePayload) {
        if let Ok(mut guard) = self.latest.write() {
            *guard = payload;
        }
    }
}

struct MonitorContext {
    app: AppHandle,
    state: Arc<BatteryMonitorState>,
}

thread_local! {
    static MONITOR_CTX: RefCell<Option<MonitorContext>> = const { RefCell::new(None) };
}

fn read_native_thresholds() -> (Option<u8>, Option<u8>, Option<String>) {
    let mut scheme_ptr: *mut GUID = null_mut();
    let scheme_err = unsafe { PowerGetActiveScheme(None, &mut scheme_ptr) };
    if scheme_err != ERROR_SUCCESS || scheme_ptr.is_null() {
        return (
            None,
            None,
            Some(format!(
                "PowerGetActiveScheme failed (error {})",
                scheme_err.0
            )),
        );
    }

    let mut low_val: u32 = 0;
    let low_err = unsafe {
        PowerReadDCValueIndex(
            None,
            Some(scheme_ptr),
            Some(&GUID_BATTERY_SUBGROUP),
            Some(&GUID_BATTERY_DISCHARGE_LEVEL_1),
            &mut low_val,
        )
    };

    let mut critical_val: u32 = 0;
    let critical_err = unsafe {
        PowerReadDCValueIndex(
            None,
            Some(scheme_ptr),
            Some(&GUID_BATTERY_SUBGROUP),
            Some(&GUID_BATTERY_DISCHARGE_LEVEL_0),
            &mut critical_val,
        )
    };

    unsafe {
        let _ = LocalFree(Some(HLOCAL(scheme_ptr as *mut _)));
    }

    let low_threshold = if low_err == ERROR_SUCCESS.0 && low_val <= 100 {
        Some(low_val as u8)
    } else {
        None
    };

    let critical_threshold = if critical_err == ERROR_SUCCESS.0 && critical_val <= 100 {
        Some(critical_val as u8)
    } else {
        None
    };

    let mut errors = Vec::new();
    if low_threshold.is_none() {
        errors.push(format!("low threshold unavailable (code {})", low_err));
    }
    if critical_threshold.is_none() {
        errors.push(format!(
            "critical threshold unavailable (code {})",
            critical_err
        ));
    }

    let error_msg = if errors.is_empty() {
        None
    } else {
        Some(errors.join("; "))
    };

    (low_threshold, critical_threshold, error_msg)
}

pub fn read_battery_state() -> BatteryStatePayload {
    let (low_threshold, critical_threshold, thresholds_error) = read_native_thresholds();

    let mut sps = SYSTEM_POWER_STATUS::default();
    if let Err(err) = unsafe { GetSystemPowerStatus(&mut sps) } {
        return BatteryStatePayload {
            low_threshold,
            critical_threshold,
            thresholds_error,
            power_status_error: Some(format!("GetSystemPowerStatus failed: {err}")),
            ..Default::default()
        };
    }

    let no_battery = (sps.BatteryFlag & 128) != 0;
    let unknown_flag = sps.BatteryFlag == 255;
    let battery_present = !no_battery && !unknown_flag;

    let percentage = if battery_present && sps.BatteryLifePercent <= 100 {
        Some(sps.BatteryLifePercent)
    } else {
        None
    };

    let ac_online = sps.ACLineStatus == 1;
    let is_charging = battery_present && (sps.BatteryFlag & 8) != 0;
    let is_discharging = battery_present && !ac_online && !is_charging;
    let is_fully_charged = battery_present && ac_online && percentage == Some(100);
    let battery_saver = sps.SystemStatusFlag == 1;

    let estimated_remaining_seconds = if is_discharging && sps.BatteryLifeTime != u32::MAX {
        Some(sps.BatteryLifeTime)
    } else {
        None
    };

    // Windows SYSTEM_POWER_STATUS does not expose a native time-until-full-charge field.
    let estimated_time_to_full_seconds = None;

    BatteryStatePayload {
        battery_present,
        percentage,
        ac_online,
        is_charging,
        is_discharging,
        is_fully_charged,
        battery_saver,
        low_threshold,
        critical_threshold,
        estimated_remaining_seconds,
        estimated_time_to_full_seconds,
        thresholds_error,
        power_status_error: None,
    }
}

fn refresh_and_emit() {
    let next = read_battery_state();
    MONITOR_CTX.with(|cell| {
        if let Some(ctx) = cell.borrow().as_ref() {
            let changed = {
                let current = ctx.state.get_latest();
                current != next
            };
            if changed {
                eprintln!(
                    "[BATTERY-MONITOR] state changed: pct={:?} ac={} charging={} full={} saver={}",
                    next.percentage,
                    next.ac_online,
                    next.is_charging,
                    next.is_fully_charged,
                    next.battery_saver
                );
                ctx.state.set_latest(next.clone());
                let _ = ctx.app.emit("battery-state-changed", &next);
            }
        }
    });
}

unsafe extern "system" fn battery_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_POWERBROADCAST => {
            let event = wparam.0 as u32;
            if event == PBT_APMPOWERSTATUSCHANGE || event == PBT_POWERSETTINGCHANGE {
                refresh_and_emit();
            }
            LRESULT(1)
        }
        WM_TIMER => {
            if wparam.0 == REFRESH_TIMER_ID {
                refresh_and_emit();
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn start_battery_monitor(app: AppHandle) -> Arc<BatteryMonitorState> {
    let initial = read_battery_state();
    let state = Arc::new(BatteryMonitorState {
        latest: RwLock::new(initial),
    });

    let thread_state = Arc::clone(&state);
    let _ = thread::Builder::new()
        .name("battery-monitor".to_string())
        .spawn(move || {
            MONITOR_CTX.with(|cell| {
                *cell.borrow_mut() = Some(MonitorContext {
                    app,
                    state: thread_state,
                });
            });

            unsafe {
                let class_name = w!("DesktopNotchBatteryMonitorClass");
                let hmodule = GetModuleHandleW(None).unwrap_or_default();
                let hinstance = HINSTANCE(hmodule.0);

                let wc = WNDCLASSW {
                    lpfnWndProc: Some(battery_wnd_proc),
                    hInstance: hinstance,
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let Ok(hwnd) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class_name,
                    w!("DesktopNotchBatteryMonitor"),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    Some(hinstance),
                    None,
                ) else {
                    eprintln!("[BATTERY-MONITOR] Failed to create message-only window");
                    return;
                };

                let guids = [
                    GUID_ACDC_POWER_SOURCE,
                    GUID_BATTERY_PERCENTAGE_REMAINING,
                    GUID_POWER_SAVING_STATUS,
                    GUID_POWERSCHEME_PERSONALITY,
                ];

                let mut notifications: Vec<HPOWERNOTIFY> = Vec::new();
                for guid in &guids {
                    if let Ok(handle) = RegisterPowerSettingNotification(
                        HANDLE(hwnd.0),
                        guid,
                        DEVICE_NOTIFY_WINDOW_HANDLE,
                    ) {
                        notifications.push(handle);
                    }
                }

                SetTimer(Some(hwnd), REFRESH_TIMER_ID, FALLBACK_REFRESH_MS, None);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let _ = KillTimer(Some(hwnd), REFRESH_TIMER_ID);
                for handle in notifications {
                    let _ = UnregisterPowerSettingNotification(handle);
                }
            }

            MONITOR_CTX.with(|cell| {
                *cell.borrow_mut() = None;
            });
        });

    state
}
