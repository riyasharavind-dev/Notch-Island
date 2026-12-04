import "./camera-ring.css";

export interface CameraRingController {
  setActive(active: boolean): void;
  isActive(): boolean;
  destroy(): void;
}

const FORWARD_CLASS = "camera-ring--forward";
const REVERSE_CLASS = "camera-ring--reverse";

export function createCameraRingController(
  target: HTMLElement
): CameraRingController {
  target.classList.add("camera-ring-host");

  const ring = document.createElement("div");
  ring.className = "camera-ring";
  ring.setAttribute("aria-hidden", "true");

  const glow = document.createElement("div");
  glow.className = "camera-ring__glow";

  const sweep = document.createElement("div");
  sweep.className = "camera-ring__sweep";

  ring.append(glow, sweep);

  let lastState: boolean | null = null;

  const clearRing = (): void => {
    ring.classList.remove(FORWARD_CLASS, REVERSE_CLASS);
    if (ring.parentElement === target) {
      ring.remove();
    }
  };

  const playDirection = (forward: boolean): void => {
    if (ring.parentElement !== target) {
      target.appendChild(ring);
    }

    ring.classList.remove(FORWARD_CLASS, REVERSE_CLASS);
    void ring.offsetWidth;
    ring.classList.add(forward ? FORWARD_CLASS : REVERSE_CLASS);
  };

  const handleAnimationEnd = (event: AnimationEvent): void => {
    if (event.target === sweep) {
      clearRing();
    }
  };

  sweep.addEventListener("animationend", handleAnimationEnd);

  return {
    setActive(nextActive: boolean): void {
      if (nextActive === lastState) {
        return;
      }

      lastState = nextActive;
      playDirection(nextActive);
    },

    isActive(): boolean {
      return lastState === true;
    },

    destroy(): void {
      sweep.removeEventListener("animationend", handleAnimationEnd);
      lastState = null;
      clearRing();
      target.classList.remove("camera-ring-host");
    },
  };
}
