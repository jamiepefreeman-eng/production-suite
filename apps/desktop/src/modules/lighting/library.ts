// The bundled fixture library (public/fixture-library.json, built by tools/build_fixture_library.py)
// and turning its modes into show profiles. Used by the Patch view and the patch import.

import type { Attr, Candidate, FixtureKind, FixtureProfile } from "../../shared/types";

// ─────────────────────────────────────────────── Library data

export interface LibMode {
  name: string;
  ch: [Attr, number, string][];
}
export interface LibFixture {
  model: string;
  kind: FixtureKind;
  type: string;
  src: "ofl" | "qlc";
  pan: number;
  tilt: number;
  beam: number;
  colors: [string, number, string][];
  gobos: number[];
  modes: LibMode[];
}
export interface Library {
  version: number;
  count: number;
  manufacturers: Record<string, LibFixture[]>;
}

let libraryPromise: Promise<Library> | null = null;
export function loadLibrary(): Promise<Library> {
  libraryPromise ??= fetch("fixture-library.json").then((r) => {
    if (!r.ok) throw new Error(`fixture library: HTTP ${r.status}`);
    return r.json() as Promise<Library>;
  });
  return libraryPromise;
}

export const slug = (s: string) =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
const hexToRgb = (h: string) => ({
  r: parseInt(h.slice(1, 3), 16) / 255,
  g: parseInt(h.slice(3, 5), 16) / 255,
  b: parseInt(h.slice(5, 7), 16) / 255,
});

/** Library mode -> a profile the engine understands. */
export function profileFromLibrary(
  manufacturer: string,
  f: LibFixture,
  m: LibMode,
): FixtureProfile {
  const attrs = new Set(m.ch.map((c) => c[0]));
  return {
    id: slug(`${manufacturer} ${f.model} ${m.name}`),
    manufacturer,
    model: f.model,
    mode: m.name,
    kind: f.kind,
    channels: m.ch.map(([attr, def, name]) => ({ attr, default: def, name })),
    gobo_slots: attrs.has("gobo") ? f.gobos : [],
    color_wheel: attrs.has("color_wheel")
      ? f.colors.map(([name, dmx, hex]) => ({ name, dmx, rgb: hexToRgb(hex) }))
      : [],
    pan_range: attrs.has("pan") ? f.pan : 0,
    tilt_range: attrs.has("tilt") ? f.tilt : 0,
    beam_angle: f.beam,
    needs_verification: false,
    needs_profile: false,
  };
}


/** Every library mode as a flat list for the patch import matcher. key = "manufacturer␁fixture index␁mode index". */
let candidates: Candidate[] | null = null;
export async function libraryCandidates(): Promise<Candidate[]> {
  if (candidates) return candidates;
  const lib = await loadLibrary();
  const out: Candidate[] = [];
  for (const [manufacturer, list] of Object.entries(lib.manufacturers))
    list.forEach((f, i) =>
      f.modes.forEach((m, j) => out.push({ key: `${manufacturer}\u0001${i}\u0001${j}`, manufacturer, model: f.model, mode: m.name, channels: m.ch.length })),
    );
  return (candidates = out);
}

/** A candidate key back to a show profile. */
export async function profileForKey(key: string): Promise<FixtureProfile | null> {
  const [man, i, j] = key.split("\u0001");
  const f = (await loadLibrary()).manufacturers[man]?.[Number(i)];
  const m = f?.modes[Number(j)];
  return f && m ? profileFromLibrary(man, f, m) : null;
}

/** Where a new fixture appears in the Visualizer, by type (adjust there). */
export function defaultPlacement(
  kind: FixtureKind,
  n: number,
): { position: [number, number, number]; rotation: [number, number, number] } {
  const x = -4 + (n % 9) * 1;
  if (kind === "moving_spot" || kind === "moving_wash")
    return { position: [x, 6, 0], rotation: [180, 0, 0] };
  if (kind === "puck" || kind === "strip")
    return { position: [x, 0.05, -3.5], rotation: [-12, 0, 0] };
  return { position: [x, 5, 5], rotation: [-135, 0, 0] };
}

