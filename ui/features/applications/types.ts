import type { BatterySettings } from "../battery/types";

export type ActivityCategoryKey =
  | "music"
  | "notifications"
  | "calls"
  | "downloads"
  | "timers";

export interface ActivitySettings {
  music: boolean;
  notifications: boolean;
  calls: boolean;
  downloads: boolean;
  timers: boolean;
}

export interface AppSettings {
  activities: ActivitySettings;
  battery: BatterySettings;
  appPreferences: Record<string, boolean>;
}

export type MediaSupportStatus =
  | "active-session"
  | "supported"
  | "unsupported";

export interface InstalledApp {
  id: string;
  name: string;
  icon: string | null;
  source: "store" | "desktop" | "media-session";
  mediaSupport: MediaSupportStatus;
  enabled: boolean;
  matchKeys: string[];
  publisher: string | null;
}
