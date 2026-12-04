import { createDefaultBatterySettings } from "../applications/settingsService";
import type { BatterySettings } from "../applications/types";
import { createDefaultBatteryState } from "./batteryService";
import type {
  BatteryActivity,
  BatteryNotificationKind,
  BatteryState,
} from "./types";

const TEMPORARY_DURATION_MS = 10_000;

interface NotificationMeta {
  priority: number;
  label: string;
  accentColor: string;
  persistent: boolean;
}

const NOTIFICATION_META: Record<BatteryNotificationKind, NotificationMeta> = {
  "critical-battery": {
    priority: 1,
    label: "Critical Battery",
    accentColor: "#ef4444",
    persistent: true,
  },
  "low-battery": {
    priority: 2,
    label: "Low Battery",
    accentColor: "#f59e0b",
    persistent: false,
  },
  "charger-connected": {
    priority: 3,
    label: "Charging",
    accentColor: "#34d399",
    persistent: false,
  },
  "fully-charged": {
    priority: 4,
    label: "Fully Charged",
    accentColor: "#34d399",
    persistent: false,
  },
  "battery-saver-on": {
    priority: 5,
    label: "Battery Saver On",
    accentColor: "#fbbf24",
    persistent: false,
  },
  "battery-saver-off": {
    priority: 5,
    label: "Battery Saver Off",
    accentColor: "#94a3b8",
    persistent: false,
  },
};

export interface BatteryActivityManager {
  updateBatteryState(next: BatteryState): void;
  updateSettings(next: BatterySettings): void;
  getActiveActivity(): BatteryActivity | null;
  getBatteryState(): BatteryState;
  destroy(): void;
}

export function createBatteryActivityManager(
  onActivityChange: () => void
): BatteryActivityManager {
  let state: BatteryState = createDefaultBatteryState();
  let prevState: BatteryState | null = null;
  let settings: BatterySettings = createDefaultBatterySettings();

  let criticalActive = false;
  let lowBatteryNotified = false;
  let fullyChargedNotified = false;

  const temporaryEvents = new Map<BatteryNotificationKind, number>();
  let expiryTimer: number | null = null;

  function clearTimer(): void {
    if (expiryTimer !== null) {
      window.clearTimeout(expiryTimer);
      expiryTimer = null;
    }
  }

  function pruneAndSchedule(): void {
    clearTimer();
    const now = Date.now();
    let nextExpiry: number | null = null;

    for (const [kind, expiresAt] of temporaryEvents.entries()) {
      if (expiresAt <= now) {
        temporaryEvents.delete(kind);
      } else if (nextExpiry === null || expiresAt < nextExpiry) {
        nextExpiry = expiresAt;
      }
    }

    if (nextExpiry !== null) {
      const delay = Math.max(20, nextExpiry - now);
      expiryTimer = window.setTimeout(() => {
        pruneAndSchedule();
        onActivityChange();
      }, delay);
    }
  }

  function triggerTemporary(kind: BatteryNotificationKind): void {
    temporaryEvents.set(kind, Date.now() + TEMPORARY_DURATION_MS);
    pruneAndSchedule();
  }

  function isKindEnabled(kind: BatteryNotificationKind): boolean {
    if (!settings.masterEnabled) {
      return false;
    }
    switch (kind) {
      case "critical-battery":
        return settings.criticalBattery;
      case "low-battery":
        return settings.lowBattery;
      case "charger-connected":
        return settings.chargerConnected;
      case "fully-charged":
        return settings.fullyCharged;
      case "battery-saver-on":
      case "battery-saver-off":
        return settings.batterySaver;
    }
  }

  function evaluateTransitions(next: BatteryState): void {
    if (!next.hasBattery) {
      criticalActive = false;
      lowBatteryNotified = false;
      fullyChargedNotified = false;
      temporaryEvents.clear();
      clearTimer();
      prevState = next;
      return;
    }

    const pct = next.percentage;
    const critThresh = next.criticalBatteryThreshold;
    const lowThresh = next.lowBatteryThreshold;

    // 1. Critical battery detection (native threshold only, never hardcoded).
    if (pct !== null && critThresh !== null) {
      if (!next.acConnected && pct <= critThresh) {
        criticalActive = true;
      } else if (pct > critThresh || next.acConnected) {
        criticalActive = false;
      }
    } else {
      criticalActive = false;
    }

    // 2. Low battery detection (native threshold only, never hardcoded).
    if (pct !== null && lowThresh !== null) {
      if (pct > lowThresh) {
        lowBatteryNotified = false;
      } else if (!next.acConnected && !lowBatteryNotified) {
        lowBatteryNotified = true;
        if (!criticalActive && isKindEnabled("low-battery")) {
          triggerTemporary("low-battery");
        }
      }
    } else {
      lowBatteryNotified = false;
    }

    // 3. Charger connected (no charger-disconnected notification).
    if (prevState !== null && !prevState.acConnected && next.acConnected) {
      if (isKindEnabled("charger-connected")) {
        triggerTemporary("charger-connected");
      }
    }

    // 4. Fully charged detection (edge-triggered, no repeats while remaining full).
    if (!next.isFullyCharged) {
      fullyChargedNotified = false;
    } else if (!fullyChargedNotified) {
      fullyChargedNotified = true;
      if (prevState !== null && isKindEnabled("fully-charged")) {
        triggerTemporary("fully-charged");
      }
    }

    // 5. Battery Saver On/Off transitions.
    if (prevState !== null && prevState.batterySaverOn !== next.batterySaverOn) {
      if (isKindEnabled("battery-saver-on")) {
        triggerTemporary(
          next.batterySaverOn ? "battery-saver-on" : "battery-saver-off"
        );
      }
    }

    prevState = next;
  }

  function buildActivity(kind: BatteryNotificationKind): BatteryActivity {
    const meta = NOTIFICATION_META[kind];
    return {
      kind,
      label: meta.label,
      percentage: state.percentage,
      showPercentage: settings.showPercentage && state.percentage !== null,
      persistent: meta.persistent,
      accentColor: meta.accentColor,
      priority: meta.priority,
    };
  }

  return {
    updateBatteryState(next: BatteryState): void {
      state = next;
      evaluateTransitions(next);
      onActivityChange();
    },

    updateSettings(next: BatterySettings): void {
      settings = { ...next };
      if (!settings.masterEnabled) {
        temporaryEvents.clear();
        clearTimer();
      } else {
        for (const kind of Array.from(temporaryEvents.keys())) {
          if (!isKindEnabled(kind)) {
            temporaryEvents.delete(kind);
          }
        }
        pruneAndSchedule();
      }
      onActivityChange();
    },

    getActiveActivity(): BatteryActivity | null {
      if (!settings.masterEnabled || !state.hasBattery) {
        return null;
      }

      if (criticalActive && settings.criticalBattery) {
        return buildActivity("critical-battery");
      }

      const now = Date.now();
      let bestKind: BatteryNotificationKind | null = null;
      let bestPriority = Number.POSITIVE_INFINITY;

      for (const [kind, expiresAt] of temporaryEvents.entries()) {
        if (expiresAt <= now || !isKindEnabled(kind)) {
          continue;
        }
        const priority = NOTIFICATION_META[kind].priority;
        if (priority < bestPriority) {
          bestPriority = priority;
          bestKind = kind;
        }
      }

      return bestKind ? buildActivity(bestKind) : null;
    },

    getBatteryState(): BatteryState {
      return state;
    },

    destroy(): void {
      clearTimer();
      temporaryEvents.clear();
    },
  };
}
