// Shared, read-mostly view of the engine for every module (and every window —
// each window has its own copy, kept in sync by engine events).

import { useEffect, useSyncExternalStore } from "react";
import { api, on } from "./bridge";
import type { EngineEvent, GroupLevel, Layers, Look, MatchState, MidiMessage, Show, TempoSource } from "./types";

export interface LiveSlide {
  presentation: number;
  slide: number;
  title: string;
  label: string;
  text: string;
  /** The next slide in the running order (arrangement and repeats included). */
  next?: [number, number] | null;
  /** Place in the song's own order. */
  index?: number | null;
}
export interface LogEntry { t: number; level: "info" | "warn"; message: string }

export interface EngineView {
  show: Show | null;
  live: LiveSlide | null;
  activeCue: number | null;
  programmer: Look;
  blackout: boolean;
  layers: Layers;
  lastScene: { applied: string[]; issues: string[]; unknown: string[] } | null;
  log: LogEntry[];
  error: string | null;
  activeEffects: number[];
  /** size fader (0..1) of running effects not at 100 % */
  effectSizes: Record<number, number>;
  /** "match background" running (engine state; the main window samples the picture) */
  matchBackground: MatchState | null;
  grandMaster: number;
  groupLevels: GroupLevel[];
  /** Lighting cue list step that's live (id). */
  cueListEntry: number | null;
  /** Last MIDI message heard (for "MIDI learn"), with a counter so repeats still register. */
  lastMidi: { message: MidiMessage; n: number } | null;
  /** Master tempo. `beatAt` = a performance.now() time that was on a beat (drives the tempo light). */
  tempo: { bpm: number; source: TempoSource; beatAt: number };
}

let state: EngineView = {
  show: null,
  live: null,
  activeCue: null,
  programmer: { fixtures: {} },
  blackout: false,
  layers: { media: null, audio: null, audio_loop: false, countdown: null, props: [] },
  lastScene: null,
  log: [],
  error: null,
  activeEffects: [],
  effectSizes: {},
  matchBackground: null,
  grandMaster: 1,
  groupLevels: [],
  cueListEntry: null,
  lastMidi: null,
  tempo: { bpm: 120, source: "manual", beatAt: 0 },
};
const tempoFrom = (bpm: number, beatPhase: number, source: TempoSource) => ({
  bpm,
  source,
  beatAt: performance.now() - beatPhase * (60000 / Math.max(1, bpm)),
});
const listeners = new Set<() => void>();
const set = (patch: Partial<EngineView>) => {
  state = { ...state, ...patch };
  // Editing the slide that's on screen updates the screen (like ProPresenter).
  if (patch.show && state.live) {
    const p = state.show?.presentations.find((x) => x.id === state.live!.presentation);
    const sl = p?.slides.find((x) => x.id === state.live!.slide);
    if (p && sl && (sl.text !== state.live.text || sl.label !== state.live.label || p.title !== state.live.title))
      state = { ...state, live: { ...state.live, text: sl.text, label: sl.label, title: p.title } };
  }
  listeners.forEach((l) => l());
};
const log = (level: LogEntry["level"], message: string) =>
  set({ log: [{ t: Date.now(), level, message }, ...state.log].slice(0, 200) });

// While someone is typing (slide text, fixture names…) this window's copy of the
// show is the truth. Each keystroke sends the whole show to the engine, and the
// engine answers "show changed"; re-reading the show at that moment can return
// a copy from a keystroke or two ago and wipe out letters just typed. So: skip
// re-reads that overlap a local edit, and re-sync once typing pauses.
const QUIET_MS = 600;
let lastLocalEdit = 0;
let resyncTimer: ReturnType<typeof setTimeout> | undefined;

async function refreshShow() {
  const started = Date.now();
  try {
    const show = await api.getShow();
    if (lastLocalEdit >= started) return; // edited meanwhile: this copy is stale
    set({ show, error: null });
  } catch (e) {
    set({ error: String(e) });
  }
}

function handle(ev: EngineEvent) {
  switch (ev.type) {
    case "show_changed":
      // Our own edits echo back here; other windows' edits are picked up once we're idle.
      if (Date.now() - lastLocalEdit > QUIET_MS) void refreshShow();
      break;
    case "layers_changed":
      set({ layers: ev.layers });
      break;
    case "slide_live":
      set({ live: ev });
      break;
    case "slide_cleared":
      set({ live: null });
      break;
    case "cue_fired":
      set({ activeCue: ev.cue, blackout: false });
      log("info", `Cue ${ev.cue}: ${ev.name}`);
      break;
    case "cue_released":
      set({ activeCue: null });
      break;
    case "programmer_changed":
      set({ programmer: ev.look });
      break;
    case "scene_built":
      set({ lastScene: ev });
      break;
    case "blackout_changed":
      set({ blackout: ev.on });
      break;
    case "match_background_changed":
      set({ matchBackground: ev.state });
      break;
    case "effects_changed":
      set({ activeEffects: ev.active, effectSizes: Object.fromEntries((ev.sizes ?? []).map((s) => [s.effect, s.size])) });
      break;
    case "tempo_changed":
      set({ tempo: tempoFrom(ev.bpm, ev.beat_phase, ev.source) });
      break;
    case "cue_list_changed":
      set({ cueListEntry: ev.entry });
      break;
    case "masters_changed":
      set({ grandMaster: ev.grand_master, groupLevels: ev.groups });
      break;
    case "midi_received":
      set({ lastMidi: { message: ev.message, n: (state.lastMidi?.n ?? 0) + 1 } });
      break;
    case "mixer_out":
      // Fader moves and EQ tweaks are too chatty for the status line; only show cue-like actions.
      if (ev.command.type === "recall_scene") log("info", `Mixer: recall scene ${ev.command.scene}`);
      break;
    case "log":
      log(ev.level, ev.message);
      break;
  }
}

let started = false;
function start() {
  if (started) return;
  started = true;
  // A window opened mid-service picks up what's already live.
  Promise.all([refreshShow(), api.status()])
    .then(([, s]) => {
      let live: LiveSlide | null = null;
      if (s.live_slide && state.show) {
        const [pid, sid] = s.live_slide;
        const p = state.show.presentations.find((x) => x.id === pid);
        const sl = p?.slides.find((x) => x.id === sid);
        if (p && sl) live = { presentation: pid, slide: sid, title: p.title, label: sl.label, text: sl.text, next: s.live_next ?? null, index: s.live_index ?? null };
      }
      set({
        activeCue: s.active_cue,
        programmer: s.programmer,
        layers: s.layers,
        live,
        activeEffects: s.active_effects ?? [],
        effectSizes: Object.fromEntries((s.effect_sizes ?? []).map((x) => [x.effect, x.size])),
        matchBackground: s.match_background ?? null,
        grandMaster: s.grand_master ?? 1,
        groupLevels: s.group_levels ?? [],
        blackout: s.blackout ?? false,
        cueListEntry: s.cue_list_entry ?? null,
        ...(s.bpm ? { tempo: tempoFrom(s.bpm, s.beat_phase ?? 0, s.tempo_source ?? "manual") } : {}),
      });
    })
    .catch(() => {});
  on("engine-event", handle);
  on("mixer-error", (m) => log("warn", m));
}

/** Be told about every change to the engine view outside React. Returns "unsubscribe". */
export function subscribeEngine(l: () => void): () => void {
  start();
  listeners.add(l);
  return () => void listeners.delete(l);
}

/** Current engine view outside React (e.g. background samplers). */
export function getEngine(): EngineView {
  start();
  return state;
}

export function useEngine(): EngineView {
  useEffect(start, []);
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );
}

/** Edit the show locally, then hand the whole thing back to the engine. */
export async function updateShow(mutate: (draft: Show) => void) {
  if (!state.show) return;
  const draft: Show = structuredClone(state.show);
  mutate(draft);
  lastLocalEdit = Date.now();
  set({ show: draft });
  clearTimeout(resyncTimer);
  resyncTimer = setTimeout(() => void refreshShow(), QUIET_MS + 50);
  try {
    await api.send({ type: "replace_show", show: draft });
  } catch (e) {
    log("warn", `Change not saved: ${e}`);
  }
}

export const send = (c: Parameters<typeof api.send>[0]) =>
  api.send(c).catch((e) => log("warn", String(e)));

export { log as pushLog };
