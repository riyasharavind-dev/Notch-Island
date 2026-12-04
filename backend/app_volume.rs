use serde::Serialize;
use windows::core::Interface;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, AudioSessionStateExpired,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::backend::foreground_app::{identity_matches_source, read_process_identity};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppVolumeState {
    pub available: bool,
    pub volume: u8,
    pub muted: bool,
    pub source_app_id: Option<String>,
}

impl AppVolumeState {
    pub fn unavailable(source_app_id: Option<String>) -> Self {
        Self {
            available: false,
            volume: 0,
            muted: false,
            source_app_id,
        }
    }
}

struct MatchedSession {
    is_active: bool,
    simple_volume: ISimpleAudioVolume,
}

fn ensure_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn find_matching_sessions(source_app_id: &str) -> Result<Vec<MatchedSession>, String> {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    ensure_com();

    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("CoCreateInstance(MMDeviceEnumerator) failed: {e}"))?;

    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }
        .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;

    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("IMMDevice::Activate(IAudioSessionManager2) failed: {e}"))?;

    let session_enum = unsafe { manager.GetSessionEnumerator() }
        .map_err(|e| format!("GetSessionEnumerator failed: {e}"))?;

    let count = unsafe { session_enum.GetCount() }
        .map_err(|e| format!("IAudioSessionEnumerator::GetCount failed: {e}"))?;

    let self_pid = std::process::id();
    let mut matches = Vec::new();

    for idx in 0..count {
        let Ok(control) = (unsafe { session_enum.GetSession(idx) }) else {
            continue;
        };
        let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
            continue;
        };

        if unsafe { control2.IsSystemSoundsSession() } == S_OK {
            continue;
        }

        let Ok(state) = (unsafe { control2.GetState() }) else {
            continue;
        };
        if state == AudioSessionStateExpired {
            continue;
        }

        let Ok(pid) = (unsafe { control2.GetProcessId() }) else {
            continue;
        };
        if pid == 0 || pid == self_pid {
            continue;
        }

        let Some(identity) = read_process_identity(pid) else {
            continue;
        };

        if !identity_matches_source(&identity, trimmed) {
            continue;
        }

        if let Ok(simple_volume) = control.cast::<ISimpleAudioVolume>() {
            matches.push(MatchedSession {
                is_active: state == AudioSessionStateActive,
                simple_volume,
            });
        }
    }

    // Prefer active audio sessions over inactive ones.
    matches.sort_by_key(|s| !s.is_active);
    Ok(matches)
}

fn read_session_state(
    session: &MatchedSession,
    source_app_id: Option<String>,
) -> Result<AppVolumeState, String> {
    let raw_level = unsafe { session.simple_volume.GetMasterVolume() }
        .map_err(|e| format!("GetMasterVolume failed: {e}"))?;
    let muted = unsafe { session.simple_volume.GetMute() }
        .map_err(|e| format!("GetMute failed: {e}"))?
        .as_bool();

    let pct = (raw_level.clamp(0.0, 1.0) * 100.0).round() as u8;
    Ok(AppVolumeState {
        available: true,
        volume: pct.min(100),
        muted,
        source_app_id,
    })
}

pub fn get_source_app_volume(source_app_id: Option<&str>) -> AppVolumeState {
    let Some(app_id) = source_app_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return AppVolumeState::unavailable(None);
    };

    let Ok(sessions) = find_matching_sessions(app_id) else {
        return AppVolumeState::unavailable(Some(app_id.to_string()));
    };

    for session in &sessions {
        if let Ok(state) = read_session_state(session, Some(app_id.to_string())) {
            return state;
        }
    }

    AppVolumeState::unavailable(Some(app_id.to_string()))
}

pub fn set_source_app_volume(
    source_app_id: Option<&str>,
    volume_percent: u8,
) -> Result<AppVolumeState, String> {
    let app_id = source_app_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No active media source application".to_string())?;

    let sessions = find_matching_sessions(app_id)?;
    if sessions.is_empty() {
        return Ok(AppVolumeState::unavailable(Some(app_id.to_string())));
    }

    let clamped = volume_percent.min(100);
    let level = f32::from(clamped) / 100.0;

    let mut applied = false;
    for session in &sessions {
        if unsafe {
            session
                .simple_volume
                .SetMasterVolume(level, std::ptr::null())
        }
        .is_ok()
        {
            applied = true;
        }
    }

    if !applied {
        return Err("Failed to set application audio session volume".to_string());
    }

    Ok(get_source_app_volume(Some(app_id)))
}

pub fn set_source_app_mute(
    source_app_id: Option<&str>,
    muted: bool,
) -> Result<AppVolumeState, String> {
    let app_id = source_app_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No active media source application".to_string())?;

    let sessions = find_matching_sessions(app_id)?;
    if sessions.is_empty() {
        return Ok(AppVolumeState::unavailable(Some(app_id.to_string())));
    }

    let mut applied = false;
    for session in &sessions {
        if unsafe { session.simple_volume.SetMute(muted, std::ptr::null()) }.is_ok() {
            applied = true;
        }
    }

    if !applied {
        return Err("Failed to mute/unmute application audio session".to_string());
    }

    Ok(get_source_app_volume(Some(app_id)))
}
