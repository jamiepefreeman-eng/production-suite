// Master tempo controls: a beat light + BPM + TAP in the top bar, and a panel with nudge,
// ×2 / ÷2, the BPM field and the tempo options (tap key, "tap overrides song", MIDI clock).
// The beat light is drawn with requestAnimationFrame straight to the DOM (no React render per beat).
import { useEffect, useRef, useState } from "react";
import { getEngine, send, updateShow, useEngine } from "./store";
import type { TempoSource } from "./types";

const SOURCE: Record<TempoSource, string> = {
  tap: "tapped",
  manual: "set by hand",
  song: "from the song",
  cue: "from a lighting cue",
  action: "from a slide / macro action",
  midi_clock: "from MIDI clock",
};

const round = (b: number) => Math.round(b * 10) / 10;

/** Name of a key for the settings box ("Space" for " "). */
export const keyName = (k: string) => (k === " " ? "Space" : k.length === 1 ? k.toUpperCase() : k);

/** Is this key press the tap key? Ignores typing in fields and shortcuts with ⌘/Ctrl/Alt. */
export function isTapKey(e: KeyboardEvent): boolean {
  const key = getEngine().show?.tempo?.tap_key ?? "t";
  if (!key || e.metaKey || e.ctrlKey || e.altKey || e.repeat) return false;
  const t = e.target as HTMLElement | null;
  if (t?.closest?.("input, textarea, select, [contenteditable=true]")) return false;
  return e.key.toLowerCase() === key.toLowerCase();
}

/** A dot (or any element) that flashes on every beat. */
export function BeatLight({ className = "beat-light" }: { className?: string }) {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const { bpm, beatAt } = getEngine().tempo;
      const beatMs = 60000 / Math.max(1, bpm);
      const into = (((performance.now() - beatAt) % beatMs) + beatMs) % beatMs;
      ref.current?.classList.toggle("on", into < Math.min(120, beatMs / 3));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);
  return <span ref={ref} className={className} aria-hidden />;
}

/** BPM number box that keeps what you type while focused (re-formatting would eat the decimal point). */
function BpmField({ bpm }: { bpm: number }) {
  const [text, setText] = useState(String(round(bpm)));
  const [focused, setFocused] = useState(false);
  useEffect(() => {
    if (!focused) setText(String(round(bpm)));
  }, [bpm, focused]);
  const commit = () => {
    const v = Number(text);
    if (Number.isFinite(v) && v > 0 && Math.abs(v - bpm) > 0.01) void send({ type: "set_bpm", bpm: v });
  };
  return (
    <input
      className="bpm-field"
      type="number"
      min={20}
      max={300}
      step={0.1}
      value={text}
      onFocus={() => setFocused(true)}
      onBlur={() => (setFocused(false), commit())}
      onChange={(e) => setText(e.target.value)}
      onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
      title="Master tempo (beats per minute)"
    />
  );
}

export function TapButton({ big }: { big?: boolean }) {
  return (
    <button className={`tap-btn ${big ? "big" : ""}`} onPointerDown={(e) => (e.preventDefault(), void send({ type: "tap_tempo" }))} title="Tap in time with the music (4 or more taps)">
      <BeatLight className="tap-light" />
      TAP
    </button>
  );
}

/** The full tempo panel (top-bar popover; also usable on its own). */
export function TempoPanel() {
  const eng = useEngine();
  const { bpm, source } = eng.tempo;
  const t = eng.show?.tempo ?? { tap_overrides_song: false, tap_key: "t", follow_midi_clock: false };
  const [learning, setLearning] = useState(false);

  useEffect(() => {
    if (!learning) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      setLearning(false);
      if (e.key === "Escape") return;
      if (e.key === "Backspace" || e.key === "Delete") return void updateShow((d) => void (d.tempo.tap_key = ""));
      if (e.key.length === 1) void updateShow((d) => void (d.tempo.tap_key = e.key.toLowerCase()));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [learning]);

  return (
    <div className="tempo-panel">
      <div className="row">
        <TapButton big />
        <div className="tempo-read">
          <div className="row">
            <BpmField bpm={bpm} />
            <span className="muted">BPM</span>
          </div>
          <small className="muted">{SOURCE[source]}</small>
        </div>
      </div>
      <div className="row tempo-nudge">
        <button onClick={() => void send({ type: "set_bpm", bpm: bpm - 1 })} title="1 BPM slower">
          −1
        </button>
        <button onClick={() => void send({ type: "set_bpm", bpm: bpm + 1 })} title="1 BPM faster">
          +1
        </button>
        <button onClick={() => void send({ type: "scale_bpm", factor: 0.5 })} title="Half time">
          ÷2
        </button>
        <button onClick={() => void send({ type: "scale_bpm", factor: 2 })} title="Double time">
          ×2
        </button>
      </div>
      <label className="inline">
        <input type="checkbox" checked={t.tap_overrides_song} onChange={(e) => void updateShow((d) => void (d.tempo.tap_overrides_song = e.target.checked))} />
        Tap overrides song — once you tap, songs keep your tempo
      </label>
      <label className="inline">
        <input type="checkbox" checked={t.follow_midi_clock} onChange={(e) => void updateShow((d) => void (d.tempo.follow_midi_clock = e.target.checked))} />
        Follow MIDI clock (playback app / drum machine on a connected MIDI input)
      </label>
      <div className="row">
        <span className="muted">Tap key</span>
        <button className={learning ? "on" : ""} onClick={() => setLearning(!learning)} title="Click, then press the key to use (Backspace = no key)">
          {learning ? "Press a key…" : t.tap_key ? keyName(t.tap_key) : "none"}
        </button>
      </div>
      <small className="muted">
        Effects follow this tempo (one cycle per bar at ×1). A song's BPM (song settings) applies when the song goes live; a cue or
        a “Tempo” action can set it too.
      </small>
    </div>
  );
}

/** Top-bar chip: beat light, BPM, TAP; click the BPM for the panel. */
export function TempoChip() {
  const eng = useEngine();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("pointerdown", close);
    window.addEventListener("keydown", esc);
    return () => (window.removeEventListener("pointerdown", close), window.removeEventListener("keydown", esc));
  }, [open]);
  return (
    <div className="tempo-chip" ref={ref}>
      <button className={`tempo-bpm ${open ? "on" : ""}`} onClick={() => setOpen(!open)} title="Master tempo — click for nudge, ×2 / ÷2 and options">
        <BeatLight />
        {round(eng.tempo.bpm)} <small>BPM</small>
      </button>
      <TapButton />
      {open && (
        <div className="popover tempo-pop">
          <TempoPanel />
        </div>
      )}
    </div>
  );
}
