// Filing imported songs into the show (shared by the Presenter's Add song / review screen and the
// main window's Downloads-watcher toasts), plus a tiny hand-off so a toast's "Edit" can open the
// Presenter's review screen without the shell importing the Presenter module.

import { useSyncExternalStore } from "react";
import { pushLog, updateShow } from "./store";
import type { ImportedSong, Presentation, Show } from "./types";

/** Library songs from the Downloads watcher land in. */
export const INBOX = "Inbox";
const BUILT_IN = ["Default", "Songs", "Scripture"];

/** A song already in the show with the same CCLI number (or, with no number on either, the same title). */
export function findDuplicate(show: Show, p: { ccli: string | null; title: string }, except?: number | null): Presentation | undefined {
  const songs = show.presentations.filter((x) => x.kind === "song" && x.id !== except);
  if (p.ccli) {
    const byNumber = songs.find((x) => x.ccli === p.ccli);
    if (byNumber) return byNumber;
  }
  const t = p.title.trim().toLowerCase();
  return songs.find((x) => !x.ccli && !p.ccli && x.title.trim().toLowerCase() === t);
}

export type DupChoice = "update" | "keep" | "skip";

/** Keep slide cues (lighting, media…) when a song's words are updated: matched by label + nth slide of that label. */
function carryTriggers(old: Presentation, fresh: Presentation) {
  const nth = (slides: Presentation["slides"], i: number) => slides.slice(0, i).filter((s) => s.label === slides[i].label).length;
  fresh.slides.forEach((s, i) => {
    const n = nth(fresh.slides, i);
    const match = old.slides.filter((o) => o.label === s.label)[n];
    if (match) {
      s.triggers = match.triggers;
      s.style = match.style;
      s.elements = match.elements;
    }
  });
}

/**
 * File a song. `replace`: update that song in place (same id, so services that use it follow; its theme,
 * library, slide cues and saved arrangements are kept). Otherwise it's added as a new song in `library`.
 * Returns the song's id.
 */
export async function fileSong(p: Presentation, o: { library: string; addToService?: boolean; replace?: number | null }): Promise<number> {
  let id = 0;
  await updateShow((d) => {
    const ex = o.replace != null ? d.presentations.find((x) => x.id === o.replace) : undefined;
    if (ex) {
      const fresh: Presentation = structuredClone(p);
      carryTriggers(ex, fresh);
      const labels = new Set(fresh.slides.map((s) => s.label));
      const kept = ex.arrangements.filter((a) => a.sequence.every((g) => labels.has(g)) && !fresh.arrangements.some((f) => f.name === a.name));
      Object.assign(ex, {
        title: fresh.title,
        ccli: fresh.ccli,
        authors: fresh.authors,
        copyright: fresh.copyright,
        key: fresh.key ?? ex.key,
        bpm: fresh.bpm ?? ex.bpm,
        chart: fresh.chart,
        source: fresh.source,
        slides: fresh.slides,
        arrangements: [...fresh.arrangements, ...kept],
        arrangement: fresh.arrangement ?? (kept.some((a) => a.name === ex.arrangement) ? ex.arrangement : null),
      });
      id = ex.id;
    } else {
      id = Math.max(0, ...d.presentations.map((x) => x.id)) + 1;
      const lib = o.library || "Songs";
      if (!BUILT_IN.includes(lib) && !d.libraries.includes(lib)) d.libraries.push(lib);
      const theme = d.themes.some((t) => t.name === p.theme) && p.theme !== "Default" ? p.theme : (d.themes.find((t) => t.name === "Worship")?.name ?? d.themes[0]?.name ?? "Default");
      d.presentations.push({ ...structuredClone(p), id, theme, library: BUILT_IN.includes(lib) ? "" : lib });
    }
    if (o.addToService && !d.playlist.includes(id)) d.playlist.push(id);
  });
  return id;
}

/** Take a song back out (toast "Undo"). */
export function removeSong(id: number) {
  return updateShow((d) => {
    d.presentations = d.presentations.filter((p) => p.id !== id);
    d.playlist = d.playlist.filter((x) => x !== id);
  });
}

export function addToService(id: number) {
  return updateShow((d) => void (d.playlist.includes(id) || d.playlist.push(id)));
}

/** SongSelect footers carry the church's CCLI licence number: fill it in if the show has none yet. */
export async function adoptLicense(show: Show | null, song: ImportedSong | null) {
  if (!show || !song?.license || show.ccli.license.trim()) return;
  const license = song.license;
  await updateShow((d) => void (d.ccli.license = license));
  pushLog("info", `CCLI licence # ${license} filled in from the SongSelect file (change it in Presenter › © CCLI)`);
}

// ───────────────────────────────────────────── "open the review screen for this song"

export interface ReviewRequest {
  song: ImportedSong;
  /** File name it came from ("" = pasted). */
  file: string;
  /** Update this song instead of adding a new one (it was already filed in the Inbox). */
  replaceId: number | null;
}

let pending: ReviewRequest | null = null;
const listeners = new Set<() => void>();

export function requestReview(r: ReviewRequest | null) {
  pending = r;
  listeners.forEach((l) => l());
}

export function useReviewRequest(): ReviewRequest | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => pending,
  );
}
