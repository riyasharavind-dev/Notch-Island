import type { MusicState } from "../features/music/types";

export interface IslandComponent {
  element: HTMLElement;
  update(music: MusicState): void;
  setVisible(visible: boolean): void;
  destroy(): void;
}

export interface IslandOptions {
  onExpand: () => void;
  onContextMenu: (event: MouseEvent) => void;
}

const WAVEFORM_BAR_COUNT = 7;

const MUSIC_NOTE_SVG = `
  <svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M9 18V5l12-2v13"></path>
    <circle cx="6" cy="18" r="3"></circle>
    <circle cx="18" cy="16" r="3"></circle>
  </svg>
`;

export function createIslandComponent(
  shellEl: HTMLElement,
  options: IslandOptions
): IslandComponent {
  const root = document.createElement("div");
  root.className = "island-view compact-island";
  root.setAttribute("role", "button");
  root.setAttribute("tabindex", "0");
  root.setAttribute("aria-label", "Compact music island");

  // Left zone: compact rounded-square album thumbnail only.
  const leftZone = document.createElement("div");
  leftZone.className = "compact-island__left";

  const artworkWrap = document.createElement("div");
  artworkWrap.className = "compact-island__artwork";

  const artworkImg = document.createElement("img");
  artworkImg.className = "compact-island__artwork-img";
  artworkImg.alt = "";

  const artworkFallback = document.createElement("div");
  artworkFallback.className = "compact-island__artwork-fallback";
  artworkFallback.innerHTML = MUSIC_NOTE_SVG;

  artworkWrap.append(artworkImg, artworkFallback);
  leftZone.appendChild(artworkWrap);

  // Center zone: untouched clearance for the circular camera notch.
  const centerGap = document.createElement("div");
  centerGap.className = "compact-island__notch-gap";
  centerGap.setAttribute("aria-hidden", "true");

  // Right zone: 7-bar audio waveform.
  const rightZone = document.createElement("div");
  rightZone.className = "compact-island__right";

  const waveform = document.createElement("div");
  waveform.className = "compact-island__waveform";
  waveform.setAttribute("aria-hidden", "true");

  for (let i = 0; i < WAVEFORM_BAR_COUNT; i += 1) {
    const bar = document.createElement("span");
    bar.className = "compact-island__bar";
    waveform.appendChild(bar);
  }

  rightZone.appendChild(waveform);
  root.append(leftZone, centerGap, rightZone);
  shellEl.appendChild(root);

  const handleClick = (event: MouseEvent): void => {
    if (event.button !== 0 || shellEl.dataset.state !== "island") {
      return;
    }
    event.stopPropagation();
    options.onExpand();
  };

  const handleContextMenu = (event: MouseEvent): void => {
    if (shellEl.dataset.state !== "island") {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    options.onContextMenu(event);
  };

  root.addEventListener("click", handleClick);
  root.addEventListener("contextmenu", handleContextMenu);

  return {
    element: root,

    update(music: MusicState): void {
      const label = music.title
        ? `${music.title}${music.artist ? ` — ${music.artist}` : ""}`
        : "Music player";
      root.setAttribute("aria-label", label);

      if (music.artwork) {
        if (artworkImg.src !== music.artwork) {
          artworkImg.src = music.artwork;
        }
        artworkImg.hidden = false;
        artworkFallback.hidden = true;
      } else {
        artworkImg.removeAttribute("src");
        artworkImg.hidden = true;
        artworkFallback.hidden = false;
      }

      waveform.classList.toggle(
        "compact-island__waveform--playing",
        music.isPlaying
      );
    },

    setVisible(visible: boolean): void {
      root.classList.toggle("island-view--visible", visible);
    },

    destroy(): void {
      root.removeEventListener("click", handleClick);
      root.removeEventListener("contextmenu", handleContextMenu);
      root.remove();
    },
  };
}
