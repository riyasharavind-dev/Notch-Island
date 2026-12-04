import type {
  ActiveBatteryNotification,
  BatteryNotificationKind,
} from "../features/battery/types";

export interface BatteryIslandComponent {
  element: HTMLElement;
  update(notification: ActiveBatteryNotification | null): void;
  setVisible(visible: boolean): void;
  destroy(): void;
}

export interface BatteryIslandOptions {
  onContextMenu: (event: MouseEvent) => void;
}

const LIGHTNING_SVG = `
  <svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor" aria-hidden="true">
    <path d="M13 2 4.5 13.5h6L9.5 22 19.5 10.5h-6L13 2z"></path>
  </svg>
`;

const FULLY_CHARGED_SVG = `
  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <rect x="2" y="7" width="16" height="10" rx="2"></rect>
    <path d="M22 11v2"></path>
    <rect x="4.5" y="9.5" width="11" height="5" rx="0.8" fill="currentColor" stroke="none"></rect>
  </svg>
`;

const LOW_BATTERY_SVG = `
  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <rect x="2" y="7" width="16" height="10" rx="2"></rect>
    <path d="M22 11v2"></path>
    <path d="M6 10v4"></path>
  </svg>
`;

const CRITICAL_BATTERY_SVG = `
  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path>
    <path d="M12 9v4"></path>
    <path d="M12 17h.01"></path>
  </svg>
`;

const BATTERY_SAVER_SVG = `
  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z"></path>
    <path d="M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12"></path>
  </svg>
`;

function iconForKind(kind: BatteryNotificationKind): string {
  switch (kind) {
    case "charger":
      return LIGHTNING_SVG;
    case "fully-charged":
      return FULLY_CHARGED_SVG;
    case "low":
      return LOW_BATTERY_SVG;
    case "critical":
      return CRITICAL_BATTERY_SVG;
    case "battery-saver-on":
    case "battery-saver-off":
      return BATTERY_SAVER_SVG;
  }
}

function subtitleForKind(kind: BatteryNotificationKind): string | null {
  switch (kind) {
    case "low":
      return "Connect your charger";
    case "critical":
      return "Plug in charger immediately";
    default:
      return null;
  }
}

export function createBatteryIslandComponent(
  shellEl: HTMLElement,
  options: BatteryIslandOptions
): BatteryIslandComponent {
  const root = document.createElement("div");
  root.className = "island-view battery-island";
  root.setAttribute("role", "status");
  root.setAttribute("aria-live", "polite");

  const leftZone = document.createElement("div");
  leftZone.className = "battery-island__left";

  const textCol = document.createElement("div");
  textCol.className = "battery-island__text";

  const labelEl = document.createElement("span");
  labelEl.className = "battery-island__label";

  const subtitleEl = document.createElement("span");
  subtitleEl.className = "battery-island__subtitle";
  subtitleEl.hidden = true;

  textCol.append(labelEl, subtitleEl);
  leftZone.appendChild(textCol);

  // Center clearance for the untouched circular camera notch.
  const centerGap = document.createElement("div");
  centerGap.className = "battery-island__notch-gap";
  centerGap.setAttribute("aria-hidden", "true");

  const rightZone = document.createElement("div");
  rightZone.className = "battery-island__right";

  const percentEl = document.createElement("span");
  percentEl.className = "battery-island__percent";

  const iconEl = document.createElement("span");
  iconEl.className = "battery-island__icon";

  rightZone.append(percentEl, iconEl);
  root.append(leftZone, centerGap, rightZone);
  shellEl.appendChild(root);

  const handleContextMenu = (event: MouseEvent): void => {
    if (shellEl.dataset.state !== "island" || shellEl.dataset.activity !== "battery") {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    options.onContextMenu(event);
  };

  root.addEventListener("contextmenu", handleContextMenu);

  return {
    element: root,

    update(notification: ActiveBatteryNotification | null): void {
      if (!notification) {
        root.removeAttribute("data-kind");
        return;
      }

      root.dataset.kind = notification.kind;
      labelEl.textContent = notification.label;

      const subtitle = subtitleForKind(notification.kind);
      if (subtitle) {
        subtitleEl.textContent = subtitle;
        subtitleEl.hidden = false;
      } else {
        subtitleEl.textContent = "";
        subtitleEl.hidden = true;
      }

      if (notification.showPercentage && notification.percentage !== null) {
        percentEl.textContent = `${notification.percentage}%`;
        percentEl.hidden = false;
      } else {
        percentEl.textContent = "";
        percentEl.hidden = true;
      }

      iconEl.innerHTML = iconForKind(notification.kind);

      const ariaParts = [notification.label];
      if (notification.showPercentage && notification.percentage !== null) {
        ariaParts.push(`${notification.percentage}%`);
      }
      root.setAttribute("aria-label", ariaParts.join(" "));
    },

    setVisible(visible: boolean): void {
      root.classList.toggle("island-view--visible", visible);
    },

    destroy(): void {
      root.removeEventListener("contextmenu", handleContextMenu);
      root.remove();
    },
  };
}
