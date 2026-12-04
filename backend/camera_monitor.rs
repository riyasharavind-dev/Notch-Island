use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_Status, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, DN_STARTED, HDEVINFO,
    SP_DEVINFO_DATA,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FALSE, HANDLE, INVALID_HANDLE_VALUE, TRUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    REG_QWORD,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

/// KSCATEGORY_VIDEO_CAMERA: {E5323777-F976-4F5B-9B55-B94699C46E44}
const KSCATEGORY_VIDEO_CAMERA: GUID = GUID {
    data1: 0xe5323777,
    data2: 0xf976,
    data3: 0x4f5b,
    data4: [0x9b, 0x55, 0xb9, 0x46, 0x99, 0xc4, 0x6e, 0x44],
};

const WEBCAM_CONSENT_STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";

const POLL_INTERVAL_MS: u32 = 750;

#[derive(Clone, Serialize)]
struct CameraStatePayload {
    active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CameraHardwareState {
    device_available: bool,
    in_use: bool,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

struct DevInfoGuard(HDEVINFO);

impl Drop for DevInfoGuard {
    fn drop(&mut self) {
        if self.0 != INVALID_HANDLE_VALUE as isize && self.0 != 0 {
            unsafe {
                SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

fn is_camera_device_available() -> bool {
    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            &KSCATEGORY_VIDEO_CAMERA,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };

    if dev_info == INVALID_HANDLE_VALUE as isize || dev_info == 0 {
        return false;
    }
    let _guard = DevInfoGuard(dev_info);

    let mut index: u32 = 0;
    loop {
        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ClassGuid: GUID {
                data1: 0,
                data2: 0,
                data3: 0,
                data4: [0; 8],
            },
            DevInst: 0,
            Reserved: 0,
        };

        let ok = unsafe { SetupDiEnumDeviceInfo(dev_info, index, &mut dev_data) };
        if ok == FALSE {
            break;
        }

        let mut status: u32 = 0;
        let mut problem: u32 = 0;
        let cm_res =
            unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dev_data.DevInst, 0) };

        if cm_res == 0 && (status & DN_STARTED) != 0 && problem == 0 {
            return true;
        }

        index += 1;
    }

    false
}

fn read_reg_qword(hkey: HKEY, value_name: &str) -> Option<u64> {
    let wide_name = to_wide_null(value_name);
    let mut reg_type: u32 = 0;
    let mut data: u64 = 0;
    let mut data_size: u32 = size_of::<u64>() as u32;

    let res = unsafe {
        RegQueryValueExW(
            hkey,
            wide_name.as_ptr(),
            null_mut(),
            &mut reg_type,
            (&mut data as *mut u64).cast::<u8>(),
            &mut data_size,
        )
    };

    if res == ERROR_SUCCESS && reg_type == REG_QWORD && data_size == size_of::<u64>() as u32 {
        Some(data)
    } else {
        None
    }
}

fn key_has_active_session(hkey: HKEY) -> bool {
    let start = read_reg_qword(hkey, "LastUsedTimeStart").unwrap_or(0);
    let stop = read_reg_qword(hkey, "LastUsedTimeStop").unwrap_or(0);
    start > 0 && (stop == 0 || start > stop)
}

fn scan_consent_subkeys(parent: HKEY, depth: u8) -> bool {
    if key_has_active_session(parent) {
        return true;
    }
    if depth == 0 {
        return false;
    }

    let mut index: u32 = 0;
    let mut name_buf = [0u16; 260];

    loop {
        let mut name_len: u32 = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                parent,
                index,
                name_buf.as_mut_ptr(),
                &mut name_len,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };

        if res == ERROR_NO_MORE_ITEMS || res != ERROR_SUCCESS {
            break;
        }

        let mut subkey: HKEY = null_mut();
        let open_res =
            unsafe { RegOpenKeyExW(parent, name_buf.as_ptr(), 0, KEY_READ, &mut subkey) };
        if open_res == ERROR_SUCCESS {
            let _sub_guard = RegKeyGuard(subkey);
            if scan_consent_subkeys(subkey, depth - 1) {
                return true;
            }
        }

        index += 1;
    }

    false
}

fn is_camera_in_use() -> bool {
    let wide_path = to_wide_null(WEBCAM_CONSENT_STORE);
    let mut hkey: HKEY = null_mut();
    let res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide_path.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        )
    };

    if res != ERROR_SUCCESS {
        return false;
    }

    let _guard = RegKeyGuard(hkey);
    scan_consent_subkeys(hkey, 2)
}

fn read_hardware_state() -> CameraHardwareState {
    let device_available = is_camera_device_available();
    let in_use = if device_available {
        is_camera_in_use()
    } else {
        false
    };

    CameraHardwareState {
        device_available,
        in_use,
    }
}

fn emit_camera_state(app: &AppHandle, active: bool) {
    let _ = app.emit("camera-state-changed", CameraStatePayload { active });
}

fn open_notify_key() -> Option<RegKeyGuard> {
    let wide_path = to_wide_null(WEBCAM_CONSENT_STORE);
    let mut hkey: HKEY = null_mut();
    let res = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide_path.as_ptr(),
            0,
            KEY_READ | KEY_NOTIFY,
            &mut hkey,
        )
    };

    if res == ERROR_SUCCESS {
        Some(RegKeyGuard(hkey))
    } else {
        None
    }
}

pub fn start_camera_monitor(app: AppHandle) {
    thread::Builder::new()
        .name("camera-hardware-monitor".to_string())
        .spawn(move || {
            let mut prev = read_hardware_state();
            if prev.device_available && prev.in_use {
                emit_camera_state(&app, true);
            }

            let event_handle = unsafe { CreateEventW(null(), FALSE, FALSE, null()) };
            let _event_guard = HandleGuard(event_handle);
            let mut notify_key = open_notify_key();

            loop {
                if let Some(ref key_guard) = notify_key {
                    if !event_handle.is_null() {
                        let notify_res = unsafe {
                            RegNotifyChangeKeyValue(
                                key_guard.0,
                                TRUE,
                                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                                event_handle,
                                TRUE,
                            )
                        };

                        if notify_res == ERROR_SUCCESS {
                            let wait_res =
                                unsafe { WaitForSingleObject(event_handle, POLL_INTERVAL_MS) };
                            if wait_res == WAIT_OBJECT_0 {
                                thread::sleep(Duration::from_millis(25));
                            }
                        } else {
                            notify_key = open_notify_key();
                            thread::sleep(Duration::from_millis(POLL_INTERVAL_MS as u64));
                        }
                    } else {
                        thread::sleep(Duration::from_millis(POLL_INTERVAL_MS as u64));
                    }
                } else {
                    thread::sleep(Duration::from_millis(POLL_INTERVAL_MS as u64));
                    notify_key = open_notify_key();
                }

                let next = read_hardware_state();
                if next == prev {
                    continue;
                }

                let became_available = !prev.device_available && next.device_available;
                let became_unavailable = prev.device_available && !next.device_available;
                let became_in_use = !prev.in_use && next.in_use;
                let released = prev.in_use && !next.in_use;

                if next.device_available && (became_in_use || became_available) {
                    emit_camera_state(&app, true);
                } else if became_unavailable || released {
                    emit_camera_state(&app, false);
                }

                prev = next;
            }
        })
        .ok();
}
