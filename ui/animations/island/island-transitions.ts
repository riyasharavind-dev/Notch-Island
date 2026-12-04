import "./island-transitions.css";

export type ShellVisualState = "notch" | "island" | "battery" | "expanded";

export interface IslandTransitionController {
  setState(next: ShellVisualState): void;
  setHidden(hidden: boolean): void;
  getState(): ShellVisualState;
}

export function createIslandTransitionController(
  shellEl: HTMLElement
): IslandTransitionController {
  let current: ShellVisualState = "notch";
  shellEl.dataset.state = current;

  return {
    setState(next: ShellVisualState): void {
      if (current === next) {
        return;
      }
      current = next;
      shellEl.dataset.state = next;
    },

    setHidden(hidden: boolean): void {
      shellEl.classList.toggle("island-shell--hidden", hidden);
    },

    getState(): ShellVisualState {
      return current;
    },
  };
}
