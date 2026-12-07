// Media inspector settings (MediaItem.settings) → CSS / canvas. Shared by the Presenter (render.tsx,
// the bin's inspector) and the Visualizer's screens, which can't import each other.

import type { MediaItem, MediaSettings } from "./types";

/** Same values as `MediaSettings::default()` in suite-core. */
export const DEFAULT_MEDIA_SETTINGS: MediaSettings = {
  brightness: 1,
  contrast: 1,
  saturation: 1,
  hue: 0,
  blur: 0,
  sepia: 0,
  invert: false,
  tint: null,
  tint_amount: 0,
  vignette: 0,
  scale: "fill",
  flip_h: false,
  flip_v: false,
  transition: "dissolve",
  transition_ms: 500,
  end: "loop",
  start_s: 0,
  end_s: null,
  rate: 1,
  volume: 0,
  fade_in_ms: 0,
  fade_out_ms: 0,
};

export function mediaSettings(item: MediaItem | null | undefined): MediaSettings {
  return { ...DEFAULT_MEDIA_SETTINGS, ...(item?.settings ?? {}) };
}

/**
 * CSS / canvas `filter` for the colour effects ("" when there are none). `blurPx` turns the blur setting
 * (% of the picture height) into pixels for a canvas; CSS uses container units.
 */
export function mediaFilter(s: MediaSettings, blurPx?: number): string {
  const f: string[] = [];
  if (s.brightness !== 1) f.push(`brightness(${s.brightness})`);
  if (s.contrast !== 1) f.push(`contrast(${s.contrast})`);
  if (s.saturation !== 1) f.push(`saturate(${s.saturation})`);
  if (s.hue) f.push(`hue-rotate(${s.hue}deg)`);
  if (s.sepia > 0) f.push(`sepia(${s.sepia})`);
  if (s.invert) f.push("invert(1)");
  if (s.blur > 0) f.push(blurPx != null ? `blur(${(s.blur * blurPx) / 100}px)` : `blur(${s.blur}cqh)`);
  return f.join(" ");
}

export function mediaFlip(s: MediaSettings): string {
  return s.flip_h || s.flip_v ? `scale(${s.flip_h ? -1 : 1}, ${s.flip_v ? -1 : 1})` : "";
}

/** Nothing changed from how the file looks. */
export function plainLook(s: MediaSettings): boolean {
  return !mediaFilter(s) && !mediaFlip(s) && !(s.tint && s.tint_amount > 0) && s.vignette <= 0 && s.scale === "fill";
}
