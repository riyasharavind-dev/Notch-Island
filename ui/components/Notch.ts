import {
  createCameraRingController,
  type CameraRingController,
} from "../animations";

export interface NotchComponent {
  element: HTMLElement;
  cameraRing: CameraRingController;
  destroy(): void;
}

export interface NotchOptions {
  onContextMenu: (event: MouseEvent) => void;
}

export function createNotchComponent(
  notchEl: HTMLElement,
  options: NotchOptions
): NotchComponent {
  const cameraRing = createCameraRingController(notchEl);

  // Camera notch clicks must never trigger music island expansion.
  const handleClick = (event: MouseEvent): void => {
    event.stopPropagation();
  };

  const handleContextMenu = (event: MouseEvent): void => {
    event.preventDefault();
    event.stopPropagation();
    options.onContextMenu(event);
  };

  notchEl.addEventListener("click", handleClick);
  notchEl.addEventListener("contextmenu", handleContextMenu);

  return {
    element: notchEl,
    cameraRing,
    destroy(): void {
      notchEl.removeEventListener("click", handleClick);
      notchEl.removeEventListener("contextmenu", handleContextMenu);
      cameraRing.destroy();
    },
  };
}
