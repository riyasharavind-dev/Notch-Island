import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppSettings } from "../applications/types";
import type {
  BatterySettingKey,
  BatterySettings,
  BatteryStatePayload,
} from "./types";

export function createDefaultBatterySettings(): BatterySettings {
  return {
    masterEnabled: true,
    chargerConnected: true,
    lowBattery: true,
    criticalBattery: true,
    batterySaver: true,
    fullyCharged: true,
    showPercentage: true,
  };
}

export function createDefaultBatteryState(): BatteryStatePayload {
  return {
    batteryPresent: false,
    percentage: null,
    acOnline: false,
    isCharging: false,
    isDischarging: false,
    isFullyCharged: false,
    batterySaver: false,
    lowThreshold: null,
    criticalThreshold: null,
    estimatedRemainingSeconds: null,
    estimatedTimeToFullSeconds: null,
    thresholdsError: null,
    powerStatusError: null,
  };
}

export async function getBatteryState(): Promise<BatteryStatePayload> {
  try {
    const state = await invoke<BatteryStatePayload>("get_battery_state");
    void invoke("log_frontend_diag", {
      message: `[BATTERY-FRONTEND] getBatteryState -> pct=${state.percentage} ac=${state.acOnline} charging=${state.isCharging} full=${state.isFullyCharged} saver=${state.batterySaver}`,
    }).catch(() => {});
    return state;
  } catch {
    return createDefaultBatteryState();
  }
}

export async function subscribeBatteryState(
  onUpdate: (state: BatteryStatePayload) => void
): Promise<UnlistenFn> {
  const unlisten = await listen<BatteryStatePayload>(
    "battery-state-changed",
    (event) => {
      const s = event.payload;
      void invoke("log_frontend_diag", {
        message: `[BATTERY-FRONTEND] battery-state-changed -> pct=${s.percentage} ac=${s.acOnline} charging=${s.isCharging} full=${s.isFullyCharged} saver=${s.batterySaver}`,
      }).catch(() => {});
      onUpdate(s);
    }
  );

  const initial = await getBatteryState();
  onUpdate(initial);

  return unlisten;
}

export async function setBatterySetting(
  key: BatterySettingKey,
  enabled: boolean
): Promise<AppSettings> {
  return invoke<AppSettings>("set_battery_setting", { key, enabled });
}

export function formatDurationSeconds(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds <= 0) {
    return "Unavailable";
  }
  const totalMinutes = Math.round(seconds / 60);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  return `${minutes}m`;
}
