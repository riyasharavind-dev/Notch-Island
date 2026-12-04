export type PlaybackStatus = "playing" | "paused" | "stopped" | "closed";

export interface MusicStatePayload {
  active: boolean;
  isPlaying: boolean;
  hasSession: boolean;
  status: PlaybackStatus;
  title: string;
  artist: string;
  albumTitle: string;
  artwork: string | null;
  durationMs: number;
  positionMs: number;
  playbackRate: number;
  sourceAppId: string | null;
  sourceAppName: string | null;
  sourceInForeground: boolean;
  desktopVisible: boolean;
  canPlay: boolean;
  canPause: boolean;
  canNext: boolean;
  canPrevious: boolean;
  canSeek: boolean;
}

export interface MusicState extends MusicStatePayload {
  receivedAtMs: number;
}

export interface AppVolumeState {
  available: boolean;
  volume: number;
  muted: boolean;
  sourceAppId: string | null;
}
