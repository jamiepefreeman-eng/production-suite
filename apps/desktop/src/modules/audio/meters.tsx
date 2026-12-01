// Console-style LED signal meters.
//
// The desk streams meter frames (`mixer-meters`, up to 20 Hz). We keep one small store here with
// console ballistics — instant rise, ~26 dB/s fall, peak hold 1.5 s, clip LED held 2 s — and each
// meter draws itself straight to the DOM on animation frames, so 32 meters never re-render React.

import { useEffect, useRef } from "react";
import { on } from "../../shared/bridge";
import type { MixerMeters } from "../../shared/types";

export const FLOOR = -90;
const FALL_DB_PER_S = 26;
const PEAK_HOLD_MS = 1500;
const CLIP_HOLD_MS = 2000;
/** At or above this a console's red OVER LED lights. */
export const CLIP_DB = -0.5;

interface Ch {
  target: number;
  db: number;
  peak: number;
  peakAt: number;
  clipAt: number;
  gate: number;
  comp: number;
}

const chans: Ch[] = [];
let lastFrame = 0;
let hasGr = false;
const subs = new Set<() => void>();
let raf = 0;
let prev = 0;

function chan(i: number): Ch {
  return (chans[i] ??= { target: FLOOR, db: FLOOR, peak: FLOOR, peakAt: 0, clipAt: 0, gate: 0, comp: 0 });
}

/** Feed one frame from the desk (also used by tests / the browser preview). */
export function pushMeters(m: MixerMeters) {
  const now = performance.now();
  lastFrame = now;
  hasGr = m.gate_gr.length > 0 || m.comp_gr.length > 0;
  m.levels.forEach((db, i) => {
    const c = chan(i);
    c.target = db;
    if (db > c.db) c.db = db;
    if (db >= c.peak) {
      c.peak = db;
      c.peakAt = now;
    }
    if (db >= CLIP_DB) c.clipAt = now;
    c.gate = m.gate_gr[i] ?? 0;
    c.comp = m.comp_gr[i] ?? 0;
  });
  start();
}

function frame(t: number) {
  const dt = Math.min(0.1, (t - (prev || t)) / 1000);
  prev = t;
  const stale = t - lastFrame > 600; // desk stopped sending → let meters fall
  for (const c of chans) {
    if (!c) continue;
    if (stale) {
      c.target = FLOOR;
      c.gate = 0;
      c.comp = 0;
    }
    c.db = Math.max(c.target, c.db - FALL_DB_PER_S * dt);
    if (t - c.peakAt > PEAK_HOLD_MS) c.peak = Math.max(c.db, c.peak - FALL_DB_PER_S * dt);
  }
  subs.forEach((f) => f());
  const idle = stale && chans.every((c) => !c || (c.db <= FLOOR + 0.1 && c.peak <= FLOOR + 0.1));
  raf = idle || subs.size === 0 ? 0 : requestAnimationFrame(frame);
}

function start() {
  if (!raf && subs.size) {
    prev = 0;
    raf = requestAnimationFrame(frame);
  }
}

/** Listen for desk meters while the Audio module is open. */
export function useMeterFeed() {
  useEffect(() => on("mixer-meters", pushMeters), []);
}

/** Where a level sits on the strip (0 bottom … 1 top), console-style scale: more room near the top. */
const MARKS: [number, number][] = [
  [-60, 0],
  [-40, 0.14],
  [-30, 0.28],
  [-18, 0.5],
  [-12, 0.64],
  [-6, 0.8],
  [-3, 0.89],
  [0, 1],
];
export function meterPos(db: number): number {
  if (db <= MARKS[0][0]) return 0;
  for (let i = 1; i < MARKS.length; i++) {
    const [d1, p1] = MARKS[i];
    const [d0, p0] = MARKS[i - 1];
    if (db <= d1) return p0 + ((db - d0) / (d1 - d0)) * (p1 - p0);
  }
  return 1;
}

function useMeter(channel: number, draw: (c: Ch, now: number) => void) {
  useEffect(() => {
    const f = () => draw(chan(channel - 1), performance.now());
    subs.add(f);
    f();
    start();
    return () => void subs.delete(f);
  }, [channel]);
}

/** Vertical LED strip: green → yellow → red, peak-hold LED and a clip LED on top. */
export function LedMeter({ channel, scale }: { channel: number; scale?: boolean }) {
  const lit = useRef<HTMLDivElement>(null);
  const peak = useRef<HTMLDivElement>(null);
  const clip = useRef<HTMLDivElement>(null);
  const sig = useRef<HTMLDivElement>(null);
  useMeter(channel, (c, now) => {
    const p = meterPos(c.db);
    if (lit.current) lit.current.style.clipPath = `inset(${((1 - p) * 100).toFixed(1)}% 0 0 0)`;
    if (peak.current) {
      const pp = meterPos(c.peak);
      peak.current.style.bottom = `calc(${(pp * 100).toFixed(1)}% - 2px)`;
      peak.current.style.opacity = c.peak > -60 ? "1" : "0";
      peak.current.dataset.zone = c.peak >= -3 ? "r" : c.peak >= -12 ? "y" : "g";
    }
    clip.current?.classList.toggle("on", now - c.clipAt < CLIP_HOLD_MS);
    sig.current?.classList.toggle("on", c.db > -60);
  });
  return (
    <div className={`au-meter ${scale ? "scaled" : ""}`} title="Input signal (pre-fader). Aim for peaks in the yellow; red = clipping, turn the gain down.">
      <div className="au-clip" ref={clip}>
        CLIP
      </div>
      <div className="au-meter-bar">
        <div className="au-meter-off" />
        <div className="au-meter-lit" ref={lit} />
        <div className="au-meter-peak" ref={peak} />
      </div>
      <div className="au-sig" ref={sig} title="Signal present" />
      {scale && (
        <div className="au-meter-scale">
          {[0, -6, -12, -18, -30, -40].map((d) => (
            <span key={d} style={{ bottom: `${meterPos(d) * 100}%` }}>
              {d}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

/** Gain-reduction LEDs for the gate / compressor (lit while they're working). */
export function GrLed({ channel, kind, label }: { channel: number; kind: "gate" | "comp"; label: string }) {
  const el = useRef<HTMLSpanElement>(null);
  useMeter(channel, (c) => {
    const gr = c[kind];
    el.current?.classList.toggle("act", gr >= 1);
    if (el.current) el.current.title = hasGr ? `${kind === "gate" ? "Gate" : "Compressor"}: ${gr >= 0.5 ? `-${gr.toFixed(1)} dB` : "no gain reduction"}` : "";
  });
  return (
    <span ref={el} className="gr">
      {label}
    </span>
  );
}

/** Horizontal gain-reduction bar (dB pulled down) for the gate / compressor blocks. */
export function GrBar({ channel, kind }: { channel: number; kind: "gate" | "comp" }) {
  const bar = useRef<HTMLDivElement>(null);
  const txt = useRef<HTMLElement>(null);
  useMeter(channel, (c) => {
    const gr = c[kind];
    if (bar.current) bar.current.style.width = `${Math.min(100, (gr / 24) * 100).toFixed(1)}%`;
    if (txt.current) txt.current.textContent = hasGr ? (gr >= 0.5 ? `-${gr.toFixed(1)} dB` : "0 dB") : "—";
  });
  return (
    <div className="au-gr" title="Gain reduction: how much this is turning the signal down right now">
      <span>Reduction</span>
      <div className="au-gr-track">
        <div ref={bar} />
      </div>
      <b ref={txt}>—</b>
    </div>
  );
}
