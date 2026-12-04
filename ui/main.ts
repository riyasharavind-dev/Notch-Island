import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  getCurrentWindow,
  PhysicalPosition,
  primaryMonitor,
} from "@tauri-apps/api/window";
import { createIslandTransitionController } from "./animations";
import { createBatteryIslandComponent } from "./components/BatteryIsland";
import { createExpandedIslandComponent } from "./components/ExpandedIsland";
import { createIslandComponent } from "./components/Island";
import { createNotchComponent } from "./components/Notch";
import { createSettingsComponent } from "./components/Settings";
import { getSettings } from "./features/applications/settingsService";
import { createBatteryActivityController } from "./features/battery/batteryActivity";
import { subscribeBatteryState } from "./features/battery/batteryService";
import {
  DEFAULT_ISLAND_ACCENT,
  extractDominantAccentColor,
  getCachedAccentColor,
} from "./features/music/albumColor";
import {
  activateMusicSource,
  createDefaultMusicState,
  logMusicDiag,
  subscribeMusicState,
} from "./features/music/musicService";
import type { MusicState } from "./features/music/types";

interface CameraStatePayload {
  active: boolean;
}

type UiMode = "idle" | "expanded" | "settings";

declare global {
  interface Window {
    __setCameraActive?: (active: boolean) => void;
  }
}

function hasActiveMediaSession(state: MusicState): boolean {
  return (
    state.hasSession &&
    (state.status === "playing" || state.status === "paused")
  );
}

async function initNotchWindow(): Promise<void> {
  const appWindow = getCurrentWindow();

  await appWindow.setIgnoreCursorEvents(true);

  const monitor = await primaryMonitor();
  if (!monitor) {
    return;
  }

  const windowSize = await appWindow.outerSize();
  const x = Math.round(
    monitor.position.x + (monitor.size.width - windowSize.width) / 2
  );
  const y = monitor.position.y;

  await appWindow.setPosition(new PhysicalPosition(x, y));
}

function initDesktopNotch(): void {
  const maybeRoot = document.querySelector<HTMLElement>("#notch-root");
  const maybeShell = document.querySelector<HTMLElement>(".island-shell");
  const maybeNotch = document.querySelector<HTMLElement>(".notch");
  if (!maybeRoot || !maybeShell || !maybeNotch) {
    return;
  }

  const rootEl: HTMLElement = maybeRoot;
  const shellEl: HTMLElement = maybeShell;
  const notchEl: HTMLElement = maybeNotch;

  const appWindow = getCurrentWindow();
  const transitions = createIslandTransitionController(shellEl);

  let musicState: MusicState = createDefaultMusicState();
  let uiMode: UiMode = "idle";
  let panelOpenedAt = 0;
  let windowFocusedSinceOpen = false;
  let lastArtworkKey: string | null | undefined = undefined;
  let accentRequestSeq = 0;
  let musicAccentColor = DEFAULT_ISLAND_ACCENT;

  const applyAccentColor = (color: string): void => {
    shellEl.style.setProperty("--island-accent", color);
  };

  const syncAlbumAccent = (artwork: string | null): void => {
    if (artwork === lastArtworkKey) {
      return;
    }
    lastArtworkKey = artwork;
    accentRequestSeq += 1;
    const seq = accentRequestSeq;

    const cached = getCachedAccentColor(artwork);
    if (cached) {
      musicAccentColor = cached;
      return;
    }

    musicAccentColor = DEFAULT_ISLAND_ACCENT;
    void extractDominantAccentColor(artwork).then((extracted) => {
      if (seq === accentRequestSeq) {
        musicAccentColor = extracted;
        if (!batteryActivity.getActiveNotification()) {
          applyAccentColor(musicAccentColor);
        }
      }
    });
  };

  const syncInteractiveBounds = (): void => {
    const isNotchIdle = uiMode === "idle" && transitions.getState() === "notch";
    const activeEl =
      uiMode === "settings"
        ? settings.element
        : isNotchIdle
          ? notchEl
          : shellEl;

    const rect = activeEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return;
    }

    const dpr = window.devicePixelRatio || 1;
    const pad = isNotchIdle ? 6 : 2;
    const dismissible = uiMode === "settings" || uiMode === "expanded";

    void invoke("set_interactive_rect", {
      x: Math.max(0, (rect.left - pad) * dpr),
      y: Math.max(0, (rect.top - pad) * dpr),
      width: (rect.width + pad * 2) * dpr,
      height: (rect.height + pad * 2) * dpr,
      dismissible,
    }).catch(() => {});
  };

  const focusOverlay = (): void => {
    panelOpenedAt = Date.now();
    windowFocusedSinceOpen = false;
    void appWindow.setFocus().catch(() => {});
  };

  const openSettings = (): void => {
    uiMode = "settings";
    reconcileUi();
    void settings.open();
    focusOverlay();
  };

  const openExpandedIsland = (): void => {
    if (batteryActivity.getActiveNotification()) {
      return;
    }
    if (!hasActiveMediaSession(musicState) || !musicState.desktopVisible) {
      return;
    }
    uiMode = "expanded";
    reconcileUi();
    focusOverlay();
  };

  const handleActivateSource = (): void => {
    void activateMusicSource()
      .then((activated) => {
        if (activated) {
          musicState = { ...musicState, sourceInForeground: true };
          uiMode = "idle";
          reconcileUi();
        }
      })
      .catch(() => {});
  };

  const dismissCurrentPanel = (): void => {
    if (uiMode === "settings") {
      uiMode = "idle";
      settings.close();
      reconcileUi();
      return;
    }

    if (uiMode === "expanded") {
      uiMode = "idle";
      reconcileUi();
    }
  };

  // Independent circular camera notch (never resized, moved, or overlapped).
  const notch = createNotchComponent(notchEl, {
    onContextMenu: () => openSettings(),
  });

  const island = createIslandComponent(shellEl, {
    onExpand: () => openExpandedIsland(),
    onContextMenu: () => openSettings(),
  });

  const batteryIsland = createBatteryIslandComponent(shellEl, {
    onContextMenu: () => openSettings(),
  });

  const expandedIsland = createExpandedIslandComponent(shellEl, {
    onActivateSource: () => handleActivateSource(),
    onContextMenu: () => openSettings(),
  });

  const batteryActivity = createBatteryActivityController(() => reconcileUi());

  const settings = createSettingsComponent(rootEl, {
    onClose: () => dismissCurrentPanel(),
    onBoundsChange: () => {
      requestAnimationFrame(syncInteractiveBounds);
    },
    onBatterySettingsChange: (batterySettings) => {
      batteryActivity.updateSettings(batterySettings);
    },
  });

  let lastIslandDiag = "";

  function reconcileUi(): void {
    const sessionExists = hasActiveMediaSession(musicState);
    const shouldShowMusicIsland = sessionExists && musicState.desktopVisible;
    syncAlbumAccent(shouldShowMusicIsland ? musicState.artwork : null);

    if (uiMode === "settings") {
      shellEl.removeAttribute("data-activity");
      transitions.setState("notch");
      transitions.setHidden(true);
      island.setVisible(false);
      batteryIsland.setVisible(false);
      expandedIsland.setVisible(false);
      requestAnimationFrame(syncInteractiveBounds);
      return;
    }

    if (uiMode === "expanded" && !shouldShowMusicIsland) {
      uiMode = "idle";
    }

    // Always keep Music Island & Expanded Island updated with latest musicState
    // so previous music session state is preserved and restored seamlessly.
    island.update(musicState);
    expandedIsland.update(musicState);

    const activeBattery = batteryActivity.getActiveNotification();
    if (activeBattery) {
      void invoke("log_frontend_diag", {
        message: `[BATTERY-RENDER] kind=${activeBattery.kind} label=${JSON.stringify(activeBattery.label)} pct=${activeBattery.percentage} showPct=${activeBattery.showPercentage}`,
      }).catch(() => {});
      shellEl.dataset.activity = "battery";
      applyAccentColor(activeBattery.accentColor);
      transitions.setHidden(false);
      batteryIsland.update(activeBattery);
      transitions.setState("island");
      batteryIsland.setVisible(true);
      island.setVisible(false);
      expandedIsland.setVisible(false);
      requestAnimationFrame(syncInteractiveBounds);
      return;
    }

    shellEl.removeAttribute("data-activity");
    applyAccentColor(musicAccentColor);

    const nextShellState =
      uiMode === "expanded"
        ? "expanded"
        : shouldShowMusicIsland
          ? "island"
          : "notch";

    transitions.setHidden(false);
    transitions.setState(nextShellState);
    batteryIsland.setVisible(false);
    island.setVisible(nextShellState === "island");
    expandedIsland.setVisible(nextShellState === "expanded");

    const diag = `reconcile -> uiMode=${uiMode} sessionExists=${sessionExists} status=${musicState.status} isPlaying=${musicState.isPlaying} desktopVisible=${musicState.desktopVisible} shouldShowMusicIsland=${shouldShowMusicIsland} nextShellState=${nextShellState}`;
    if (diag !== lastIslandDiag) {
      lastIslandDiag = diag;
      logMusicDiag("[ISLAND-RENDER]", diag);
    }

    requestAnimationFrame(() => {
      syncInteractiveBounds();
      const rect = shellEl.getBoundingClientRect();
      const cs = window.getComputedStyle(shellEl);
      if (nextShellState !== "notch") {
        logMusicDiag(
          "[MUSIC-ISLAND]",
          `DOM shell state=${shellEl.dataset.state} rect=${Math.round(rect.width)}x${Math.round(rect.height)}@(${Math.round(rect.left)},${Math.round(rect.top)}) opacity=${cs.opacity} display=${cs.display}`
        );
      }
    });
  }

  // Preserve existing camera ring animation behavior independently of music & battery UI.
  const setCameraActive = (active: boolean): void => {
    notch.cameraRing.setActive(active);
  };

  window.__setCameraActive = setCameraActive;

  window.addEventListener("desktop-notch:camera", (event) => {
    const detail = (event as CustomEvent<CameraStatePayload>).detail;
    if (typeof detail?.active === "boolean") {
      setCameraActive(detail.active);
    }
  });

  void listen<CameraStatePayload>("camera-state-changed", (event) => {
    if (typeof event.payload?.active === "boolean") {
      setCameraActive(event.payload.active);
    }
  });

  // Load persisted settings so Battery & Power preferences apply immediately on startup.
  void getSettings().then((loaded) => {
    batteryActivity.updateSettings(loaded.battery);
  });

  // Subscribe to Windows native Battery & Power events.
  void subscribeBatteryState((nextBattery) => {
    batteryActivity.updateState(nextBattery);
    settings.setBatteryState(nextBattery);
  }).catch(() => {});

  // Subscribe to Windows GSMTC music updates.
  void subscribeMusicState((nextMusic) => {
    musicState = nextMusic;
    reconcileUi();
  }).catch((err) => {
    logMusicDiag("[MUSIC-FRONTEND]", `subscribeMusicState failed: ${String(err)}`);
  });

  // Track morphing bounds during CSS transitions.
  const resizeObserver = new ResizeObserver(() => {
    syncInteractiveBounds();
  });
  resizeObserver.observe(shellEl);
  resizeObserver.observe(settings.element);
  shellEl.addEventListener("transitionend", syncInteractiveBounds);

  // Prevent browser default context menu anywhere in overlay.
  document.addEventListener("contextmenu", (event) => {
    event.preventDefault();
  });

  // Escape closes Settings or collapses ExpandedIsland.
  window.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      dismissCurrentPanel();
    }
  });

  // Outside click from native Windows cursor monitor or transparent margin.
  void listen("outside-click", () => {
    dismissCurrentPanel();
  });

  document.addEventListener("pointerdown", (event) => {
    if (uiMode === "idle") {
      return;
    }
    const target = event.target as Node | null;
    if (!target) {
      return;
    }

    if (uiMode === "settings") {
      if (!settings.element.contains(target)) {
        dismissCurrentPanel();
      }
      return;
    }

    if (!shellEl.contains(target) && !notchEl.contains(target)) {
      dismissCurrentPanel();
    }
  });

  void appWindow.onFocusChanged(({ payload: focused }) => {
    if (uiMode === "idle") {
      windowFocusedSinceOpen = false;
      return;
    }
    if (focused) {
      windowFocusedSinceOpen = true;
      return;
    }
    if (windowFocusedSinceOpen && Date.now() - panelOpenedAt > 150) {
      dismissCurrentPanel();
    }
  });

  reconcileUi();
}

window.addEventListener("DOMContentLoaded", () => {
  initDesktopNotch();
  void initNotchWindow();
});
