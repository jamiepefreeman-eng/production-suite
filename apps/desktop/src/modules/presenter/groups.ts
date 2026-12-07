// Groups (song sections) and arrangements (the order to play them in).
// A slide belongs to the group named by its label.

import type { Presentation, Slide } from "../../shared/types";

const DEFAULT_COLORS: [RegExp, string][] = [
  [/^intro/i, "#a3a30f"],
  [/^verse/i, "#2563eb"],
  [/^pre-?chorus/i, "#0d9488"],
  [/^chorus|^refrain/i, "#e11d48"],
  [/^bridge/i, "#9333ea"],
  [/^tag|^vamp|^turnaround/i, "#ea580c"],
  [/^outro|^ending|^interlude|^instrumental/i, "#57534e"],
  [/^blank/i, "#52525b"],
  [/^welcome|^announce/i, "#16a34a"],
];

export function groupColor(label: string, p?: Presentation) {
  const custom = p?.groups.find((g) => g.name === label);
  if (custom) return custom.color;
  return DEFAULT_COLORS.find(([re]) => re.test(label.trim()))?.[1] ?? "#4b5563";
}

/** Every group in this presentation: those used by slides (in order) plus extra ones. */
export function groupNames(p: Presentation): string[] {
  const out: string[] = [];
  for (const s of p.slides) if (!out.includes(s.label)) out.push(s.label);
  for (const g of p.groups) if (!out.includes(g.name)) out.push(g.name);
  return out;
}

export interface SeqSlide {
  slide: Slide;
  /** Position in the played order (unique even when a slide repeats). */
  pos: number;
  /** Arrangement entry this came from (for highlighting the right repeat). */
  entry: number;
}

/** Slides in the order they'll be played: the chosen arrangement, or as written. */
export function sequence(p: Presentation): SeqSlide[] {
  const arr = p.arrangement ? p.arrangements.find((a) => a.name === p.arrangement) : undefined;
  if (!arr) return p.slides.map((slide, i) => ({ slide, pos: i, entry: i }));
  const out: SeqSlide[] = [];
  arr.sequence.forEach((g, entry) => {
    for (const slide of p.slides.filter((s) => s.label === g)) out.push({ slide, pos: out.length, entry });
  });
  return out;
}

/**
 * Add a slide to `p` (mutates it) right after slide `after` (null = at the end) and return its id.
 * A normal slide joins the group of the slide before it, so it shows wherever that group plays.
 * A blank slide gets its own group ("Blank", "Blank 2"…); when an arrangement is chosen, that group is
 * put into the arrangement right after `entry` (the arrangement entry that was clicked), so it shows
 * there once — not in every repeat.
 */
export function insertSlide(
  p: Presentation,
  o: { after: number | null; entry: number | null; blank: boolean },
  make: (id: number, label: string) => Slide,
): number {
  const id = Math.max(0, ...p.slides.map((s) => s.id)) + 1;
  const idx = o.after == null ? p.slides.length - 1 : p.slides.findIndex((s) => s.id === o.after);
  const prev = idx >= 0 ? p.slides[idx] : p.slides[p.slides.length - 1];
  let label = prev?.label ?? (p.kind === "song" ? "Verse 1" : "Slide");
  if (o.blank) {
    const used = new Set(groupNames(p));
    label = "Blank";
    for (let n = 2; used.has(label); n++) label = `Blank ${n}`;
  }
  p.slides.splice(idx < 0 ? p.slides.length : idx + 1, 0, make(id, label));
  const arr = p.arrangement ? p.arrangements.find((a) => a.name === p.arrangement) : undefined;
  if (arr && !arr.sequence.includes(label)) {
    let at = o.entry != null ? o.entry + 1 : prev ? arr.sequence.lastIndexOf(prev.label) + 1 : arr.sequence.length;
    if (at <= 0 || at > arr.sequence.length) at = arr.sequence.length;
    arr.sequence.splice(at, 0, label);
  }
  return id;
}
