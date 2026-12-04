use std::collections::HashMap;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackType;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use crate::backend::apps_discovery::{
    ensure_com_initialized, record_observed_media_session, resolve_display_name_for_source,
    stream_ref_to_data_url,
};
use crate::backend::foreground_app::{
    activate_source_window, current_foreground_state_key, identity_matches_source,
    inspect_desktop_visibility, is_desktop_visible, read_foreground_snapshot, ForegroundSnapshot,
    ProcessIdentity,
};
use crate::backend::settings_store::SettingsStore;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MusicStatePayload {
    pub active: bool,
    pub is_playing: bool,
    pub has_session: bool,
    pub status: String,
    pub title: String,
    pub artist: String,
    pub album_title: String,
    pub artwork: Option<String>,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub playback_rate: f64,
    pub source_app_id: Option<String>,
    pub source_app_name: Option<String>,
    pub source_in_foreground: bool,
    pub desktop_visible: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
}

impl Default for MusicStatePayload {
    fn default() -> Self {
        Self {
            active: false,
            is_playing: false,
            has_session: false,
            status: "stopped".to_string(),
            title: String::new(),
            artist: String::new(),
            album_title: String::new(),
            artwork: None,
            duration_ms: 0,
            position_ms: 0,
            playback_rate: 1.0,
            source_app_id: None,
            source_app_name: None,
            source_in_foreground: false,
            desktop_visible: false,
            can_play: false,
            can_pause: false,
            can_next: false,
            can_previous: false,
            can_seek: false,
        }
    }
}

pub struct MusicMonitorState {
    latest: RwLock<MusicStatePayload>,
    last_tracked_source: RwLock<Option<String>>,
    wake_tx: SyncSender<()>,
}

impl MusicMonitorState {
    pub fn get_latest(&self) -> MusicStatePayload {
        self.latest
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn wake(&self) {
        let _ = self.wake_tx.try_send(());
    }

    fn set_latest(&self, payload: MusicStatePayload) {
        if let Ok(mut guard) = self.latest.write() {
            *guard = payload;
        }
    }

    fn get_last_tracked_source(&self) -> Option<String> {
        self.last_tracked_source
            .read()
            .ok()
            .and_then(|g| g.clone())
    }

    fn set_last_tracked_source(&self, source: Option<String>) {
        if let Ok(mut guard) = self.last_tracked_source.write() {
            *guard = source;
        }
    }
}

struct CachedArtwork {
    key: String,
    data_url: Option<String>,
}

struct SessionSub {
    session: GlobalSystemMediaTransportControlsSession,
    playback_token: i64,
    media_token: i64,
    timeline_token: i64,
}

impl SessionSub {
    fn unsubscribe(self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.playback_token);
        let _ = self.session.RemoveMediaPropertiesChanged(self.media_token);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.timeline_token);
    }
}

pub fn start_music_monitor(
    app: AppHandle,
    settings: Arc<SettingsStore>,
) -> Arc<MusicMonitorState> {
    let (wake_tx, wake_rx) = mpsc::sync_channel::<()>(8);
    settings.set_music_wake_sender(wake_tx.clone());

    let state = Arc::new(MusicMonitorState {
        latest: RwLock::new(MusicStatePayload::default()),
        last_tracked_source: RwLock::new(None),
        wake_tx: wake_tx.clone(),
    });

    let thread_state = Arc::clone(&state);
    let fg_wake_tx = wake_tx.clone();
    thread::Builder::new()
        .name("foreground-window-watcher".to_string())
        .spawn(move || {
            let mut prev_key = (current_foreground_state_key(), is_desktop_visible());
            loop {
                thread::sleep(Duration::from_millis(120));
                let next_key = (current_foreground_state_key(), is_desktop_visible());
                if next_key != prev_key {
                    prev_key = next_key;
                    let _ = fg_wake_tx.try_send(());
                }
            }
        })
        .ok();

    thread::Builder::new()
        .name("music-gsmtc-monitor".to_string())
        .spawn(move || {
            run_monitor_loop(app, settings, thread_state, wake_rx, wake_tx);
        })
        .ok();

    state
}

fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

fn run_monitor_loop(
    app: AppHandle,
    settings: Arc<SettingsStore>,
    state: Arc<MusicMonitorState>,
    wake_rx: Receiver<()>,
    wake_tx: SyncSender<()>,
) {
    let ro_res = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    ensure_com_initialized();
    let elevated = is_current_process_elevated();
    eprintln!(
        "[MUSIC-DETECT] Starting Windows GSMTC monitor thread (winrt_init={:?}, elevated={})",
        ro_res, elevated
    );
    if elevated {
        eprintln!(
            "[MUSIC-DETECT] WARNING: Desktop Notch is running elevated as Administrator. Windows isolates GSMTC media sessions from non-elevated apps (like Brave). Launch un-elevated to detect user media sessions."
        );
    }

    let manager = loop {
        match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .and_then(|op| op.join())
        {
            Ok(mgr) => {
                eprintln!("[MUSIC-DETECT] GlobalSystemMediaTransportControlsSessionManager initialized");
                break mgr;
            }
            Err(err) => {
                eprintln!(
                    "[MUSIC-DETECT] RequestAsync failed (retrying in 2s): {:?}",
                    err
                );
                thread::sleep(Duration::from_secs(2));
            }
        }
    };

    let sessions_dirty = Arc::new(AtomicBool::new(true));

    let tx_sessions = wake_tx.clone();
    let dirty_sessions = Arc::clone(&sessions_dirty);
    if let Err(err) = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        eprintln!("[MUSIC-DETECT] GSMTC SessionsChanged event fired");
        dirty_sessions.store(true, Ordering::SeqCst);
        let _ = tx_sessions.try_send(());
        Ok(())
    })) {
        eprintln!("[MUSIC-DETECT] Failed to register SessionsChanged: {:?}", err);
    }

    let tx_current = wake_tx.clone();
    if let Err(err) = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        eprintln!("[MUSIC-DETECT] GSMTC CurrentSessionChanged event fired");
        let _ = tx_current.try_send(());
        Ok(())
    })) {
        eprintln!(
            "[MUSIC-DETECT] Failed to register CurrentSessionChanged: {:?}",
            err
        );
    }

    let mut session_subs: Vec<SessionSub> = Vec::new();
    let mut artwork_cache: Option<CachedArtwork> = None;
    let mut last_emitted = MusicStatePayload::default();
    let mut cached_fg_key: (isize, bool) = (-1, false);
    let mut last_non_self_fg: Option<ProcessIdentity> = None;
    let mut last_diag_signature = String::new();
    let mut last_fg_match_diag = String::new();

    // Initial subscription & snapshot.
    refresh_session_subscriptions(&manager, &mut session_subs, &wake_tx, &sessions_dirty);
    refresh_foreground_identity(&mut cached_fg_key, &mut last_non_self_fg);
    let mut initial = evaluate_music_state(
        &manager,
        &settings,
        &state,
        &mut artwork_cache,
        &mut last_diag_signature,
    );
    apply_foreground_visibility(&mut initial, last_non_self_fg.as_ref(), &mut last_fg_match_diag);
    state.set_latest(initial.clone());
    eprintln!(
        "[MUSIC-BACKEND] Initial snapshot: has_session={} status={} is_playing={} source_id={:?} source_in_fg={} title={:?}",
        initial.has_session,
        initial.status,
        initial.is_playing,
        initial.source_app_id,
        initial.source_in_foreground,
        initial.title
    );
    if initial != last_emitted {
        emit_music_state(&app, &initial);
        last_emitted = initial;
    }

    loop {
        let timeout_ms = if last_emitted.is_playing { 900 } else { 2000 };
        let _ = wake_rx.recv_timeout(Duration::from_millis(timeout_ms));
        // Coalesce burst notifications.
        while wake_rx.try_recv().is_ok() {}
        thread::sleep(Duration::from_millis(35));
        while wake_rx.try_recv().is_ok() {}

        refresh_session_subscriptions(&manager, &mut session_subs, &wake_tx, &sessions_dirty);
        refresh_foreground_identity(&mut cached_fg_key, &mut last_non_self_fg);

        let mut next = evaluate_music_state(
            &manager,
            &settings,
            &state,
            &mut artwork_cache,
            &mut last_diag_signature,
        );
        apply_foreground_visibility(&mut next, last_non_self_fg.as_ref(), &mut last_fg_match_diag);
        state.set_latest(next.clone());

        if should_emit_state(&last_emitted, &next) {
            eprintln!(
                "[MUSIC-BACKEND] State transition: has_session={} status={} is_playing={} source_id={:?} source_in_fg={} title={:?} artist={:?}",
                next.has_session,
                next.status,
                next.is_playing,
                next.source_app_id,
                next.source_in_foreground,
                next.title,
                next.artist
            );
            emit_music_state(&app, &next);
            last_emitted = next;
        }
    }
}

fn emit_music_state(app: &AppHandle, payload: &MusicStatePayload) {
    match app.emit("music-state-changed", payload) {
        Ok(()) => {
            eprintln!(
                "[MUSIC-TAURI] Emitted music-state-changed (hasSession={}, status={}, isPlaying={}, sourceInForeground={}, sourceAppId={:?})",
                payload.has_session,
                payload.status,
                payload.is_playing,
                payload.source_in_foreground,
                payload.source_app_id
            );
        }
        Err(err) => {
            eprintln!(
                "[MUSIC-TAURI] ERROR emitting music-state-changed: {:?}",
                err
            );
        }
    }
}

fn refresh_foreground_identity(
    cached_fg_key: &mut (isize, bool),
    last_non_self_fg: &mut Option<ProcessIdentity>,
) {
    let current = current_foreground_state_key();
    if current == *cached_fg_key {
        return;
    }
    *cached_fg_key = current;

    match read_foreground_snapshot() {
        ForegroundSnapshot::SelfWindow { hwnd } => {
            eprintln!(
                "[MUSIC-FOREGROUND] Foreground is Desktop Notch self window (hwnd=0x{:x}); keeping previous fg_exe={:?}",
                hwnd,
                last_non_self_fg.as_ref().map(|i| &i.exe_name)
            );
        }
        ForegroundSnapshot::Minimized { hwnd } => {
            eprintln!(
                "[MUSIC-FOREGROUND] Foreground window hwnd=0x{:x} is minimized (IsIconic=true); treating source as background",
                hwnd
            );
            *last_non_self_fg = None;
        }
        ForegroundSnapshot::OtherApp { hwnd, identity } => {
            eprintln!(
                "[MUSIC-FOREGROUND] Foreground changed hwnd=0x{:x} exe={:?} keys={:?}",
                hwnd,
                identity.as_ref().map(|i| &i.exe_name),
                identity.as_ref().map(|i| &i.match_keys)
            );
            *last_non_self_fg = identity;
        }
        ForegroundSnapshot::Unavailable { hwnd } => {
            eprintln!(
                "[MUSIC-FOREGROUND] Foreground unavailable (hwnd=0x{:x}); treating source as background",
                hwnd
            );
            *last_non_self_fg = None;
        }
    }
}

fn apply_foreground_visibility(
    payload: &mut MusicStatePayload,
    foreground_identity: Option<&ProcessIdentity>,
    last_fg_match_diag: &mut String,
) {
    if !payload.has_session {
        payload.source_in_foreground = false;
        payload.desktop_visible = false;
        let diag = "has_session=false -> desktop_visible=false reason=no_media_session";
        if diag != *last_fg_match_diag {
            eprintln!("[MEDIA-SESSION] exists=false source_app_id=None");
            eprintln!("[ISLAND-VISIBILITY] show=false reason=no_media_session");
            *last_fg_match_diag = diag.to_string();
        }
        return;
    }

    let desktop_info = inspect_desktop_visibility();
    payload.desktop_visible = desktop_info.desktop_visible;
    payload.source_in_foreground = match (payload.source_app_id.as_deref(), foreground_identity) {
        (Some(source_id), Some(fg)) => identity_matches_source(fg, source_id),
        _ => false,
    };

    let diag = format!(
        "session={:?} status={} desktop_visible={} reason={} fg_hwnd=0x{:x} fg_class={:?} fg_exe={:?} blocking={:?}",
        payload.source_app_id,
        payload.status,
        payload.desktop_visible,
        desktop_info.reason,
        desktop_info.fg_hwnd,
        desktop_info.fg_class,
        desktop_info.fg_exe,
        desktop_info.blocking_window
    );
    if diag != *last_fg_match_diag {
        eprintln!(
            "[MEDIA-SESSION] exists=true owner_id={:?} owner_name={:?}",
            payload.source_app_id, payload.source_app_name
        );
        eprintln!(
            "[MEDIA-PLAYBACK] status={} is_playing={}",
            payload.status, payload.is_playing
        );
        eprintln!(
            "[FOREGROUND-WINDOW] hwnd=0x{:x} class={:?} process={:?}",
            desktop_info.fg_hwnd, desktop_info.fg_class, desktop_info.fg_exe
        );
        eprintln!(
            "[DESKTOP-DETECT] visible={} reason={} blocking={:?}",
            desktop_info.desktop_visible, desktop_info.reason, desktop_info.blocking_window
        );
        eprintln!("[DESKTOP-STATE] desktop_visible={}", payload.desktop_visible);
        eprintln!(
            "[ISLAND-VISIBILITY] show={} (has_session={} && desktop_visible={})",
            payload.has_session && payload.desktop_visible,
            payload.has_session,
            payload.desktop_visible
        );
        *last_fg_match_diag = diag;
    }
}

fn refresh_session_subscriptions(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    subs: &mut Vec<SessionSub>,
    wake_tx: &SyncSender<()>,
    sessions_dirty: &AtomicBool,
) {
    let sessions = match manager.GetSessions() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("[MUSIC-DETECT] GetSessions failed during subscribe: {:?}", err);
            return;
        }
    };

    let count = sessions.Size().unwrap_or(0) as usize;
    let is_dirty = sessions_dirty.swap(false, Ordering::SeqCst);
    if !is_dirty && count == subs.len() {
        return;
    }

    for sub in subs.drain(..) {
        sub.unsubscribe();
    }

    eprintln!(
        "[MUSIC-DETECT] Refreshing GSMTC session subscriptions (count={})",
        count
    );

    for session in sessions {
        let src_label = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_else(|_| "<unknown>".to_string());

        let tx_p = wake_tx.clone();
        let src_p = src_label.clone();
        let playback_token = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                eprintln!("[MUSIC-SESSION] PlaybackInfoChanged for {:?}", src_p);
                let _ = tx_p.try_send(());
                Ok(())
            }))
            .unwrap_or_else(|err| {
                eprintln!(
                    "[MUSIC-SESSION] Failed PlaybackInfoChanged subscribe for {:?}: {:?}",
                    src_label, err
                );
                0
            });

        let tx_m = wake_tx.clone();
        let src_m = src_label.clone();
        let media_token = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                eprintln!("[MUSIC-SESSION] MediaPropertiesChanged for {:?}", src_m);
                let _ = tx_m.try_send(());
                Ok(())
            }))
            .unwrap_or(0);

        let tx_t = wake_tx.clone();
        let timeline_token = session
            .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx_t.try_send(());
                Ok(())
            }))
            .unwrap_or(0);

        subs.push(SessionSub {
            session,
            playback_token,
            media_token,
            timeline_token,
        });
    }
}

fn evaluate_music_state(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    settings: &SettingsStore,
    monitor_state: &MusicMonitorState,
    artwork_cache: &mut Option<CachedArtwork>,
    last_diag_signature: &mut String,
) -> MusicStatePayload {
    let sessions = match manager.GetSessions() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("[MUSIC-DETECT] GetSessions error: {:?}", err);
            monitor_state.set_last_tracked_source(None);
            return MusicStatePayload::default();
        }
    };

    let current_session = manager.GetCurrentSession().ok();
    let current_source_id = current_session
        .as_ref()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|s| s.to_string_lossy().trim().to_string());

    let mut diag_entries: Vec<String> = Vec::new();
    let mut playing_candidates: Vec<(u8, GlobalSystemMediaTransportControlsSession, String)> =
        Vec::new();
    let mut paused_by_source: HashMap<String, GlobalSystemMediaTransportControlsSession> =
        HashMap::new();

    let mut collected_sessions: Vec<GlobalSystemMediaTransportControlsSession> =
        sessions.into_iter().collect();
    if collected_sessions.is_empty() {
        if let Some(cur) = current_session {
            collected_sessions.push(cur);
        }
    }

    for session in collected_sessions {
        let raw_source = match session.SourceAppUserModelId() {
            Ok(src) => src,
            Err(err) => {
                eprintln!("[MUSIC-SESSION] Failed reading SourceAppUserModelId: {:?}", err);
                continue;
            }
        };
        let source_id = raw_source.to_string_lossy().trim().to_string();
        if source_id.is_empty() {
            eprintln!("[MUSIC-SESSION] Session skipped: empty SourceAppUserModelId");
            continue;
        }

        // Always record observed media sessions for Settings discovery.
        record_observed_media_session(&source_id);

        let app_enabled = settings.is_source_app_enabled(&source_id);
        let playback_info = match session.GetPlaybackInfo() {
            Ok(info) => info,
            Err(err) => {
                eprintln!(
                    "[MUSIC-SESSION] GetPlaybackInfo failed for {:?}: {:?}",
                    source_id, err
                );
                continue;
            }
        };
        let status = match playback_info.PlaybackStatus() {
            Ok(st) => st,
            Err(err) => {
                eprintln!(
                    "[MUSIC-SESSION] PlaybackStatus failed for {:?}: {:?}",
                    source_id, err
                );
                continue;
            }
        };

        let playback_type = playback_info
            .PlaybackType()
            .ok()
            .and_then(|r| r.Value().ok());

        diag_entries.push(format!(
            "{}(status={},type={:?},enabled={})",
            source_id, status.0, playback_type, app_enabled
        ));

        if !app_enabled {
            continue;
        }

        if playback_type == Some(MediaPlaybackType::Image) {
            continue;
        }

        if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
            let is_current = current_source_id
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case(&source_id))
                .unwrap_or(false);
            let is_music = playback_type == Some(MediaPlaybackType::Music);
            let priority = match (is_current, is_music) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            };
            playing_candidates.push((priority, session, source_id));
        } else if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
            paused_by_source.insert(source_id.to_lowercase(), session);
        }
    }

    let music_category_enabled = settings.is_music_category_enabled();
    let diag_sig = format!(
        "cat={};current={:?};sessions=[{}]",
        music_category_enabled,
        current_source_id,
        diag_entries.join(", ")
    );
    if diag_sig != *last_diag_signature {
        eprintln!("[MUSIC-SESSION] Discovered {}", diag_sig);
        *last_diag_signature = diag_sig;
    }

    if !music_category_enabled {
        monitor_state.set_last_tracked_source(None);
        return MusicStatePayload::default();
    }

    playing_candidates.sort_by_key(|(prio, _, _)| *prio);

    if let Some((_, session, source_id)) = playing_candidates.into_iter().next() {
        if let Some(payload) =
            build_payload_from_session(&session, &source_id, true, artwork_cache)
        {
            monitor_state.set_last_tracked_source(Some(source_id));
            return payload;
        }
    }

    if let Some(last_source) = monitor_state.get_last_tracked_source() {
        if settings.is_source_app_enabled(&last_source) {
            if let Some(paused_session) = paused_by_source.get(&last_source.to_lowercase()) {
                if let Some(payload) =
                    build_payload_from_session(paused_session, &last_source, false, artwork_cache)
                {
                    return payload;
                }
            }
        }
    }

    monitor_state.set_last_tracked_source(None);
    MusicStatePayload::default()
}

fn build_payload_from_session(
    session: &GlobalSystemMediaTransportControlsSession,
    source_id: &str,
    is_playing: bool,
    artwork_cache: &mut Option<CachedArtwork>,
) -> Option<MusicStatePayload> {
    let playback_info = session.GetPlaybackInfo().ok()?;
    let pb_status = playback_info.PlaybackStatus().ok()?;

    let media_props = match session.TryGetMediaPropertiesAsync() {
        Ok(op) => match op.join() {
            Ok(props) => Some(props),
            Err(err) => {
                eprintln!(
                    "[MUSIC-SESSION] TryGetMediaPropertiesAsync join failed for {:?}: {:?}",
                    source_id, err
                );
                None
            }
        },
        Err(err) => {
            eprintln!(
                "[MUSIC-SESSION] TryGetMediaPropertiesAsync failed for {:?}: {:?}",
                source_id, err
            );
            None
        }
    };

    if let Some(ref props) = media_props {
        if let Ok(ptype_ref) = props.PlaybackType() {
            if ptype_ref.Value().ok() == Some(MediaPlaybackType::Image) {
                return None;
            }
        }
    }

    let title = media_props
        .as_ref()
        .and_then(|p| p.Title().ok())
        .map(|s| s.to_string_lossy().trim().to_string())
        .unwrap_or_default();

    let artist = media_props
        .as_ref()
        .and_then(|p| {
            let a = p
                .Artist()
                .ok()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            if !a.is_empty() {
                return Some(a);
            }
            let aa = p
                .AlbumArtist()
                .ok()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            if !aa.is_empty() {
                return Some(aa);
            }
            p.Subtitle()
                .ok()
                .map(|s| s.to_string_lossy().trim().to_string())
        })
        .unwrap_or_default();

    let album_title = media_props
        .as_ref()
        .and_then(|p| p.AlbumTitle().ok())
        .map(|s| s.to_string_lossy().trim().to_string())
        .unwrap_or_default();

    let cache_key = format!("{}|{}|{}|{}", source_id, title, artist, album_title);
    let artwork = if let Some(ref cached) = artwork_cache {
        if cached.key == cache_key {
            cached.data_url.clone()
        } else {
            let loaded = media_props
                .as_ref()
                .and_then(|p| p.Thumbnail().ok())
                .and_then(|t| stream_ref_to_data_url(&t));
            *artwork_cache = Some(CachedArtwork {
                key: cache_key,
                data_url: loaded.clone(),
            });
            loaded
        }
    } else {
        let loaded = media_props
            .as_ref()
            .and_then(|p| p.Thumbnail().ok())
            .and_then(|t| stream_ref_to_data_url(&t));
        *artwork_cache = Some(CachedArtwork {
            key: cache_key,
            data_url: loaded.clone(),
        });
        loaded
    };

    let playback_rate = playback_info
        .PlaybackRate()
        .ok()
        .and_then(|r| r.Value().ok())
        .filter(|&r| r > 0.0 && r <= 4.0)
        .unwrap_or(1.0);

    let (duration_ms, position_ms) = read_timeline(session, is_playing, playback_rate);

    let controls = playback_info.Controls().ok();
    let can_toggle = controls
        .as_ref()
        .and_then(|c| c.IsPlayPauseToggleEnabled().ok())
        .unwrap_or(false);
    let can_play = controls
        .as_ref()
        .and_then(|c| c.IsPlayEnabled().ok())
        .unwrap_or(false)
        || can_toggle;
    let can_pause = controls
        .as_ref()
        .and_then(|c| c.IsPauseEnabled().ok())
        .unwrap_or(false)
        || can_toggle;
    let can_next = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(false);
    let can_previous = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(false);
    let can_seek = controls
        .as_ref()
        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);

    let status_str = match pb_status {
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => "playing",
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => "paused",
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed => "closed",
        _ => "stopped",
    };

    Some(MusicStatePayload {
        active: is_playing,
        is_playing,
        has_session: true,
        status: status_str.to_string(),
        title,
        artist,
        album_title,
        artwork,
        duration_ms,
        position_ms,
        playback_rate,
        source_app_id: Some(source_id.to_string()),
        source_app_name: Some(resolve_display_name_for_source(source_id)),
        source_in_foreground: false,
        desktop_visible: false,
        can_play,
        can_pause,
        can_next,
        can_previous,
        can_seek,
    })
}

fn read_timeline(
    session: &GlobalSystemMediaTransportControlsSession,
    is_playing: bool,
    playback_rate: f64,
) -> (u64, u64) {
    let Ok(timeline) = session.GetTimelineProperties() else {
        return (0, 0);
    };

    let start_ticks = timeline.StartTime().map(|t| t.Duration).unwrap_or(0);
    let end_ticks = timeline.EndTime().map(|t| t.Duration).unwrap_or(0);
    let pos_ticks = timeline.Position().map(|t| t.Duration).unwrap_or(0);
    let last_updated_ticks = timeline
        .LastUpdatedTime()
        .map(|d| d.UniversalTime)
        .unwrap_or(0);

    let span_ticks = (end_ticks - start_ticks).max(0);
    let duration_ms = (span_ticks / 10_000) as u64;

    let mut effective_pos = (pos_ticks - start_ticks).max(0);
    if is_playing && last_updated_ticks > 0 {
        let ft = unsafe { GetSystemTimeAsFileTime() };
        let now_ticks =
            ((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)) as i64;
        let elapsed_ticks = (now_ticks - last_updated_ticks).max(0);
        let scaled_elapsed = ((elapsed_ticks as f64) * playback_rate) as i64;
        effective_pos = effective_pos.saturating_add(scaled_elapsed);
    }

    if span_ticks > 0 {
        effective_pos = effective_pos.min(span_ticks);
    }

    let position_ms = (effective_pos.max(0) / 10_000) as u64;
    (duration_ms, position_ms)
}

fn should_emit_state(prev: &MusicStatePayload, next: &MusicStatePayload) -> bool {
    if prev.active != next.active
        || prev.is_playing != next.is_playing
        || prev.has_session != next.has_session
        || prev.status != next.status
        || prev.title != next.title
        || prev.artist != next.artist
        || prev.album_title != next.album_title
        || prev.artwork != next.artwork
        || prev.duration_ms != next.duration_ms
        || prev.source_app_id != next.source_app_id
        || prev.source_app_name != next.source_app_name
        || prev.source_in_foreground != next.source_in_foreground
        || prev.desktop_visible != next.desktop_visible
        || prev.can_play != next.can_play
        || prev.can_pause != next.can_pause
        || prev.can_next != next.can_next
        || prev.can_previous != next.can_previous
        || prev.can_seek != next.can_seek
    {
        return true;
    }

    if !next.is_playing && prev.position_ms != next.position_ms {
        return true;
    }

    // Re-sync if playback jumped (seek) or drifted noticeably (>1.5s).
    let drift = prev.position_ms.abs_diff(next.position_ms);
    drift > 1500
}

pub enum PlaybackCommand {
    PlayPause,
    Next,
    Previous,
    Seek(u64),
}

pub fn execute_playback_command(
    settings: &SettingsStore,
    monitor_state: &MusicMonitorState,
    cmd: PlaybackCommand,
) -> Result<(), String> {
    ensure_com_initialized();

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .and_then(|op| op.join())
        .map_err(|e| format!("Failed to access Windows media session manager: {e}"))?;

    let target = find_target_session(&manager, settings, monitor_state)
        .ok_or_else(|| "No eligible active media session".to_string())?;

    match cmd {
        PlaybackCommand::PlayPause => {
            let status = target
                .GetPlaybackInfo()
                .and_then(|p| p.PlaybackStatus())
                .unwrap_or(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped);

            let ok = if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                target
                    .TryPauseAsync()
                    .and_then(|op| op.join())
                    .unwrap_or(false)
                    || target
                        .TryTogglePlayPauseAsync()
                        .and_then(|op| op.join())
                        .unwrap_or(false)
            } else {
                target
                    .TryPlayAsync()
                    .and_then(|op| op.join())
                    .unwrap_or(false)
                    || target
                        .TryTogglePlayPauseAsync()
                        .and_then(|op| op.join())
                        .unwrap_or(false)
            };

            if !ok {
                return Err("Media session rejected Play/Pause command".to_string());
            }
        }
        PlaybackCommand::Next => {
            let _ = target
                .TrySkipNextAsync()
                .and_then(|op| op.join())
                .map_err(|e| format!("Skip next failed: {e}"))?;
        }
        PlaybackCommand::Previous => {
            let _ = target
                .TrySkipPreviousAsync()
                .and_then(|op| op.join())
                .map_err(|e| format!("Skip previous failed: {e}"))?;
        }
        PlaybackCommand::Seek(position_ms) => {
            let start_ticks = target
                .GetTimelineProperties()
                .and_then(|t| t.StartTime())
                .map(|t| t.Duration)
                .unwrap_or(0);
            let target_ticks = start_ticks.saturating_add((position_ms as i64).saturating_mul(10_000));
            let _ = target
                .TryChangePlaybackPositionAsync(target_ticks)
                .and_then(|op| op.join())
                .map_err(|e| format!("Seek failed: {e}"))?;
        }
    }

    monitor_state.wake();
    Ok(())
}

pub fn activate_current_music_source(monitor_state: &MusicMonitorState) -> Result<bool, String> {
    ensure_com_initialized();

    let latest = monitor_state.get_latest();
    let source_app_id = latest
        .source_app_id
        .or_else(|| monitor_state.get_last_tracked_source());

    let Some(source_id) = source_app_id else {
        return Ok(false);
    };

    let track_title = (!latest.title.trim().is_empty()).then_some(latest.title.as_str());
    let activated = activate_source_window(&source_id, track_title)?;
    if activated {
        monitor_state.wake();
    }
    Ok(activated)
}

fn find_target_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    settings: &SettingsStore,
    monitor_state: &MusicMonitorState,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let sessions = manager.GetSessions().ok()?;
    let target_source = monitor_state.get_latest().source_app_id.or_else(|| {
        monitor_state.get_last_tracked_source()
    });

    if let Some(ref wanted) = target_source {
        for session in &sessions {
            if let Ok(src) = session.SourceAppUserModelId() {
                let s = src.to_string_lossy();
                if s.eq_ignore_ascii_case(wanted) && settings.is_source_app_enabled(&s) {
                    return Some(session);
                }
            }
        }
    }

    if let Ok(current) = manager.GetCurrentSession() {
        if let Ok(src) = current.SourceAppUserModelId() {
            if settings.is_source_app_enabled(&src.to_string_lossy()) {
                return Some(current);
            }
        }
    }

    for session in sessions {
        if let Ok(src) = session.SourceAppUserModelId() {
            if settings.is_source_app_enabled(&src.to_string_lossy()) {
                return Some(session);
            }
        }
    }

    None
}
