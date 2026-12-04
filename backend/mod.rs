pub mod app_volume;
pub mod apps_discovery;
pub mod battery_monitor;
pub mod camera_monitor;
pub mod foreground_app;
pub mod music_monitor;
pub mod settings_store;
pub mod window_interaction;

pub use app_volume::{
    get_source_app_volume, set_source_app_mute, set_source_app_volume, AppVolumeState,
};
pub use apps_discovery::{discover_installed_apps, InstalledApp};
pub use battery_monitor::{start_battery_monitor, BatteryMonitorState, BatteryStatePayload};
pub use camera_monitor::start_camera_monitor;
pub use music_monitor::{
    activate_current_music_source, execute_playback_command, start_music_monitor,
    MusicMonitorState, MusicStatePayload, PlaybackCommand,
};
pub use settings_store::{PublicSettings, SettingsStore};
pub use window_interaction::{start_cursor_hit_test, InteractiveRegion, WindowInteractionState};
