import { getInstalledApps } from "../features/applications/applicationsService";
import {
  createDefaultSettings,
  getSettings,
  setActivityEnabled,
  setAppEnabled,
} from "../features/applications/settingsService";
import type {
  ActivityCategoryKey,
  AppSettings,
  InstalledApp,
} from "../features/applications/types";
import {
  createDefaultBatteryState,
  formatDurationSeconds,
  getBatteryState,
  setBatterySetting,
} from "../features/battery/batteryService";
import type {
  BatterySettingKey,
  BatterySettings,
  BatteryStatePayload,
} from "../features/battery/types";

export interface SettingsComponent {
  element: HTMLElement;
  open(): Promise<void>;
  close(): void;
  isOpen(): boolean;
  setBatteryState(state: BatteryStatePayload): void;
  destroy(): void;
}

export interface SettingsOptions {
  onClose: () => void;
  onBoundsChange?: () => void;
  onBatterySettingsChange?: (battery: BatterySettings) => void;
}

interface ActivityMeta {
  key: ActivityCategoryKey;
  label: string;
  description: string;
  implemented: boolean;
}

interface BatterySettingMeta {
  key: BatterySettingKey;
  label: string;
  description: string;
}

const ACTIVITY_CATEGORIES: ActivityMeta[] = [
  {
    key: "music",
    label: "Music",
    description: "Display active Windows media playback in the island",
    implemented: true,
  },
  {
    key: "notifications",
    label: "Notifications",
    description: "Future phase — desktop notification banners",
    implemented: false,
  },
  {
    key: "calls",
    label: "Calls",
    description: "Future phase — incoming & active call indicators",
    implemented: false,
  },
  {
    key: "downloads",
    label: "Downloads",
    description: "Future phase — active file transfer progress",
    implemented: false,
  },
  {
    key: "timers",
    label: "Timers",
    description: "Future phase — live countdowns & alarms",
    implemented: false,
  },
];

const BATTERY_SETTINGS_META: BatterySettingMeta[] = [
  {
    key: "masterEnabled",
    label: "Master Battery Notifications",
    description: "Enable or disable all Desktop Notch battery & power notifications",
  },
  {
    key: "chargerConnected",
    label: "Charger Connected Notification",
    description: "Show a 10s charging island when power is connected",
  },
  {
    key: "lowBattery",
    label: "Low Battery Warning",
    description: "Warn using Windows native low-battery threshold",
  },
  {
    key: "criticalBattery",
    label: "Critical Battery Warning",
    description: "Persist warning while below Windows native critical threshold",
  },
  {
    key: "batterySaver",
    label: "Battery Saver On/Off Notifications",
    description: "Notify when Windows Battery Saver turns on or off",
  },
  {
    key: "fullyCharged",
    label: "Fully Charged Notification",
    description: "Notify once when the battery reaches full charge",
  },
  {
    key: "showPercentage",
    label: "Show Battery Percentage",
    description: "Display current battery percentage in battery notifications",
  },
];

const CLOSE_SVG = `
  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
    <path d="M18 6 6 18M6 6l12 12"></path>
  </svg>
`;

const REFRESH_SVG = `
  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M21 12a9 9 0 1 1-2.64-6.36"></path>
    <path d="M21 3v6h-6"></path>
  </svg>
`;

type AppFilter = "all" | "supported" | "enabled";

export function createSettingsComponent(
  host: HTMLElement,
  options: SettingsOptions
): SettingsComponent {
  const panel = document.createElement("aside");
  panel.className = "settings-panel";
  panel.hidden = true;
  panel.setAttribute("role", "dialog");
  panel.setAttribute("aria-label", "Desktop Notch Settings");

  // Header
  const header = document.createElement("div");
  header.className = "settings-panel__header";

  const titleWrap = document.createElement("div");
  const titleEl = document.createElement("h2");
  titleEl.className = "settings-panel__title";
  titleEl.textContent = "Desktop Notch";
  const subtitleEl = document.createElement("span");
  subtitleEl.className = "settings-panel__subtitle";
  subtitleEl.textContent = "Settings";
  titleWrap.append(titleEl, subtitleEl);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "settings-panel__close";
  closeBtn.setAttribute("aria-label", "Close settings");
  closeBtn.innerHTML = CLOSE_SVG;

  header.append(titleWrap, closeBtn);

  // Body
  const body = document.createElement("div");
  body.className = "settings-panel__body";

  // Section 1: Activity Settings
  const activitySection = document.createElement("section");
  activitySection.className = "settings-section";

  const activityHeader = document.createElement("div");
  activityHeader.className = "settings-section__header";
  const activityTitle = document.createElement("h3");
  activityTitle.className = "settings-section__title";
  activityTitle.textContent = "Activity Settings";
  activityHeader.appendChild(activityTitle);

  const activityList = document.createElement("div");
  activityList.className = "settings-list";

  activitySection.append(activityHeader, activityList);

  // Section 2: Battery & Power
  const batterySection = document.createElement("section");
  batterySection.className = "settings-section";

  const batteryHeader = document.createElement("div");
  batteryHeader.className = "settings-section__header";
  const batteryTitle = document.createElement("h3");
  batteryTitle.className = "settings-section__title";
  batteryTitle.textContent = "Battery & Power";
  batteryHeader.appendChild(batteryTitle);

  const batteryInfoCard = document.createElement("div");
  batteryInfoCard.className = "settings-battery-info";

  const batteryLimitationNote = document.createElement("p");
  batteryLimitationNote.className = "settings-battery-note";
  batteryLimitationNote.hidden = true;

  const batteryList = document.createElement("div");
  batteryList.className = "settings-list";

  batterySection.append(
    batteryHeader,
    batteryInfoCard,
    batteryLimitationNote,
    batteryList
  );

  // Section 3: Installed Applications
  const appsSection = document.createElement("section");
  appsSection.className = "settings-section";

  const appsHeader = document.createElement("div");
  appsHeader.className = "settings-section__header";

  const appsTitle = document.createElement("h3");
  appsTitle.className = "settings-section__title";
  appsTitle.textContent = "Installed Applications";

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "settings-refresh-btn";
  refreshBtn.title = "Rescan installed Windows applications";
  refreshBtn.innerHTML = `${REFRESH_SVG}<span>Refresh</span>`;

  appsHeader.append(appsTitle, refreshBtn);

  const appsNote = document.createElement("p");
  appsNote.className = "settings-section__note";
  appsNote.textContent =
    "Choose which supported applications can display music in the island. Applications without Windows media session support cannot provide playback metadata.";

  const controlsBar = document.createElement("div");
  controlsBar.className = "settings-apps-controls";

  const searchInput = document.createElement("input");
  searchInput.type = "search";
  searchInput.className = "settings-search";
  searchInput.placeholder = "Search installed apps...";
  searchInput.setAttribute("aria-label", "Search installed applications");

  const filterRow = document.createElement("div");
  filterRow.className = "settings-filters";

  const filterButtons: Record<AppFilter, HTMLButtonElement> = {
    all: createFilterBtn("All"),
    supported: createFilterBtn("Music Supported"),
    enabled: createFilterBtn("Enabled"),
  };
  filterRow.append(
    filterButtons.all,
    filterButtons.supported,
    filterButtons.enabled
  );

  controlsBar.append(searchInput, filterRow);

  const appsList = document.createElement("div");
  appsList.className = "settings-apps-list";

  appsSection.append(appsHeader, appsNote, controlsBar, appsList);
  body.append(activitySection, batterySection, appsSection);
  panel.append(header, body);
  host.appendChild(panel);

  let settings: AppSettings = createDefaultSettings();
  let batteryState: BatteryStatePayload = createDefaultBatteryState();
  let apps: InstalledApp[] = [];
  let loadingApps = false;
  let searchQuery = "";
  let activeFilter: AppFilter = "all";
  let openState = false;

  function createFilterBtn(label: string): HTMLButtonElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "settings-filter-btn";
    btn.textContent = label;
    return btn;
  }

  function appendBatteryStat(label: string, value: string): void {
    const stat = document.createElement("div");
    stat.className = "settings-battery-stat";

    const labelEl = document.createElement("span");
    labelEl.className = "settings-battery-stat__label";
    labelEl.textContent = label;

    const valueEl = document.createElement("span");
    valueEl.className = "settings-battery-stat__value";
    valueEl.textContent = value;

    stat.append(labelEl, valueEl);
    batteryInfoCard.appendChild(stat);
  }

  function renderBatteryInfo(): void {
    batteryInfoCard.replaceChildren();

    if (!batteryState.batteryPresent) {
      appendBatteryStat("Battery", "Not detected");
      appendBatteryStat(
        "Power Source",
        batteryState.acOnline ? "AC Power" : "Unavailable"
      );
      appendBatteryStat(
        "Low Threshold",
        batteryState.lowThreshold !== null
          ? `${batteryState.lowThreshold}%`
          : "Unavailable"
      );
      appendBatteryStat(
        "Critical Threshold",
        batteryState.criticalThreshold !== null
          ? `${batteryState.criticalThreshold}%`
          : "Unavailable"
      );
    } else {
      const powerStatus = batteryState.isFullyCharged
        ? "Fully Charged"
        : batteryState.isCharging
          ? "Charging"
          : batteryState.acOnline
            ? "Plugged In (Not Charging)"
            : "Discharging";

      appendBatteryStat(
        "Battery Level",
        batteryState.percentage !== null
          ? `${batteryState.percentage}%`
          : "Unavailable"
      );
      appendBatteryStat("Power Status", powerStatus);
      appendBatteryStat(
        "Fully Charged",
        batteryState.isFullyCharged ? "Yes" : "No"
      );
      appendBatteryStat(
        "Battery Saver",
        batteryState.batterySaver ? "On" : "Off"
      );
      appendBatteryStat(
        "Native Low Threshold",
        batteryState.lowThreshold !== null
          ? `${batteryState.lowThreshold}%`
          : "Unavailable"
      );
      appendBatteryStat(
        "Native Critical Threshold",
        batteryState.criticalThreshold !== null
          ? `${batteryState.criticalThreshold}%`
          : "Unavailable"
      );
      appendBatteryStat(
        "Remaining Time",
        formatDurationSeconds(batteryState.estimatedRemainingSeconds)
      );
      appendBatteryStat(
        "Time to Full Charge",
        formatDurationSeconds(batteryState.estimatedTimeToFullSeconds)
      );
    }

    const warnings: string[] = [];
    if (batteryState.powerStatusError) {
      warnings.push(batteryState.powerStatusError);
    }
    if (batteryState.thresholdsError) {
      warnings.push(`Native thresholds: ${batteryState.thresholdsError}`);
    }

    if (warnings.length > 0) {
      batteryLimitationNote.textContent = warnings.join(" · ");
      batteryLimitationNote.hidden = false;
    } else {
      batteryLimitationNote.textContent = "";
      batteryLimitationNote.hidden = true;
    }
  }

  function renderBatterySettings(): void {
    batteryList.replaceChildren();

    for (const meta of BATTERY_SETTINGS_META) {
      const row = document.createElement("div");
      row.className = "settings-row";

      const textCol = document.createElement("div");
      textCol.className = "settings-row__text";

      const titleRow = document.createElement("div");
      titleRow.className = "settings-row__title-line";

      const nameEl = document.createElement("span");
      nameEl.className = "settings-row__name";
      nameEl.textContent = meta.label;
      titleRow.appendChild(nameEl);

      const descEl = document.createElement("div");
      descEl.className = "settings-row__desc";
      descEl.textContent = meta.description;

      textCol.append(titleRow, descEl);

      const toggle = createToggleSwitch({
        checked: settings.battery[meta.key],
        disabled: false,
        label: `Toggle ${meta.label}`,
        onChange: (checked) => {
          settings.battery[meta.key] = checked;
          options.onBatterySettingsChange?.({ ...settings.battery });
          void setBatterySetting(meta.key, checked)
            .then((updated) => {
              settings = updated;
              options.onBatterySettingsChange?.({ ...updated.battery });
            })
            .catch(() => {});
        },
      });

      row.append(textCol, toggle);
      batteryList.appendChild(row);
    }
  }

  function renderActivities(): void {
    activityList.replaceChildren();

    for (const item of ACTIVITY_CATEGORIES) {
      const row = document.createElement("div");
      row.className = `settings-row ${
        item.implemented ? "" : "settings-row--future"
      }`;

      const textCol = document.createElement("div");
      textCol.className = "settings-row__text";

      const titleRow = document.createElement("div");
      titleRow.className = "settings-row__title-line";

      const nameEl = document.createElement("span");
      nameEl.className = "settings-row__name";
      nameEl.textContent = item.label;
      titleRow.appendChild(nameEl);

      if (!item.implemented) {
        const badge = document.createElement("span");
        badge.className = "settings-badge settings-badge--muted";
        badge.textContent = "Coming Soon";
        titleRow.appendChild(badge);
      }

      const descEl = document.createElement("div");
      descEl.className = "settings-row__desc";
      descEl.textContent = item.description;

      textCol.append(titleRow, descEl);

      const toggle = createToggleSwitch({
        checked: item.implemented ? settings.activities[item.key] : false,
        disabled: !item.implemented,
        label: `Toggle ${item.label}`,
        onChange: (checked) => {
          if (!item.implemented) {
            return;
          }
          settings.activities[item.key] = checked;
          void setActivityEnabled(item.key, checked)
            .then((updated) => {
              settings = updated;
            })
            .catch(() => {});
        },
      });

      row.append(textCol, toggle);
      activityList.appendChild(row);
    }
  }

  function renderFilterButtons(): void {
    (Object.keys(filterButtons) as AppFilter[]).forEach((key) => {
      filterButtons[key].classList.toggle(
        "settings-filter-btn--active",
        activeFilter === key
      );
    });
  }

  function renderApps(): void {
    renderFilterButtons();
    appsList.replaceChildren();

    if (loadingApps) {
      const stateEl = document.createElement("div");
      stateEl.className = "settings-empty";
      stateEl.textContent = "Scanning installed Windows applications...";
      appsList.appendChild(stateEl);
      return;
    }

    const query = searchQuery.trim().toLowerCase();
    const filtered = apps.filter((app) => {
      if (activeFilter === "supported" && app.mediaSupport === "unsupported") {
        return false;
      }
      if (activeFilter === "enabled" && !app.enabled) {
        return false;
      }
      if (query) {
        const nameMatch = app.name.toLowerCase().includes(query);
        const pubMatch = app.publisher?.toLowerCase().includes(query) ?? false;
        return nameMatch || pubMatch;
      }
      return true;
    });

    if (filtered.length === 0) {
      const emptyEl = document.createElement("div");
      emptyEl.className = "settings-empty";
      emptyEl.textContent =
        apps.length === 0
          ? "No installed applications detected."
          : "No applications match the current filter.";
      appsList.appendChild(emptyEl);
      return;
    }

    for (const app of filtered) {
      const isUnsupported = app.mediaSupport === "unsupported";
      const row = document.createElement("div");
      row.className = `settings-app-row ${
        isUnsupported ? "settings-app-row--unsupported" : ""
      }`;

      const iconWrap = document.createElement("div");
      iconWrap.className = "settings-app-row__icon";
      if (app.icon) {
        const img = document.createElement("img");
        img.src = app.icon;
        img.alt = "";
        img.className = "settings-app-row__icon-img";
        iconWrap.appendChild(img);
      } else {
        const fallback = document.createElement("span");
        fallback.className = "settings-app-row__icon-fallback";
        fallback.textContent = app.name.charAt(0).toUpperCase() || "?";
        iconWrap.appendChild(fallback);
      }

      const info = document.createElement("div");
      info.className = "settings-app-row__info";

      const topLine = document.createElement("div");
      topLine.className = "settings-app-row__title-line";

      const nameEl = document.createElement("span");
      nameEl.className = "settings-app-row__name";
      nameEl.textContent = app.name;

      const badge = document.createElement("span");
      if (app.mediaSupport === "active-session") {
        badge.className = "settings-badge settings-badge--active";
        badge.textContent = "Active";
      } else if (app.mediaSupport === "supported") {
        badge.className = "settings-badge settings-badge--supported";
        badge.textContent = "Supported";
      } else {
        badge.className = "settings-badge settings-badge--unsupported";
        badge.textContent = "Unsupported";
      }

      topLine.append(nameEl, badge);

      const subEl = document.createElement("div");
      subEl.className = "settings-app-row__sub";
      if (isUnsupported) {
        subEl.textContent = "No Windows media session support";
      } else if (app.mediaSupport === "active-session") {
        subEl.textContent = app.publisher
          ? `${app.publisher} · Media session detected`
          : "Media session detected";
      } else {
        subEl.textContent = app.publisher
          ? `${app.publisher} · Music-capable`
          : "Music-capable application";
      }

      info.append(topLine, subEl);

      const toggle = createToggleSwitch({
        checked: app.enabled,
        disabled: isUnsupported,
        label: `Enable music island for ${app.name}`,
        title: isUnsupported
          ? "This application does not expose a supported Windows media session"
          : undefined,
        onChange: (checked) => {
          if (isUnsupported) {
            return;
          }
          app.enabled = checked;
          void setAppEnabled(app.id, app.matchKeys, checked)
            .then((updated) => {
              settings = updated;
            })
            .catch(() => {});
        },
      });

      row.append(iconWrap, info, toggle);
      appsList.appendChild(row);
    }
  }

  async function loadApps(forceRefresh: boolean): Promise<void> {
    loadingApps = true;
    renderApps();
    options.onBoundsChange?.();

    try {
      apps = await getInstalledApps(forceRefresh);
    } catch {
      apps = [];
    } finally {
      loadingApps = false;
      renderApps();
      options.onBoundsChange?.();
    }
  }

  const handleClose = (event: MouseEvent): void => {
    event.stopPropagation();
    options.onClose();
  };

  const handleRefresh = (event: MouseEvent): void => {
    event.stopPropagation();
    void loadApps(true);
  };

  const handleSearch = (): void => {
    searchQuery = searchInput.value;
    renderApps();
  };

  const handlePanelContextMenu = (event: MouseEvent): void => {
    event.preventDefault();
    event.stopPropagation();
  };

  (Object.keys(filterButtons) as AppFilter[]).forEach((key) => {
    filterButtons[key].addEventListener("click", (event) => {
      event.stopPropagation();
      activeFilter = key;
      renderApps();
    });
  });

  closeBtn.addEventListener("click", handleClose);
  refreshBtn.addEventListener("click", handleRefresh);
  searchInput.addEventListener("input", handleSearch);
  panel.addEventListener("contextmenu", handlePanelContextMenu);

  return {
    element: panel,

    async open(): Promise<void> {
      openState = true;
      panel.hidden = false;
      panel.classList.remove("settings-panel-enter");
      void panel.offsetWidth;
      panel.classList.add("settings-panel-enter");

      const [loadedSettings, loadedBattery] = await Promise.all([
        getSettings(),
        getBatteryState(),
      ]);
      settings = loadedSettings;
      batteryState = loadedBattery;

      renderActivities();
      renderBatteryInfo();
      renderBatterySettings();
      options.onBoundsChange?.();

      // Always refresh session-status & load installed apps cleanly.
      await loadApps(false);
    },

    close(): void {
      openState = false;
      panel.hidden = true;
      panel.classList.remove("settings-panel-enter");
    },

    isOpen(): boolean {
      return openState;
    },

    setBatteryState(next: BatteryStatePayload): void {
      batteryState = next;
      if (openState) {
        renderBatteryInfo();
      }
    },

    destroy(): void {
      closeBtn.removeEventListener("click", handleClose);
      refreshBtn.removeEventListener("click", handleRefresh);
      searchInput.removeEventListener("input", handleSearch);
      panel.removeEventListener("contextmenu", handlePanelContextMenu);
      panel.remove();
    },
  };
}

interface ToggleSwitchOptions {
  checked: boolean;
  disabled: boolean;
  label: string;
  title?: string;
  onChange: (checked: boolean) => void;
}

function createToggleSwitch(opts: ToggleSwitchOptions): HTMLLabelElement {
  const label = document.createElement("label");
  label.className = `settings-toggle ${
    opts.disabled ? "settings-toggle--disabled" : ""
  }`;
  if (opts.title) {
    label.title = opts.title;
  }

  const input = document.createElement("input");
  input.type = "checkbox";
  input.className = "settings-toggle__input";
  input.checked = opts.checked;
  input.disabled = opts.disabled;
  input.setAttribute("aria-label", opts.label);

  const track = document.createElement("span");
  track.className = "settings-toggle__track";
  const thumb = document.createElement("span");
  thumb.className = "settings-toggle__thumb";
  track.appendChild(thumb);

  input.addEventListener("change", () => {
    opts.onChange(input.checked);
  });

  label.append(input, track);
  return label;
}
