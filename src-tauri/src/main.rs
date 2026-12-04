#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../../backend/mod.rs"]
mod backend;

#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use tauri::{Manager, State};

#[cfg(windows)]
struct AppState {
    settings: Arc<backend::SettingsStore>,
    music: Arc<backend::MusicMonitorState>,
    battery: Arc<backend::BatteryMonitorState>,
    interaction: Arc<backend::WindowInteractionState>,
}

#[cfg(windows)]
#[tauri::command]
fn get_music_state(state: State<'_, AppState>) -> backend::MusicStatePayload {
    let payload = state.music.get_latest();
    eprintln!(
        "[MUSIC-TAURI] get_music_state invoked -> hasSession={}, status={}, isPlaying={}, sourceInForeground={}, sourceAppId={:?}",
        payload.has_session,
        payload.status,
        payload.is_playing,
        payload.source_in_foreground,
        payload.source_app_id
    );
    payload
}

#[cfg(windows)]
#[tauri::command]
fn get_battery_state(state: State<'_, AppState>) -> backend::BatteryStatePayload {
    state.battery.get_latest()
}

#[cfg(windows)]
#[tauri::command]
fn log_frontend_diag(message: String) {
    eprintln!("{message}");
}

#[cfg(windows)]
#[tauri::command]
async fn music_play_pause(state: State<'_, AppState>) -> Result<(), String> {
    let settings = Arc::clone(&state.settings);
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        backend::execute_playback_command(&settings, &music, backend::PlaybackCommand::PlayPause)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn music_next(state: State<'_, AppState>) -> Result<(), String> {
    let settings = Arc::clone(&state.settings);
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        backend::execute_playback_command(&settings, &music, backend::PlaybackCommand::Next)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn music_previous(state: State<'_, AppState>) -> Result<(), String> {
    let settings = Arc::clone(&state.settings);
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        backend::execute_playback_command(&settings, &music, backend::PlaybackCommand::Previous)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn music_seek(state: State<'_, AppState>, position_ms: u64) -> Result<(), String> {
    let settings = Arc::clone(&state.settings);
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        backend::execute_playback_command(
            &settings,
            &music,
            backend::PlaybackCommand::Seek(position_ms),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn activate_music_source(state: State<'_, AppState>) -> Result<bool, String> {
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || backend::activate_current_music_source(&music))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn get_app_volume(state: State<'_, AppState>) -> Result<backend::AppVolumeState, String> {
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        let source_app_id = music.get_latest().source_app_id;
        backend::get_source_app_volume(source_app_id.as_deref())
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(windows)]
#[tauri::command]
async fn set_app_volume(
    state: State<'_, AppState>,
    volume: u8,
) -> Result<backend::AppVolumeState, String> {
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        let source_app_id = music.get_latest().source_app_id;
        backend::set_source_app_volume(source_app_id.as_deref(), volume)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn set_app_mute(
    state: State<'_, AppState>,
    muted: bool,
) -> Result<backend::AppVolumeState, String> {
    let music = Arc::clone(&state.music);
    tauri::async_runtime::spawn_blocking(move || {
        let source_app_id = music.get_latest().source_app_id;
        backend::set_source_app_mute(source_app_id.as_deref(), muted)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> backend::PublicSettings {
    state.settings.get_public_settings()
}

#[cfg(windows)]
#[tauri::command]
fn set_activity_enabled(
    state: State<'_, AppState>,
    category: String,
    enabled: bool,
) -> backend::PublicSettings {
    state.settings.set_activity_enabled(&category, enabled)
}

#[cfg(windows)]
#[tauri::command]
fn set_battery_setting(
    state: State<'_, AppState>,
    key: String,
    enabled: bool,
) -> backend::PublicSettings {
    state.settings.set_battery_setting(&key, enabled)
}

#[cfg(windows)]
#[tauri::command]
fn set_app_enabled(
    state: State<'_, AppState>,
    app_id: String,
    match_keys: Vec<String>,
    enabled: bool,
) -> backend::PublicSettings {
    state
        .settings
        .set_app_enabled(&app_id, &match_keys, enabled)
}

#[cfg(windows)]
#[tauri::command]
async fn get_installed_apps(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Vec<backend::InstalledApp>, String> {
    let settings = Arc::clone(&state.settings);
    let force_refresh = refresh.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        backend::discover_installed_apps(&settings, force_refresh)
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(windows)]
#[tauri::command]
fn set_interactive_rect(
    state: State<'_, AppState>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    dismissible: bool,
) {
    state.interaction.update_region(backend::InteractiveRegion {
        x,
        y,
        width,
        height,
        dismissible,
    });
}

fn main() {
    let builder = tauri::Builder::default().setup(|app| {
        #[cfg(windows)]
        {
            let handle = app.handle().clone();
            let settings = Arc::new(backend::SettingsStore::new(&handle));
            let music = backend::start_music_monitor(handle.clone(), Arc::clone(&settings));
            let battery = backend::start_battery_monitor(handle.clone());
            let interaction = Arc::new(backend::WindowInteractionState::new());

            backend::start_cursor_hit_test(handle.clone(), interaction.region_handle());
            backend::start_camera_monitor(handle.clone());

            // Pre-warm installed apps discovery cache in the background after startup.
            let warmup_settings = Arc::clone(&settings);
            std::thread::Builder::new()
                .name("apps-discovery-warmup".to_string())
                .spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1200));
                    let _ = backend::discover_installed_apps(&warmup_settings, false);
                })
                .ok();

            app.manage(AppState {
                settings,
                music,
                battery,
                interaction,
            });
        }
        Ok(())
    });

    #[cfg(windows)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        get_music_state,
        get_battery_state,
        log_frontend_diag,
        music_play_pause,
        music_next,
        music_previous,
        music_seek,
        activate_music_source,
        get_app_volume,
        set_app_volume,
        set_app_mute,
        get_settings,
        set_activity_enabled,
        set_battery_setting,
        set_app_enabled,
        get_installed_apps,
        set_interactive_rect,
    ]);

    builder
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
