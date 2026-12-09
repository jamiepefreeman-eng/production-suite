import type { Rgb } from "../../shared/types";

export const SWATCHES: [string, string][] = [
  ["red", "#ff2222"],
  ["orange", "#ff7700"],
  ["amber", "#ffaa00"],
  ["yellow", "#ffee00"],
  ["green", "#22ee44"],
  ["teal", "#00ccbb"],
  ["cyan", "#00ffff"],
  ["blue", "#2222ff"],
  ["congo blue", "#3300ff"],
  ["purple", "#8800ff"],
  ["magenta", "#ff00ff"],
  ["pink", "#ff66bb"],
  ["warm white", "#ffc880"],
  ["white", "#ffffff"],
];

export const toHex = (c: Rgb) =>
  "#" +
  [c.r, c.g, c.b]
    .map((v) =>
      Math.round(Math.max(0, Math.min(1, v)) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("");

export const fromHex = (h: string): Rgb => ({
  r: parseInt(h.slice(1, 3), 16) / 255,
  g: parseInt(h.slice(3, 5), 16) / 255,
  b: parseInt(h.slice(5, 7), 16) / 255,
});
