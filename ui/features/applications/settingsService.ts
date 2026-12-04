import { invoke } from "@tauri-apps/api/core";
import { createDefaultBatterySettings } from "../battery/batteryService";
import type { ActivityCategoryKey, AppSettings } from "./types";

export function createDefaultSettings(): AppSettings {
  return {
    activities: {
      music: true,
      notifications: false,
      calls: false,
      downloads: false,
      timers: false,
    },
    battery: createDefaultBatterySettings(),
    appPreferences: {},
  };
}

export async function getSettings(): Promise<AppSettings> {
  try {
    return await invoke<AppSettings>("get_settings");
  } catch {
    return createDefaultSettings();
  }
}

export async function setActivityEnabled(
  category: ActivityCategoryKey,
  enabled: boolean
): Promise<AppSettings> {
  return invoke<AppSettings>("set_activity_enabled", { category, enabled });
}

export async function setAppEnabled(
  appId: string,
  matchKeys: string[],
  enabled: boolean
): Promise<AppSettings> {
  return invoke<AppSettings>("set_app_enabled", {
    appId,
    matchKeys,
    enabled,
  });
}
