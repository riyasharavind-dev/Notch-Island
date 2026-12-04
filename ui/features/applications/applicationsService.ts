import { invoke } from "@tauri-apps/api/core";
import type { InstalledApp } from "./types";

export async function getInstalledApps(
  refresh = false
): Promise<InstalledApp[]> {
  return invoke<InstalledApp[]>("get_installed_apps", { refresh });
}
