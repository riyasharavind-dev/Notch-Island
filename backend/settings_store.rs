use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::sync::{Mutex, RwLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySettings {
    pub music: bool,
    pub notifications: bool,
    pub calls: bool,
    pub downloads: bool,
    pub timers: bool,
}

impl Default for ActivitySettings {
    fn default() -> Self {
        Self {
            music: true,
            notifications: false,
            calls: false,
            downloads: false,
            timers: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatterySettings {
    #[serde(default = "default_true")]
    pub master_enabled: bool,
    #[serde(default = "default_true")]
    pub charger_connected: bool,
    #[serde(default = "default_true")]
    pub low_battery: bool,
    #[serde(default = "default_true")]
    pub critical_battery: bool,
    #[serde(default = "default_true")]
    pub battery_saver: bool,
    #[serde(default = "default_true")]
    pub fully_charged: bool,
    #[serde(default = "default_true")]
    pub show_percentage: bool,
}

fn default_true() -> bool {
    true
}

impl Default for BatterySettings {
    fn default() -> Self {
        Self {
            master_enabled: true,
            charger_connected: true,
            low_battery: true,
            critical_battery: true,
            battery_saver: true,
            fully_charged: true,
            show_percentage: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSettings {
    #[serde(default)]
    pub activities: ActivitySettings,
    #[serde(default)]
    pub battery: BatterySettings,
    #[serde(default)]
    pub app_preferences: HashMap<String, bool>,
    #[serde(default)]
    pub match_key_preferences: HashMap<String, bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    pub activities: ActivitySettings,
    pub battery: BatterySettings,
    pub app_preferences: HashMap<String, bool>,
}

pub struct SettingsStore {
    config_path: PathBuf,
    state: RwLock<PersistedSettings>,
    music_wake_tx: Mutex<Option<SyncSender<()>>>,
}

impl SettingsStore {
    pub fn new(app: &AppHandle) -> Self {
        let config_dir = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| fallback_config_dir());
        let config_path = config_dir.join("settings.json");

        let mut loaded = load_from_disk(&config_path).unwrap_or_default();
        // Keep unimplemented future activity flags off.
        loaded.activities.notifications = false;
        loaded.activities.calls = false;
        loaded.activities.downloads = false;
        loaded.activities.timers = false;

        Self {
            config_path,
            state: RwLock::new(loaded),
            music_wake_tx: Mutex::new(None),
        }
    }

    pub fn set_music_wake_sender(&self, tx: SyncSender<()>) {
        if let Ok(mut guard) = self.music_wake_tx.lock() {
            *guard = Some(tx);
        }
    }

    fn wake_music_monitor(&self) {
        if let Ok(guard) = self.music_wake_tx.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.try_send(());
            }
        }
    }

    pub fn get_public_settings(&self) -> PublicSettings {
        let guard = self.state.read().expect("settings rwlock poisoned");
        PublicSettings {
            activities: guard.activities.clone(),
            battery: guard.battery.clone(),
            app_preferences: guard.app_preferences.clone(),
        }
    }

    pub fn is_music_category_enabled(&self) -> bool {
        self.state
            .read()
            .map(|g| g.activities.music)
            .unwrap_or(true)
    }

    pub fn set_activity_enabled(&self, category: &str, enabled: bool) -> PublicSettings {
        {
            let mut guard = self.state.write().expect("settings rwlock poisoned");
            if category == "music" {
                guard.activities.music = enabled;
            }
            save_to_disk(&self.config_path, &guard);
        }
        self.wake_music_monitor();
        self.get_public_settings()
    }

    pub fn set_battery_setting(&self, key: &str, enabled: bool) -> PublicSettings {
        {
            let mut guard = self.state.write().expect("settings rwlock poisoned");
            match key {
                "masterEnabled" => guard.battery.master_enabled = enabled,
                "chargerConnected" => guard.battery.charger_connected = enabled,
                "lowBattery" => guard.battery.low_battery = enabled,
                "criticalBattery" => guard.battery.critical_battery = enabled,
                "batterySaver" => guard.battery.battery_saver = enabled,
                "fullyCharged" => guard.battery.fully_charged = enabled,
                "showPercentage" => guard.battery.show_percentage = enabled,
                _ => {}
            }
            save_to_disk(&self.config_path, &guard);
        }
        self.get_public_settings()
    }

    pub fn get_app_preference(&self, app_id: &str, match_keys: &[String]) -> Option<bool> {
        let guard = self.state.read().expect("settings rwlock poisoned");
        if let Some(&v) = guard.app_preferences.get(app_id) {
            return Some(v);
        }
        for key in match_keys {
            if let Some(&v) = guard.match_key_preferences.get(key) {
                return Some(v);
            }
        }
        None
    }

    pub fn set_app_enabled(&self, app_id: &str, match_keys: &[String], enabled: bool) -> PublicSettings {
        {
            let mut guard = self.state.write().expect("settings rwlock poisoned");
            guard.app_preferences.insert(app_id.to_string(), enabled);
            for key in match_keys {
                if !key.is_empty() {
                    guard.match_key_preferences.insert(key.clone(), enabled);
                }
            }
            save_to_disk(&self.config_path, &guard);
        }
        self.wake_music_monitor();
        self.get_public_settings()
    }

    /// Evaluates whether a GSMTC `SourceAppUserModelId` is permitted to appear in the Music Island.
    pub fn is_source_app_enabled(&self, source_app_id: &str) -> bool {
        let guard = self.state.read().expect("settings rwlock poisoned");
        let keys = normalize_source_keys(source_app_id);

        for key in &keys {
            if let Some(&enabled) = guard.match_key_preferences.get(key) {
                return enabled;
            }
        }

        let session_id = format!("session:{}", source_app_id.trim().to_lowercase());
        if let Some(&enabled) = guard.app_preferences.get(&session_id) {
            return enabled;
        }

        // Default to enabled for active Windows media sessions unless explicitly disabled.
        true
    }
}

pub fn normalize_source_keys(source_id: &str) -> Vec<String> {
    let trimmed = source_id.trim().to_lowercase();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut keys = Vec::new();
    push_unique(&mut keys, trimmed.clone());

    // Handle file paths like "C:\...\Spotify.exe"
    if let Some(file_name) = trimmed.rsplit(['\\', '/']).next() {
        if !file_name.is_empty() && file_name != trimmed {
            push_unique(&mut keys, file_name.to_string());
        }
        if let Some(stem) = file_name.strip_suffix(".exe") {
            if stem.len() >= 2 {
                push_unique(&mut keys, stem.to_string());
            }
        }
    }

    // Handle UWP AUMIDs like "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
    if let Some((family, app_part)) = trimmed.split_once('!') {
        if !family.is_empty() {
            push_unique(&mut keys, family.to_string());
            if let Some((pkg_name, _publisher)) = family.split_once('_') {
                if pkg_name.len() >= 3 {
                    push_unique(&mut keys, pkg_name.to_string());
                }
            }
        }
        if !app_part.is_empty() && app_part != "app" && app_part != "application" && app_part.len() >= 3 {
            push_unique(&mut keys, app_part.to_string());
        }
    } else if !trimmed.ends_with(".exe") && trimmed.contains('.') {
        // Handle desktop AUMIDs like "BraveSoftware.Brave-Browser" or "Brave.Q234"
        for segment in trimmed.split(['.', '-', '_']) {
            if segment.len() >= 3
                && !matches!(
                    segment,
                    "app"
                        | "application"
                        | "browser"
                        | "software"
                        | "desktop"
                        | "client"
                        | "player"
                        | "windows"
                        | "microsoft"
                )
            {
                push_unique(&mut keys, segment.to_string());
            }
        }
    }

    keys
}

fn push_unique(vec: &mut Vec<String>, item: String) {
    if !item.is_empty() && !vec.contains(&item) {
        vec.push(item);
    }
}

fn fallback_config_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local_app_data).join("DesktopNotch")
    } else {
        std::env::temp_dir().join("DesktopNotch")
    }
}

fn load_from_disk(path: &PathBuf) -> Option<PersistedSettings> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_to_disk(path: &PathBuf, settings: &PersistedSettings) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, json);
    }
}
