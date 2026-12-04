import { invoke } from "@tauri-apps/api/core";
import { createDefaultBatterySettings, createDefaultBatteryState } from "./batteryService";
import type {
  ActiveBatteryNotification,
  BatteryNotificationKind,
  BatterySettings,
  BatteryStatePayload,
} from "./types";

const TEMPORARY_DURATION_MS = 10_000;

const PRIORITY_ORDER: BatteryNotificationKind[] = [
  "critical",
  "low",
  "charger",
  "fully-charged",
  "battery-saver-on",
  "battery-saver-off",
];

interface PendingEntry {
  kind: BatteryNotificationKind;
  expiresAt: number | null;
}

export interface BatteryActivityController {
  updateState(next: BatteryStatePayload): void;
  updateSettings(next: BatterySettings): void;
  getState(): BatteryStatePayload;
  getSettings(): BatterySettings;
  getActiveNotification(): ActiveBatteryNotification | null;
  destroy(): void;
}

export function createBatteryActivityController(
  onChange: () => void
): BatteryActivityController {
  let currentState: BatteryStatePayload = createDefaultBatteryState();
  let settings: BatterySettings = createDefaultBatterySettings();
  let hasInitialState = false;

  let lowWarningTriggered = false;
  let fullyChargedTriggered = false;

  const activeEntries = new Map<BatteryNotificationKind, PendingEntry>();
  let expiryTimer: number | null = null;

  const clearExpiryTimer = (): void => {
    if (expiryTimer !== null) {
      window.clearTimeout(expiryTimer);
      expiryTimer = null;
    }
  };

  const pruneExpired = (now: number): boolean => {
    let removed = false;
    for (const [kind, entry] of activeEntries.entries()) {
      if (entry.expiresAt !== null && entry.expiresAt <= now) {
        activeEntries.delete(kind);
        removed = true;
      }
    }
    return removed;
  };

  const scheduleNextExpiry = (): void => {
    clearExpiryTimer();
    const now = Date.now();
    let soonest: number | null = null;

    for (const entry of activeEntries.values()) {
      if (entry.expiresAt !== null) {
        if (soonest === null || entry.expiresAt < soonest) {
          soonest = entry.expiresAt;
        }
      }
    }

    if (soonest !== null) {
      const delay = Math.max(16, soonest - now);
      expiryTimer = window.setTimeout(() => {
        expiryTimer = null;
        pruneExpired(Date.now());
        scheduleNextExpiry();
        onChange();
      }, delay);
    }
  };

  const triggerTemporary = (kind: BatteryNotificationKind, now: number): void => {
    activeEntries.set(kind, {
      kind,
      expiresAt: now + TEMPORARY_DURATION_MS,
    });
  };

  const isKindEnabled = (kind: BatteryNotificationKind): boolean => {
    if (!settings.masterEnabled) {
      return false;
    }
    switch (kind) {
      case "critical":
        return settings.criticalBattery;
      case "low":
        return settings.lowBattery;
      case "charger":
        return settings.chargerConnected;
      case "fully-charged":
        return settings.fullyCharged;
      case "battery-saver-on":
      case "battery-saver-off":
        return settings.batterySaver;
    }
  };

  const buildNotification = (
    kind: BatteryNotificationKind
  ): ActiveBatteryNotification => {
    const pct = currentState.percentage;
    const showPercentage = settings.showPercentage && pct !== null;

    switch (kind) {
      case "critical":
        return {
          kind,
          label: "Critical Battery",
          percentage: pct,
          showPercentage,
          accentColor: "#ef4444",
          isCritical: true,
        };
      case "low":
        return {
          kind,
          label: "Low Battery",
          percentage: pct,
          showPercentage,
          accentColor: "#f59e0b",
          isCritical: false,
        };
      case "charger":
        return {
          kind,
          label: "Charging",
          percentage: pct,
          showPercentage,
          accentColor: "#22c55e",
          isCritical: false,
        };
      case "fully-charged":
        return {
          kind,
          label: "Fully Charged",
          percentage: pct,
          showPercentage,
          accentColor: "#22c55e",
          isCritical: false,
        };
      case "battery-saver-on":
        return {
          kind,
          label: "Battery Saver On",
          percentage: pct,
          showPercentage: false,
          accentColor: "#f59e0b",
          isCritical: false,
        };
      case "battery-saver-off":
        return {
          kind,
          label: "Battery Saver Off",
          percentage: pct,
          showPercentage: false,
          accentColor: "#94a3b8",
          isCritical: false,
        };
    }
  };

  return {
    updateState(next: BatteryStatePayload): void {
      const prev = currentState;
      currentState = next;
      const now = Date.now();
      pruneExpired(now);

      if (!next.batteryPresent) {
        activeEntries.clear();
        lowWarningTriggered = false;
        fullyChargedTriggered = false;
        hasInitialState = true;
        scheduleNextExpiry();
        onChange();
        return;
      }

      // 1. Critical battery condition (persists until battery recovers above native critical threshold).
      const isCriticalCondition =
        next.criticalThreshold !== null &&
        next.percentage !== null &&
        next.percentage <= next.criticalThreshold;

      if (isCriticalCondition) {
        activeEntries.set("critical", { kind: "critical", expiresAt: null });
      } else {
        activeEntries.delete("critical");
      }

      // 2. Native low battery threshold (latched until battery recovers above threshold).
      if (next.lowThreshold !== null && next.percentage !== null) {
        if (next.percentage > next.lowThreshold) {
          lowWarningTriggered = false;
        } else if (!next.acOnline && !lowWarningTriggered && !isCriticalCondition) {
          lowWarningTriggered = true;
          if (hasInitialState) {
            triggerTemporary("low", now);
          }
        } else if (!next.acOnline && next.percentage <= next.lowThreshold) {
          lowWarningTriggered = true;
        }
      }

      // 3. Charger connected (do NOT show charger-disconnected notification).
      if (hasInitialState && !prev.acOnline && next.acOnline && !next.isFullyCharged) {
        void invoke("log_frontend_diag", {
          message: `[BATTERY-ACTIVITY] trigger charger pct=${next.percentage}`,
        }).catch(() => {});
        triggerTemporary("charger", now);
      }

      // 4. Fully charged (latched until no longer fully charged).
      if (next.isFullyCharged) {
        if (hasInitialState && !fullyChargedTriggered) {
          void invoke("log_frontend_diag", {
            message: `[BATTERY-ACTIVITY] trigger fully-charged pct=${next.percentage} master=${settings.masterEnabled} fullyChargedSetting=${settings.fullyCharged}`,
          }).catch(() => {});
          activeEntries.delete("charger");
          triggerTemporary("fully-charged", now);
        } else {
          void invoke("log_frontend_diag", {
            message: `[BATTERY-ACTIVITY] skipped fully-charged hasInitial=${hasInitialState} alreadyTriggered=${fullyChargedTriggered}`,
          }).catch(() => {});
        }
        fullyChargedTriggered = true;
      } else {
        fullyChargedTriggered = false;
      }

      // 5. Battery Saver On / Off transitions.
      if (hasInitialState && prev.batterySaver !== next.batterySaver) {
        if (next.batterySaver) {
          activeEntries.delete("battery-saver-off");
          triggerTemporary("battery-saver-on", now);
        } else {
          activeEntries.delete("battery-saver-on");
          triggerTemporary("battery-saver-off", now);
        }
      }

      hasInitialState = true;
      scheduleNextExpiry();
      onChange();
    },

    updateSettings(next: BatterySettings): void {
      settings = { ...next };
      onChange();
    },

    getState(): BatteryStatePayload {
      return currentState;
    },

    getSettings(): BatterySettings {
      return settings;
    },

    getActiveNotification(): ActiveBatteryNotification | null {
      pruneExpired(Date.now());
      for (const kind of PRIORITY_ORDER) {
        if (activeEntries.has(kind) && isKindEnabled(kind)) {
          return buildNotification(kind);
        }
      }
      return null;
    },

    destroy(): void {
      clearExpiryTimer();
      activeEntries.clear();
    },
  };
}
