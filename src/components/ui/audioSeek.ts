/** Seconds moved by one Left or Right press on a focused playback slider. */
export const AUDIO_SEEK_STEP_SECONDS = 5;

export type AudioSeekDirection = "backward" | "forward";

export function clampAudioTime(time: number, duration: number): number {
  const safeDuration = Number.isFinite(duration) && duration > 0 ? duration : 0;
  if (safeDuration <= 0) return 0;
  if (!Number.isFinite(time) || time <= 0) return 0;
  return Math.min(safeDuration, time);
}

export function seekByArrowKey(
  currentTime: number,
  duration: number,
  direction: AudioSeekDirection,
): number {
  const delta =
    direction === "backward"
      ? -AUDIO_SEEK_STEP_SECONDS
      : AUDIO_SEEK_STEP_SECONDS;
  return clampAudioTime(currentTime + delta, duration);
}

export function arrowKeyToSeekDirection(
  key: string,
): AudioSeekDirection | null {
  if (key === "ArrowLeft") return "backward";
  if (key === "ArrowRight") return "forward";
  return null;
}
