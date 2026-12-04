use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use base64::Engine;
use serde::Serialize;
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Foundation::Size;
use windows::Management::Deployment::PackageManager;
use windows::Storage::Streams::{DataReader, IInputStream, IRandomAccessStreamReference};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::{
    ExtractIconExW, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

use crate::backend::settings_store::{normalize_source_keys, SettingsStore};

const MAX_STREAM_BYTES: u64 = 4 * 1024 * 1024;

const KNOWN_MEDIA_TOKENS: &[&str] = &[
    "spotify",
    "applemusic",
    "apple music",
    "itunes",
    "zunemusic",
    "windows media player",
    "media player",
    "groove music",
    "vlc",
    "foobar2000",
    "musicbee",
    "aimp",
    "tidal",
    "deezer",
    "amazon music",
    "amazonmusic",
    "soundcloud",
    "audacious",
    "winamp",
    "mediamonkey",
    "clementine",
    "strawberry",
    "potplayer",
    "mpc-hc",
    "mpc-be",
    "kodi",
    "plex",
    "plexamp",
    "qobuz",
    "chrome",
    "google chrome",
    "msedge",
    "microsoft edge",
    "firefox",
    "mozilla firefox",
    "brave",
    "opera",
    "vivaldi",
    "arc",
    "zen",
    "youtube music",
    "youtubemusic",
    "cider",
    "dopamine",
    "harmonoid",
    "nuclear",
    "feishin",
    "sonixd",
    "yandex music",
    "qqmusic",
    "netease",
];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub source: String,
    pub media_support: String,
    pub enabled: bool,
    pub match_keys: Vec<String>,
    pub publisher: Option<String>,
}

#[derive(Clone)]
struct RawDiscoveredApp {
    id: String,
    name: String,
    icon: Option<String>,
    source: String,
    match_keys: Vec<String>,
    publisher: Option<String>,
}

static OBSERVED_SESSIONS: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
static DISCOVERY_CACHE: OnceLock<RwLock<Option<Vec<RawDiscoveredApp>>>> = OnceLock::new();

fn observed_sessions_map() -> &'static RwLock<HashMap<String, String>> {
    OBSERVED_SESSIONS.get_or_init(|| RwLock::new(HashMap::new()))
}

fn discovery_cache() -> &'static RwLock<Option<Vec<RawDiscoveredApp>>> {
    DISCOVERY_CACHE.get_or_init(|| RwLock::new(None))
}

pub fn ensure_com_initialized() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn record_observed_media_session(source_app_id: &str) {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut guard) = observed_sessions_map().write() {
        guard.insert(trimmed.to_lowercase(), trimmed.to_string());
    }
}

pub fn resolve_display_name_for_source(source_app_id: &str) -> String {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return "Media Player".to_string();
    }

    let source_keys = normalize_source_keys(trimmed);
    if let Ok(cache) = discovery_cache().read() {
        if let Some(ref apps) = *cache {
            for app in apps {
                if app
                    .match_keys
                    .iter()
                    .any(|k| source_keys.iter().any(|sk| sk == k))
                {
                    return app.name.clone();
                }
            }
        }
    }

    derive_friendly_name_from_source(trimmed)
}

pub fn resolve_match_keys_for_source(source_app_id: &str) -> Vec<String> {
    let mut keys = normalize_source_keys(source_app_id);
    if let Ok(cache) = discovery_cache().read() {
        if let Some(ref apps) = *cache {
            for app in apps {
                if app
                    .match_keys
                    .iter()
                    .any(|k| keys.iter().any(|sk| sk == k))
                {
                    for k in &app.match_keys {
                        if !keys.contains(k) {
                            keys.push(k.clone());
                        }
                    }
                }
            }
        }
    }
    keys
}

pub fn derive_friendly_name_from_source(source_app_id: &str) -> String {
    let trimmed = source_app_id.trim();
    if trimmed.is_empty() {
        return "Media Player".to_string();
    }

    // UWP AUMID e.g. "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
    if let Some((family, app_part)) = trimmed.split_once('!') {
        let pkg = family.split('_').next().unwrap_or(family);
        let lower_app = app_part.to_lowercase();
        if lower_app != "app" && lower_app != "application" && !app_part.is_empty() {
            return prettify_identifier(app_part);
        }
        let short_pkg = pkg.rsplit('.').next().unwrap_or(pkg);
        return prettify_identifier(short_pkg);
    }

    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    let stem = file
        .strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file);
    prettify_identifier(stem)
}

fn prettify_identifier(raw: &str) -> String {
    let lower = raw.to_lowercase();
    match lower.as_str() {
        "spotify" | "spotifymusic" => "Spotify".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "firefox" => "Mozilla Firefox".to_string(),
        "zunemusic" => "Media Player".to_string(),
        "applemusicwin" | "applemusic" => "Apple Music".to_string(),
        "vlc" => "VLC media player".to_string(),
        "foobar2000" => "foobar2000".to_string(),
        "musicbee" => "MusicBee".to_string(),
        _ => {
            let mut chars = raw.chars();
            match chars.next() {
                None => "Media Player".to_string(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        }
    }
}

pub fn stream_ref_to_data_url(stream_ref: &IRandomAccessStreamReference) -> Option<String> {
    let stream = stream_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_STREAM_BYTES {
        return None;
    }

    let content_type = stream
        .ContentType()
        .ok()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let input_stream: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input_stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()?;
    if loaded == 0 {
        return None;
    }

    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;

    let mime = detect_image_mime(&content_type, &bytes);
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

fn detect_image_mime<'a>(hint: &str, bytes: &[u8]) -> &'a str {
    let lower = hint.trim().to_lowercase();
    if lower == "image/png" {
        return "image/png";
    }
    if lower == "image/jpeg" || lower == "image/jpg" {
        return "image/jpeg";
    }
    if lower == "image/webp" {
        return "image/webp";
    }
    if lower == "image/gif" {
        return "image/gif";
    }
    if lower == "image/bmp" {
        return "image/bmp";
    }

    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else {
        "image/png"
    }
}

pub fn discover_installed_apps(settings: &SettingsStore, force_refresh: bool) -> Vec<InstalledApp> {
    ensure_com_initialized();

    let mut raw_apps = if !force_refresh {
        discovery_cache()
            .read()
            .ok()
            .and_then(|c| c.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    if raw_apps.is_empty() {
        raw_apps = scan_all_installed_apps();
        if let Ok(mut cache) = discovery_cache().write() {
            *cache = Some(raw_apps.clone());
        }
    }

    let observed = observed_sessions_map()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();

    // Ensure any actively observed GSMTC session appears even if not in registry/Store.
    for (norm_source, raw_source) in &observed {
        let source_keys = normalize_source_keys(raw_source);
        let already_present = raw_apps.iter().any(|app| {
            app.match_keys
                .iter()
                .any(|k| source_keys.iter().any(|sk| sk == k))
        });

        if !already_present {
            raw_apps.push(RawDiscoveredApp {
                id: format!("session:{norm_source}"),
                name: derive_friendly_name_from_source(raw_source),
                icon: None,
                source: "media-session".to_string(),
                match_keys: source_keys,
                publisher: None,
            });
        }
    }

    let mut result: Vec<InstalledApp> = raw_apps
        .into_iter()
        .map(|app| {
            let is_observed = observed.values().any(|raw_src| {
                let sk = normalize_source_keys(raw_src);
                app.match_keys.iter().any(|k| sk.iter().any(|s| s == k))
            });

            let media_support = if is_observed {
                "active-session".to_string()
            } else if is_known_media_app(&app.name, &app.match_keys) {
                "supported".to_string()
            } else {
                "unsupported".to_string()
            };

            let enabled = match settings.get_app_preference(&app.id, &app.match_keys) {
                Some(pref) => pref,
                None => media_support != "unsupported",
            };

            InstalledApp {
                id: app.id,
                name: app.name,
                icon: app.icon,
                source: app.source,
                media_support,
                enabled,
                match_keys: app.match_keys,
                publisher: app.publisher,
            }
        })
        .collect();

    result.sort_by(|a, b| {
        support_rank(&a.media_support)
            .cmp(&support_rank(&b.media_support))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    result
}

fn support_rank(support: &str) -> u8 {
    match support {
        "active-session" => 0,
        "supported" => 1,
        _ => 2,
    }
}

fn is_known_media_app(name: &str, match_keys: &[String]) -> bool {
    let lower_name = name.to_lowercase();
    if KNOWN_MEDIA_TOKENS
        .iter()
        .any(|token| lower_name.contains(token))
    {
        return true;
    }

    match_keys.iter().any(|key| {
        KNOWN_MEDIA_TOKENS
            .iter()
            .any(|token| key == token || key.contains(token))
    })
}

fn scan_all_installed_apps() -> Vec<RawDiscoveredApp> {
    let mut apps = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    // 1. Store / UWP / MSIX apps (provides exact AUMIDs for GSMTC matching + app logos).
    for app in scan_uwp_packages() {
        let name_key = normalize_name_key(&app.name);
        if seen_ids.insert(app.id.clone()) && seen_names.insert(name_key) {
            apps.push(app);
        }
    }

    // 2. Win32 Uninstall registry hives (64-bit, 32-bit WOW64, current user).
    let reg_roots = [
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_64KEY,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_32KEY,
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ,
        ),
    ];

    for (root, path, access) in reg_roots {
        for app in scan_uninstall_key(root, path, access) {
            let name_key = normalize_name_key(&app.name);
            if let Some(existing) = apps
                .iter_mut()
                .find(|e| normalize_name_key(&e.name) == name_key)
            {
                // Merge match_keys and fill missing icon/publisher.
                for k in app.match_keys {
                    if !existing.match_keys.contains(&k) {
                        existing.match_keys.push(k);
                    }
                }
                if existing.icon.is_none() {
                    existing.icon = app.icon;
                }
                if existing.publisher.is_none() {
                    existing.publisher = app.publisher;
                }
                continue;
            }

            if seen_ids.insert(app.id.clone()) && seen_names.insert(name_key) {
                apps.push(app);
            }
        }
    }

    apps
}

fn normalize_name_key(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn scan_uwp_packages() -> Vec<RawDiscoveredApp> {
    let mut results = Vec::new();
    let Ok(pm) = PackageManager::new() else {
        return results;
    };
    let Ok(packages) = pm.FindPackagesByUserSecurityId(&HSTRING::new()) else {
        return results;
    };

    for pkg in packages {
        if pkg.IsFramework().unwrap_or(false)
            || pkg.IsResourcePackage().unwrap_or(false)
            || pkg.IsBundle().unwrap_or(false)
        {
            continue;
        }

        let entries = match pkg.GetAppListEntriesAsync() {
            Ok(op) => match op.join() {
                Ok(list) => list,
                Err(_) => continue,
            },
            Err(_) => continue,
        };

        for entry in entries {
            let display_info = match entry.DisplayInfo() {
                Ok(info) => info,
                Err(_) => continue,
            };

            let name = display_info
                .DisplayName()
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }

            let aumid = entry
                .AppInfo()
                .and_then(|info| info.AppUserModelId())
                .map(|s| s.to_string_lossy().trim().to_string())
                .unwrap_or_default();
            if aumid.is_empty() {
                continue;
            }

            let icon = display_info
                .GetLogo(Size {
                    Width: 48.0,
                    Height: 48.0,
                })
                .ok()
                .and_then(|logo| logo.cast::<IRandomAccessStreamReference>().ok())
                .and_then(|r| stream_ref_to_data_url(&r));

            let publisher = pkg
                .Id()
                .and_then(|id| id.Publisher())
                .ok()
                .map(|s| s.to_string_lossy())
                .and_then(|raw| parse_publisher_cn(&raw));

            let mut match_keys = normalize_source_keys(&aumid);
            let name_token = name.trim().to_lowercase();
            if name_token.len() >= 3 && !match_keys.contains(&name_token) {
                match_keys.push(name_token);
            }

            results.push(RawDiscoveredApp {
                id: format!("aumid:{}", aumid.to_lowercase()),
                name,
                icon,
                source: "store".to_string(),
                match_keys,
                publisher,
            });
        }
    }

    results
}

fn parse_publisher_cn(distinguished_name: &str) -> Option<String> {
    for part in distinguished_name.split(',') {
        let trimmed = part.trim();
        if let Some(cn) = trimmed.strip_prefix("CN=") {
            let cleaned = cn.trim().trim_matches('"').to_string();
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn scan_uninstall_key(root: HKEY, subkey_path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Vec<RawDiscoveredApp> {
    let mut apps = Vec::new();
    let wide_path = to_wide_null(subkey_path);
    let mut hkey = HKEY::default();

    let open_res = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(wide_path.as_ptr()),
            Some(0),
            access,
            &mut hkey,
        )
    };
    if open_res != ERROR_SUCCESS {
        return apps;
    }
    let _guard = RegKeyGuard(hkey);

    let mut index: u32 = 0;
    let mut name_buf = [0u16; 260];

    loop {
        let mut name_len = name_buf.len() as u32;
        let enum_res = unsafe {
            RegEnumKeyExW(
                hkey,
                index,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if enum_res == ERROR_NO_MORE_ITEMS || enum_res != ERROR_SUCCESS {
            break;
        }
        index += 1;

        let subkey_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let mut app_key = HKEY::default();
        let sub_res = unsafe {
            RegOpenKeyExW(
                hkey,
                PCWSTR(name_buf.as_ptr()),
                Some(0),
                access,
                &mut app_key,
            )
        };
        if sub_res != ERROR_SUCCESS {
            continue;
        }
        let _app_guard = RegKeyGuard(app_key);

        if read_reg_dword(app_key, "SystemComponent").unwrap_or(0) == 1 {
            continue;
        }
        if read_reg_string(app_key, "ParentKeyName").is_some() {
            continue;
        }
        if let Some(rel) = read_reg_string(app_key, "ReleaseType") {
            let rel_lower = rel.to_lowercase();
            if rel_lower.contains("update") || rel_lower.contains("hotfix") {
                continue;
            }
        }

        let Some(display_name) = read_reg_string(app_key, "DisplayName") else {
            continue;
        };
        let display_name = display_name.trim().to_string();
        if display_name.is_empty() {
            continue;
        }

        let publisher = read_reg_string(app_key, "Publisher")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let display_icon = read_reg_string(app_key, "DisplayIcon");
        let install_location = read_reg_string(app_key, "InstallLocation");
        let uninstall_string = read_reg_string(app_key, "UninstallString");

        let (icon_path, icon_index) = display_icon
            .as_deref()
            .map(parse_icon_spec)
            .unwrap_or((None, 0));

        let is_browser_pwa = uninstall_string
            .as_deref()
            .map(|u| {
                let lower = u.to_lowercase();
                lower.contains("--uninstall-app-id=")
                    || lower.contains("--app-id=")
                    || lower.contains("chrome_proxy.exe")
            })
            .unwrap_or(false);

        let exe_candidate = if is_browser_pwa {
            None
        } else {
            icon_path
                .clone()
                .filter(|p| p.to_lowercase().ends_with(".exe"))
                .or_else(|| {
                    uninstall_string
                        .as_deref()
                        .and_then(extract_exe_from_command)
                })
                .or_else(|| {
                    install_location
                        .as_deref()
                        .and_then(|dir| find_exe_in_dir(dir, &display_name))
                })
        };

        let icon = icon_path
            .as_deref()
            .and_then(|p| load_icon_data_url(p, icon_index))
            .or_else(|| {
                exe_candidate
                    .as_deref()
                    .and_then(|p| load_icon_data_url(p, 0))
            });

        let mut match_keys = Vec::new();
        if let Some(ref exe) = exe_candidate {
            for k in normalize_source_keys(exe) {
                if !match_keys.contains(&k) {
                    match_keys.push(k);
                }
            }
        }
        if is_browser_pwa {
            if let Some(app_id) = uninstall_string.as_deref().and_then(extract_pwa_app_id) {
                if !match_keys.contains(&app_id) {
                    match_keys.push(app_id);
                }
            }
        }
        let name_stem = display_name.to_lowercase();
        if name_stem.len() >= 3 && !match_keys.contains(&name_stem) {
            match_keys.push(name_stem);
        }

        apps.push(RawDiscoveredApp {
            id: format!("win32:{}", subkey_name.to_lowercase()),
            name: display_name,
            icon,
            source: "desktop".to_string(),
            match_keys,
            publisher,
        });
    }

    apps
}

fn read_reg_dword(hkey: HKEY, value_name: &str) -> Option<u32> {
    let wide = to_wide_null(value_name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut data: u32 = 0;
    let mut size = size_of::<u32>() as u32;

    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some((&mut data as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
    };
    if res == ERROR_SUCCESS && val_type == REG_DWORD && size == size_of::<u32>() as u32 {
        Some(data)
    } else {
        None
    }
}

fn read_reg_string(hkey: HKEY, value_name: &str) -> Option<String> {
    let wide = to_wide_null(value_name);
    let mut val_type = REG_VALUE_TYPE::default();
    let mut size: u32 = 0;

    let probe = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut size),
        )
    };
    if probe != ERROR_SUCCESS || size == 0 || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
        return None;
    }

    let mut buf = vec![0u8; size as usize];
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if res != ERROR_SUCCESS || size < 2 {
        return None;
    }

    let u16_slice: Vec<u16> = buf[..size as usize]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16_slice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(u16_slice.len());
    let raw = String::from_utf16_lossy(&u16_slice[..end]);

    if val_type == REG_EXPAND_SZ {
        Some(expand_env_vars(&raw))
    } else {
        Some(raw)
    }
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_first = &rest[start + 1..];
        if let Some(end) = after_first.find('%') {
            let var_name = &after_first[..end];
            if let Ok(val) = std::env::var(var_name) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var_name);
                out.push('%');
            }
            rest = &after_first[end + 1..];
        } else {
            out.push('%');
            out.push_str(after_first);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn parse_icon_spec(raw: &str) -> (Option<String>, i32) {
    let expanded = expand_env_vars(raw.trim());
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return (None, 0);
    }

    if let Some(stripped) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = stripped.find('"') {
            let path = stripped[..end_quote].trim().to_string();
            let rest = stripped[end_quote + 1..].trim();
            let idx = rest
                .strip_prefix(',')
                .and_then(|s| s.trim().parse::<i32>().ok())
                .unwrap_or(0);
            return (Some(path), idx);
        }
    }

    if let Some((path_part, idx_part)) = trimmed.rsplit_once(',') {
        if let Ok(idx) = idx_part.trim().parse::<i32>() {
            return (Some(path_part.trim().to_string()), idx);
        }
    }

    (Some(trimmed.to_string()), 0)
}

fn extract_exe_from_command(raw: &str) -> Option<String> {
    let expanded = expand_env_vars(raw.trim());
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }

    let candidate = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else if let Some(idx) = trimmed.to_lowercase().find(".exe") {
        &trimmed[..idx + 4]
    } else {
        trimmed.split_whitespace().next().unwrap_or("")
    };

    let candidate = candidate.trim();
    if candidate.to_lowercase().ends_with(".exe") {
        // Ignore generic msiexec/uninstaller stubs as app identity if possible.
        let lower = candidate.to_lowercase();
        if lower.ends_with("msiexec.exe") || lower.contains("unins") {
            return None;
        }
        Some(candidate.to_string())
    } else {
        None
    }
}

fn extract_pwa_app_id(raw: &str) -> Option<String> {
    let lower = raw.to_lowercase();
    for flag in ["--uninstall-app-id=", "--app-id="] {
        if let Some(idx) = lower.find(flag) {
            let rest = &lower[idx + flag.len()..];
            let token = rest
                .split(|c: char| c.is_whitespace() || c == '"')
                .next()
                .unwrap_or("")
                .trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    None
}

fn find_exe_in_dir(dir: &str, app_name: &str) -> Option<String> {
    let expanded = expand_env_vars(dir.trim().trim_matches('"'));
    let path = Path::new(&expanded);
    if !path.is_dir() {
        return None;
    }
    let name_lower = normalize_name_key(app_name);
    let entries = fs::read_dir(path).ok()?;
    let mut fallback: Option<String> = None;

    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("exe")) != Some(true) {
            continue;
        }
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let stem_lower = stem.to_lowercase();
        if stem_lower.contains("unins") || stem_lower.contains("update") {
            continue;
        }
        let p_str = p.to_string_lossy().to_string();
        if !name_lower.is_empty() && normalize_name_key(stem).contains(&name_lower) {
            return Some(p_str);
        }
        if fallback.is_none() {
            fallback = Some(p_str);
        }
    }

    fallback
}

struct IconGuard(HICON);

impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0 .0));
            }
        }
    }
}

struct ScreenDcGuard(HDC);

impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

fn load_icon_data_url(path_str: &str, icon_index: i32) -> Option<String> {
    let path = Path::new(path_str);
    if !path.exists() {
        return None;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    if ext == "png" || ext == "jpg" || ext == "jpeg" || ext == "webp" {
        let bytes = fs::read(path).ok()?;
        if bytes.is_empty() || bytes.len() > MAX_STREAM_BYTES as usize {
            return None;
        }
        let mime = detect_image_mime("", &bytes);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        return Some(format!("data:{mime};base64,{encoded}"));
    }

    let wide = to_wide_null(path_str);
    let mut hicon = HICON::default();

    unsafe {
        let count = ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            icon_index,
            Some(&mut hicon),
            None,
            1,
        );
        if count == 0 || hicon.is_invalid() {
            let mut sfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut sfi),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if res != 0 && !sfi.hIcon.is_invalid() {
                hicon = sfi.hIcon;
            }
        }
    }

    if hicon.is_invalid() {
        return None;
    }
    let _icon_guard = IconGuard(hicon);
    hicon_to_png_data_url(hicon)
}

fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
    let mut icon_info = ICONINFO::default();
    unsafe {
        GetIconInfo(hicon, &mut icon_info).ok()?;
    }
    let _color_guard = BitmapGuard(icon_info.hbmColor);
    let _mask_guard = BitmapGuard(icon_info.hbmMask);

    let target_bmp = if !icon_info.hbmColor.is_invalid() {
        icon_info.hbmColor
    } else {
        icon_info.hbmMask
    };
    if target_bmp.is_invalid() {
        return None;
    }

    let mut bmp = BITMAP::default();
    let obj_bytes = unsafe {
        GetObjectW(
            HGDIOBJ(target_bmp.0),
            size_of::<BITMAP>() as i32,
            Some((&mut bmp as *mut BITMAP).cast()),
        )
    };
    if obj_bytes == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;
    if width > 256 || height > 256 {
        return None;
    }

    let hdc = unsafe { GetDC(None) };
    if hdc.is_invalid() {
        return None;
    }
    let _dc_guard = ScreenDcGuard(hdc);

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        GetDIBits(
            hdc,
            target_bmp,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return None;
    }

    let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    let mut rgba = vec![0u8; bgra.len()];
    for (dst, src) in rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = if has_alpha { src[3] } else { 255 };
    }

    let png_bytes = encode_rgba_png(width, height, &rgba)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    Some(format!("data:image/png;base64,{encoded}"))
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let row_len = (width as usize) * 4 + 1;
    let raw_len = row_len * (height as usize);
    let mut raw = Vec::with_capacity(raw_len);
    for row in rgba.chunks_exact((width as usize) * 4) {
        raw.push(0); // PNG filter type 0 (None)
        raw.extend_from_slice(row);
    }

    // Build uncompressed zlib stream (RFC 1950 + stored deflate blocks).
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);

    let mut offset = 0;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = offset + chunk_len == raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len_u16 = chunk_len as u16;
        let nlen_u16 = !len_u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&nlen_u16.to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);

    Some(png)
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(chunk_type);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
