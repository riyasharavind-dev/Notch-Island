import type { BatteryActivity, BatteryNotificationKind } from "./types";

export interface BatteryIslandComponent {
  element: HTMLElement;
  update(activity: BatteryActivity): void;
  setVisible(visible: boolean): void;
  destroy(): void;
}

export interface BatteryIslandOptions {
  onContextMenu: (event: MouseEvent) => void;
}

const ICON_MAP: Record<BatteryNotificationKind, string> = {
  "charger-connected": `
    <svg viewBox="0 0 24 24" width="13" height="13" fill="currentColor" aria-hidden="true">
      <path d="M13 2L4.5 13.5h6.2L9.5 22l10-12h-6.2L13 2z"/>
    </svg>
  `,
  "fully-charged": `
    <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="9"></circle>
      <path d="m8.5 12.2 2.4 2.4 4.8-5"></path>
    </svg>
  `,
  "low-battery": `
    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="2" y="7" width="17" height="10" rx="2"></rect>
      <path d="M22 10.5v3"></path>
      <path d="M6 10v4"></path>
    </svg>
  `,
  "critical-battery": `
    <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"></path>
      <path d="M12 9v4"></path>
      <path d="M12 17h.01"></path>
    </svg>
  `,
  "battery-saver-on": `
    <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z"></path>
      <path d="M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12"></path>
    </svg>
  `,
  "battery-saver-off": `
    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="2" y="7" width="17" height="10" rx="2"></rect>
      <path d="M22 10.5v3"></path>
    </svg>
  `,
};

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

  const labelEl = document.createElement("span");
  labelEl.className = "battery-island__label";
  leftZone.appendChild(labelEl);

  const centerGap = document.createElement("div");
  centerGap.className = "battery-island__notch-gap";
  centerGap.setAttribute("aria-hidden", "true");

  const rightZone = document.createElement("div");
  rightZone.className = "battery-island__right";

  const percentEl = document.createElement("span");
  percentEl.className = "battery-island__percent";

  const iconEl = document.createElement("span");
  iconEl.className = "battery-island__icon";
  iconEl.setAttribute("aria-hidden", "true");

  rightZone.append(percentEl, iconEl);
  root.append(leftZone, centerGap, rightZone);
  shellEl.appendChild(root);

  let lastIconKind: BatteryNotificationKind | null = null;

  const handleContextMenu = (event: MouseEvent): void => {
    if (shellEl.dataset.state !== "battery") {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    options.onContextMenu(event);
  };

  root.addEventListener("contextmenu", handleContextMenu);

  return {
    element: root,

    update(activity: BatteryActivity): void {
      labelEl.textContent = activity.label;
      root.classList.toggle(
        "battery-island--critical",
        activity.kind === "critical-battery"
      );

      if (activity.showPercentage && activity.percentage !== null) {
        percentEl.textContent = `${activity.percentage}%`;
        percentEl.hidden = false;
      } else {
        percentEl.textContent = "";
        percentEl.hidden = true;
      }

      if (lastIconKind !== activity.kind) {
        lastIconKind = activity.kind;
        iconEl.innerHTML = ICON_MAP[activity.kind];
      }

      const ariaText =
        activity.showPercentage && activity.percentage !== null
          ? `${activity.label} ${activity.percentage}%`
          : activity.label;
      root.setAttribute("aria-label", ariaText);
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
