import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { MusicState, MusicStatePayload } from "./types";

export function createDefaultMusicState(): MusicState {
  return {
    active: false,
    isPlaying: false,
    hasSession: false,
    status: "stopped",
    title: "",
    artist: "",
    albumTitle: "",
    artwork: null,
    durationMs: 0,
    positionMs: 0,
    playbackRate: 1,
    sourceAppId: null,
    sourceAppName: null,
    sourceInForeground: false,
    desktopVisible: false,
    canPlay: false,
    canPause: false,
    canNext: false,
    canPrevious: false,
    canSeek: false,
    receivedAtMs: Date.now(),
  };
}

function hydrateState(payload: MusicStatePayload): MusicState {
  return {
    ...payload,
    receivedAtMs: Date.now(),
  };
}

export function computeLivePositionMs(state: MusicState): number {
  if (!state.isPlaying) {
    return Math.max(0, state.positionMs);
  }
  const elapsed = Math.max(0, Date.now() - state.receivedAtMs);
  const projected = state.positionMs + elapsed * (state.playbackRate || 1);
  if (state.durationMs > 0) {
    return Math.min(state.durationMs, Math.max(0, projected));
  }
  return Math.max(0, projected);
}

export function formatTimeMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "0:00";
  }
  const totalSeconds = Math.floor(ms / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const paddedSec = seconds.toString().padStart(2, "0");

  if (hours > 0) {
    return `${hours}:${minutes.toString().padStart(2, "0")}:${paddedSec}`;
  }
  return `${minutes}:${paddedSec}`;
}

export function logMusicDiag(
  tag: "[MUSIC-FRONTEND]" | "[MUSIC-ISLAND]" | "[ISLAND-RENDER]",
  detail: string
): void {
  const line = `${tag} ${detail}`;
  console.log(line);
  void invoke("log_frontend_diag", { message: line }).catch(() => {});
}

export async function getMusicState(): Promise<MusicState> {
  try {
    const payload = await invoke<MusicStatePayload>("get_music_state");
    logMusicDiag(
      "[MUSIC-FRONTEND]",
      `getMusicState -> hasSession=${payload.hasSession} status=${payload.status} isPlaying=${payload.isPlaying} sourceInForeground=${payload.sourceInForeground} sourceAppId=${payload.sourceAppId ?? "null"}`
    );
    return hydrateState(payload);
  } catch (err) {
    logMusicDiag("[MUSIC-FRONTEND]", `getMusicState error: ${String(err)}`);
    return createDefaultMusicState();
  }
}

export async function subscribeMusicState(
  onUpdate: (state: MusicState) => void
): Promise<UnlistenFn> {
  logMusicDiag("[MUSIC-FRONTEND]", "Subscribing to Tauri event music-state-changed");
  const unlisten = await listen<MusicStatePayload>(
    "music-state-changed",
    (event) => {
      const p = event.payload;
      logMusicDiag(
        "[MUSIC-FRONTEND]",
        `Received music-state-changed -> hasSession=${p.hasSession} status=${p.status} isPlaying=${p.isPlaying} desktopVisible=${p.desktopVisible} sourceAppId=${p.sourceAppId ?? "null"} title=${JSON.stringify(p.title)}`
      );
      onUpdate(hydrateState(p));
    }
  );

  const initial = await getMusicState();
  onUpdate(initial);

  return unlisten;
}

export async function playPauseMusic(): Promise<void> {
  await invoke("music_play_pause");
}

export async function nextTrack(): Promise<void> {
  await invoke("music_next");
}

export async function previousTrack(): Promise<void> {
  await invoke("music_previous");
}

export async function seekMusic(positionMs: number): Promise<void> {
  await invoke("music_seek", { positionMs: Math.max(0, Math.round(positionMs)) });
}

export async function activateMusicSource(): Promise<boolean> {
  return invoke<boolean>("activate_music_source");
}


export async function getAppVolume(): Promise<import("./types").AppVolumeState> {
  try {
    return await invoke<import("./types").AppVolumeState>("get_app_volume");
  } catch {
    return {
      available: false,
      volume: 0,
      muted: false,
      sourceAppId: null,
    };
  }
}

export async function setAppVolume(
  volume: number
): Promise<import("./types").AppVolumeState> {
  const clamped = Math.max(0, Math.min(100, Math.round(volume)));
  return invoke<import("./types").AppVolumeState>("set_app_volume", {
    volume: clamped,
  });
}

export async function setAppMute(
  muted: boolean
): Promise<import("./types").AppVolumeState> {
  return invoke<import("./types").AppVolumeState>("set_app_mute", { muted });
}
