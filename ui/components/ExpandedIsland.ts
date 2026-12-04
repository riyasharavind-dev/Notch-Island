import {
  computeLivePositionMs,
  formatTimeMs,
  getAppVolume,
  nextTrack,
  playPauseMusic,
  previousTrack,
  seekMusic,
  setAppMute,
  setAppVolume,
} from "../features/music/musicService";
import type { AppVolumeState, MusicState } from "../features/music/types";

export interface ExpandedIslandComponent {
  element: HTMLElement;
  update(music: MusicState): void;
  setVisible(visible: boolean): void;
  destroy(): void;
}

export interface ExpandedIslandOptions {
  onActivateSource: () => void;
  onContextMenu: (event: MouseEvent) => void;
}

const NOTE_SVG = `
  <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M9 18V5l12-2v13"></path>
    <circle cx="6" cy="18" r="3"></circle>
    <circle cx="18" cy="16" r="3"></circle>
  </svg>
`;

const PREV_SVG = `
  <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
    <path d="M6 5h2v14H6zm3.5 7 9.5 6V6z"></path>
  </svg>
`;

const NEXT_SVG = `
  <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
    <path d="M16 5h2v14h-2zM5 6v12l9.5-6z"></path>
  </svg>
`;

const PLAY_SVG = `
  <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
    <path d="M8 5.5v13l10.5-6.5z"></path>
  </svg>
`;

const PAUSE_SVG = `
  <svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
    <path d="M7 5h3.5v14H7zm6.5 0H17v14h-3.5z"></path>
  </svg>
`;

const VOLUME_ON_SVG = `
  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
    <path d="M15.54 8.46a5 5 0 0 1 0 7.07"></path>
    <path d="M19.07 4.93a10 10 0 0 1 0 14.14"></path>
  </svg>
`;

const VOLUME_MUTED_SVG = `
  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
    <line x1="22" y1="9" x2="16" y2="15"></line>
    <line x1="16" y1="9" x2="22" y2="15"></line>
  </svg>
`;

export function createExpandedIslandComponent(
  shellEl: HTMLElement,
  options: ExpandedIslandOptions
): ExpandedIslandComponent {
  const root = document.createElement("div");
  root.className = "island-view expanded-card";
  root.setAttribute("role", "dialog");
  root.setAttribute("aria-label", "Music player controls");

  const header = document.createElement("div");
  header.className = "expanded-card__header";
  header.title = "Open playing application";

  const artworkBox = document.createElement("div");
  artworkBox.className = "expanded-card__artwork";

  const artworkImg = document.createElement("img");
  artworkImg.className = "expanded-card__artwork-img";
  artworkImg.alt = "Album artwork";

  const artworkFallback = document.createElement("div");
  artworkFallback.className = "expanded-card__artwork-fallback";
  artworkFallback.innerHTML = NOTE_SVG;

  artworkBox.append(artworkImg, artworkFallback);

  const info = document.createElement("div");
  info.className = "expanded-card__info";

  const titleEl = document.createElement("div");
  titleEl.className = "expanded-card__title";

  const artistEl = document.createElement("div");
  artistEl.className = "expanded-card__artist";

  const sourceEl = document.createElement("div");
  sourceEl.className = "expanded-card__source";

  info.append(titleEl, artistEl, sourceEl);

  const eq = document.createElement("div");
  eq.className = "expanded-card__eq";
  eq.setAttribute("aria-hidden", "true");
  for (let i = 0; i < 4; i += 1) {
    const bar = document.createElement("span");
    bar.className = "expanded-card__eq-bar";
    eq.appendChild(bar);
  }

  header.append(artworkBox, info, eq);

  const progressSection = document.createElement("div");
  progressSection.className = "expanded-card__progress-wrap";

  const progressTrack = document.createElement("div");
  progressTrack.className = "expanded-card__progress-track";
  progressTrack.setAttribute("role", "slider");
  progressTrack.setAttribute("aria-label", "Playback progress");
  progressTrack.setAttribute("aria-valuemin", "0");

  const progressFill = document.createElement("div");
  progressFill.className = "expanded-card__progress-fill";
  progressTrack.appendChild(progressFill);

  const timeRow = document.createElement("div");
  timeRow.className = "expanded-card__times";

  const currentTimeEl = document.createElement("span");
  currentTimeEl.className = "expanded-card__time";
  currentTimeEl.textContent = "0:00";

  const totalTimeEl = document.createElement("span");
  totalTimeEl.className = "expanded-card__time";
  totalTimeEl.textContent = "0:00";

  timeRow.append(currentTimeEl, totalTimeEl);
  progressSection.append(progressTrack, timeRow);

  const controls = document.createElement("div");
  controls.className = "expanded-card__controls";

  const prevBtn = document.createElement("button");
  prevBtn.type = "button";
  prevBtn.className = "expanded-card__btn expanded-card__btn--ghost";
  prevBtn.setAttribute("aria-label", "Previous track");
  prevBtn.innerHTML = PREV_SVG;

  const playPauseBtn = document.createElement("button");
  playPauseBtn.type = "button";
  playPauseBtn.className = "expanded-card__btn expanded-card__btn--primary";
  playPauseBtn.setAttribute("aria-label", "Play or pause");
  playPauseBtn.innerHTML = PAUSE_SVG;

  const nextBtn = document.createElement("button");
  nextBtn.type = "button";
  nextBtn.className = "expanded-card__btn expanded-card__btn--ghost";
  nextBtn.setAttribute("aria-label", "Next track");
  nextBtn.innerHTML = NEXT_SVG;

  controls.append(prevBtn, playPauseBtn, nextBtn);

  // Application-specific volume control row.
  const volumeRow = document.createElement("div");
  volumeRow.className = "expanded-card__volume";

  const muteBtn = document.createElement("button");
  muteBtn.type = "button";
  muteBtn.className = "expanded-card__volume-btn";
  muteBtn.setAttribute("aria-label", "Mute or unmute application");
  muteBtn.title = "Mute / Unmute application";
  muteBtn.innerHTML = VOLUME_ON_SVG;

  const volumeSlider = document.createElement("input");
  volumeSlider.type = "range";
  volumeSlider.min = "0";
  volumeSlider.max = "100";
  volumeSlider.step = "1";
  volumeSlider.value = "0";
  volumeSlider.className = "expanded-card__volume-slider";
  volumeSlider.setAttribute("aria-label", "Application volume");

  volumeRow.append(muteBtn, volumeSlider);

  const controlsRow = document.createElement("div");
  controlsRow.className = "expanded-card__controls-row";

  controlsRow.append(volumeRow, controls);

  root.append(header, progressSection, controlsRow);
  shellEl.appendChild(root);

  let latestMusic: MusicState | null = null;
  let lastSourceAppId: string | null = null;
  let latestVolume: AppVolumeState = {
    available: false,
    volume: 0,
    muted: false,
    sourceAppId: null,
  };
  let isDraggingVolume = false;
  let volumeSyncSeq = 0;
  let lastVolumeWriteAt = 0;
  let visible = false;
  let tickerId: number | null = null;
  let volumePollerId: number | null = null;

  const renderVolume = (state: AppVolumeState): void => {
    latestVolume = state;

    if (!state.available) {
      muteBtn.disabled = true;
      volumeSlider.disabled = true;
      volumeSlider.value = "0";
      volumeSlider.style.setProperty("--vol-pct", "0%");
      muteBtn.innerHTML = VOLUME_ON_SVG;
      volumeRow.classList.add("expanded-card__volume--unavailable");
      return;
    }

    volumeRow.classList.remove("expanded-card__volume--unavailable");
    muteBtn.disabled = false;
    volumeSlider.disabled = false;

    const effectiveLevel = state.muted ? 0 : state.volume;
    volumeSlider.value = String(state.volume);
    volumeSlider.style.setProperty("--vol-pct", `${effectiveLevel}%`);
    muteBtn.innerHTML =
      state.muted || state.volume === 0 ? VOLUME_MUTED_SVG : VOLUME_ON_SVG;
    muteBtn.setAttribute(
      "aria-label",
      state.muted ? "Unmute application" : "Mute application"
    );
  };

  const refreshVolume = (): void => {
    if (isDraggingVolume) {
      return;
    }
    volumeSyncSeq += 1;
    const seq = volumeSyncSeq;
    void getAppVolume()
      .then((state) => {
        if (seq === volumeSyncSeq && !isDraggingVolume) {
          renderVolume(state);
        }
      })
      .catch(() => {});
  };

  const renderProgress = (): void => {
    if (!latestMusic) {
      return;
    }
    const duration = Math.max(0, latestMusic.durationMs);
    const livePos = computeLivePositionMs(latestMusic);
    const clampedPos = duration > 0 ? Math.min(duration, livePos) : livePos;
    const pct = duration > 0 ? Math.min(100, Math.max(0, (clampedPos / duration) * 100)) : 0;

    progressFill.style.width = `${pct.toFixed(2)}%`;
    currentTimeEl.textContent = formatTimeMs(clampedPos);
    totalTimeEl.textContent = duration > 0 ? formatTimeMs(duration) : "--:--";
    progressTrack.setAttribute("aria-valuemax", String(Math.round(duration)));
    progressTrack.setAttribute("aria-valuenow", String(Math.round(clampedPos)));
  };

  const syncTicker = (): void => {
    if (tickerId !== null) {
      window.clearInterval(tickerId);
      tickerId = null;
    }
    if (visible && latestMusic?.isPlaying) {
      tickerId = window.setInterval(renderProgress, 250);
    }
  };

  const syncVolumePoller = (): void => {
    if (volumePollerId !== null) {
      window.clearInterval(volumePollerId);
      volumePollerId = null;
    }
    if (visible) {
      refreshVolume();
      volumePollerId = window.setInterval(refreshVolume, 400);
    }
  };

  const handlePrev = (event: MouseEvent): void => {
    event.stopPropagation();
    void previousTrack().catch(() => {});
  };

  const handlePlayPause = (event: MouseEvent): void => {
    event.stopPropagation();
    void playPauseMusic().catch(() => {});
  };

  const handleNext = (event: MouseEvent): void => {
    event.stopPropagation();
    void nextTrack().catch(() => {});
  };

  const handleSeek = (event: MouseEvent): void => {
    event.stopPropagation();
    if (!latestMusic || !latestMusic.canSeek || latestMusic.durationMs <= 0) {
      return;
    }
    const rect = progressTrack.getBoundingClientRect();
    if (rect.width <= 0) {
      return;
    }
    const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
    const targetMs = ratio * latestMusic.durationMs;
    void seekMusic(targetMs).catch(() => {});
  };

  const handleMuteToggle = (event: MouseEvent): void => {
    event.stopPropagation();
    if (!latestVolume.available) {
      return;
    }
    const nextMuted = !latestVolume.muted;
    volumeSyncSeq += 1;
    const seq = volumeSyncSeq;
    void setAppMute(nextMuted)
      .then((state) => {
        if (seq === volumeSyncSeq) {
          renderVolume(state);
        }
      })
      .catch(() => {});
  };

  const handleVolumePointerDown = (event: PointerEvent): void => {
    event.stopPropagation();
    isDraggingVolume = true;
    volumeRow.classList.add("expanded-card__volume--dragging");
  };

  const handleVolumePointerUp = (event: PointerEvent): void => {
    event.stopPropagation();
    isDraggingVolume = false;
    volumeRow.classList.remove("expanded-card__volume--dragging");
  };

  const handleVolumeInput = (): void => {
    if (!latestVolume.available) {
      return;
    }
    const nextVol = Number(volumeSlider.value);
    const previewState: AppVolumeState = {
      ...latestVolume,
      volume: nextVol,
      muted: nextVol === 0 ? latestVolume.muted : false,
    };
    renderVolume(previewState);

    const now = Date.now();
    if (now - lastVolumeWriteAt >= 45) {
      lastVolumeWriteAt = now;
      volumeSyncSeq += 1;
      void setAppVolume(nextVol).catch(() => {});
    }
  };

  const handleVolumeChange = (): void => {
    isDraggingVolume = false;
    if (!latestVolume.available) {
      return;
    }
    const nextVol = Number(volumeSlider.value);
    volumeSyncSeq += 1;
    const seq = volumeSyncSeq;
    void setAppVolume(nextVol)
      .then((state) => {
        if (seq === volumeSyncSeq) {
          renderVolume(state);
        }
      })
      .catch(() => {});
  };

  const stopControlClick = (event: MouseEvent): void => {
    event.stopPropagation();
  };

  const handleCardClick = (event: MouseEvent): void => {
    if (event.button !== 0 || shellEl.dataset.state !== "expanded") {
      return;
    }
    const target = event.target as Node | null;
    if (
      target &&
      (controls.contains(target) ||
        progressSection.contains(target) ||
        volumeRow.contains(target))
    ) {
      return;
    }
    event.stopPropagation();
    options.onActivateSource();
  };

  const handleContextMenu = (event: MouseEvent): void => {
    if (shellEl.dataset.state !== "expanded") {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    options.onContextMenu(event);
  };

  prevBtn.addEventListener("click", handlePrev);
  playPauseBtn.addEventListener("click", handlePlayPause);
  nextBtn.addEventListener("click", handleNext);
  progressTrack.addEventListener("click", handleSeek);
  progressSection.addEventListener("click", stopControlClick);
  controls.addEventListener("click", stopControlClick);
  volumeRow.addEventListener("click", stopControlClick);
  muteBtn.addEventListener("click", handleMuteToggle);
  volumeSlider.addEventListener("pointerdown", handleVolumePointerDown);
  volumeSlider.addEventListener("pointerup", handleVolumePointerUp);
  volumeSlider.addEventListener("pointercancel", handleVolumePointerUp);
  volumeSlider.addEventListener("input", handleVolumeInput);
  volumeSlider.addEventListener("change", handleVolumeChange);
  root.addEventListener("click", handleCardClick);
  root.addEventListener("contextmenu", handleContextMenu);

  return {
    element: root,

    update(music: MusicState): void {
      latestMusic = music;

      titleEl.textContent = music.title || "Unknown Title";
      artistEl.textContent = music.artist || "Unknown Artist";

      if (music.sourceAppName) {
        header.title = `Switch to ${music.sourceAppName}`;
        sourceEl.textContent = music.albumTitle
          ? `${music.sourceAppName} · ${music.albumTitle}`
          : music.sourceAppName;
        sourceEl.hidden = false;
      } else if (music.albumTitle) {
        header.title = "Switch to playing application";
        sourceEl.textContent = music.albumTitle;
        sourceEl.hidden = false;
      } else {
        header.title = "Switch to playing application";
        sourceEl.textContent = "";
        sourceEl.hidden = true;
      }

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

      eq.classList.toggle("expanded-card__eq--playing", music.isPlaying);

      playPauseBtn.innerHTML = music.isPlaying ? PAUSE_SVG : PLAY_SVG;
      playPauseBtn.setAttribute(
        "aria-label",
        music.isPlaying ? "Pause" : "Play"
      );
      playPauseBtn.disabled = music.isPlaying ? !music.canPause : !music.canPlay;
      prevBtn.disabled = !music.canPrevious;
      nextBtn.disabled = !music.canNext;

      progressTrack.classList.toggle(
        "expanded-card__progress-track--seekable",
        music.canSeek && music.durationMs > 0
      );

      if (music.sourceAppId !== lastSourceAppId) {
        lastSourceAppId = music.sourceAppId;
        if (visible) {
          refreshVolume();
        }
      }

      renderProgress();
      syncTicker();
    },

    setVisible(nextVisible: boolean): void {
      visible = nextVisible;
      root.classList.toggle("island-view--visible", nextVisible);
      renderProgress();
      syncTicker();
      syncVolumePoller();
    },

    destroy(): void {
      if (tickerId !== null) {
        window.clearInterval(tickerId);
        tickerId = null;
      }
      if (volumePollerId !== null) {
        window.clearInterval(volumePollerId);
        volumePollerId = null;
      }
      prevBtn.removeEventListener("click", handlePrev);
      playPauseBtn.removeEventListener("click", handlePlayPause);
      nextBtn.removeEventListener("click", handleNext);
      progressTrack.removeEventListener("click", handleSeek);
      progressSection.removeEventListener("click", stopControlClick);
      controls.removeEventListener("click", stopControlClick);
      volumeRow.removeEventListener("click", stopControlClick);
      muteBtn.removeEventListener("click", handleMuteToggle);
      volumeSlider.removeEventListener("pointerdown", handleVolumePointerDown);
      volumeSlider.removeEventListener("pointerup", handleVolumePointerUp);
      volumeSlider.removeEventListener("pointercancel", handleVolumePointerUp);
      volumeSlider.removeEventListener("input", handleVolumeInput);
      volumeSlider.removeEventListener("change", handleVolumeChange);
      root.removeEventListener("click", handleCardClick);
      root.removeEventListener("contextmenu", handleContextMenu);
      root.remove();
    },
  };
}
