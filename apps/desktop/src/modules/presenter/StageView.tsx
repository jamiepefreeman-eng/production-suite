// Stage display: the boxes of a stage layout (Show.stage_layouts, suite_core::presenter::stage) filled with
// live information — current / next slide (next = running order, from the engine), title, key, clock,
// countdown, the message typed for the stage, the song's section map, song timer, notes.
// Used full screen by OutputView (stage screens) and small in the layout editor.

import { useLayoutEffect, useRef, useState } from "react";
import type { LiveSlide } from "../../shared/store";
import type { Layers, Show, StageItem, StageLayout } from "../../shared/types";
import { groupColor, sequence } from "./groups";
import { CountdownText, useNow } from "./render";

/** Mirror of `suite_core::presenter::stage::default_layout()` — keep the two in step. */
export const DEFAULT_STAGE_LAYOUT: StageLayout = {
  id: 1,
  name: "Band",
  background: "#000000",
  items: [
    item(1, "title", 0.03, 0.02, 0.5, 0.07, 3.4, "#9ca3af", "left"),
    item(2, "key", 0.53, 0.02, 0.12, 0.07, 3.4, "#f59e0b", "left"),
    item(3, "countdown", 0.62, 0.02, 0.2, 0.07, 3.4, "#f59e0b", "right", { bold: true }),
    item(4, "clock", 0.82, 0.02, 0.15, 0.07, 3.6, "#e5e7eb", "right", { bold: true }),
    item(5, "current_slide", 0.03, 0.11, 0.94, 0.5, 8, "#ffffff", "left"),
    item(6, "next_slide", 0.03, 0.63, 0.94, 0.27, 5, "#9ca3af", "left", { caption: true }),
    item(7, "section_map", 0.03, 0.91, 0.94, 0.07, 2.8, "#9ca3af", "left"),
    item(8, "message", 0.03, 0.63, 0.94, 0.27, 7, "#ffffff", "center", { bold: true, fill: "#b91c1c" }),
  ],
};

function item(id: number, kind: StageItem["kind"], x: number, y: number, w: number, h: number, size: number, color: string, align: StageItem["align"], more: Partial<StageItem> = {}): StageItem {
  return { id, kind, x, y, w, h, size, color, align, bold: false, visible: true, caption: false, text: "", fill: "", ...more };
}

export const STAGE_KINDS: { kind: StageItem["kind"]; label: string; caption: string; hint: string }[] = [
  { kind: "current_slide", label: "Current slide", caption: "NOW", hint: "The words on screen now" },
  { kind: "next_slide", label: "Next slide", caption: "NEXT", hint: "The next slide in the service order (your arrangement, repeats included)" },
  { kind: "title", label: "Song & section", caption: "SONG", hint: "Song title — Verse 1" },
  { kind: "key", label: "Key", caption: "KEY", hint: "The song's key" },
  { kind: "clock", label: "Clock", caption: "TIME", hint: "Time of day" },
  { kind: "countdown", label: "Countdown", caption: "COUNTDOWN", hint: "The running countdown timer" },
  { kind: "message", label: "Message", caption: "MESSAGE", hint: "What you type in Presenter › Live › Message to stage (hidden when there's none)" },
  { kind: "section_map", label: "Section map", caption: "ORDER", hint: "V1 · C · V2 · C · B with the current section lit" },
  { kind: "song_timer", label: "Song timer", caption: "SONG TIME", hint: "Time since this song went live" },
  { kind: "notes", label: "Notes", caption: "NOTES", hint: "Your own words (reminders, set list…)" },
];

/** The layout a stage screen shows. */
export function stageLayoutFor(show: Show | null, layoutId?: number | null): StageLayout {
  const all = show?.stage_layouts ?? [];
  return all.find((l) => l.id === layoutId) ?? all[0] ?? DEFAULT_STAGE_LAYOUT;
}

/** Shrink the text until it fits its box (long slides on a big font). */
function useFit(dep: unknown, size: number) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    let s = 1;
    el.style.setProperty("--fit", "1");
    for (let i = 0; i < 12 && el.scrollHeight > el.clientHeight + 1 && s > 0.3; i++) {
      s *= 0.88;
      el.style.setProperty("--fit", String(s));
    }
  }, [dep, size]);
  return ref;
}

function fmtSecs(s: number) {
  s = Math.max(0, Math.floor(s));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export interface StageData {
  show: Show | null;
  live: LiveSlide | null;
  layers: Layers;
  /** When the live song went live (ms), for the song timer. */
  songSince: number | null;
}

function ItemBody({ it, d }: { it: StageItem; d: StageData }) {
  const now = useNow(1000);
  const { show, live, layers } = d;
  const p = show?.presentations.find((x) => x.id === live?.presentation);
  const nextP = live?.next ? show?.presentations.find((x) => x.id === live.next![0]) : undefined;
  const next = live?.next ? nextP?.slides.find((s) => s.id === live.next![1]) : undefined;
  switch (it.kind) {
    case "current_slide":
      return <>{live?.text ?? ""}</>;
    case "next_slide":
      return (
        <>
          {it.caption && <div className="stage-cap">NEXT{next ? ` · ${nextP && nextP.id !== p?.id ? `${nextP.title} — ` : ""}${next.label}` : ""}</div>}
          {next?.text ?? ""}
        </>
      );
    case "title":
      return <>{live ? `${live.title} — ${live.label}` : ""}</>;
    case "key":
      return <>{p?.key ? `Key ${p.key}` : ""}</>;
    case "clock":
      return <>{new Date(now).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</>;
    case "countdown":
      return layers.countdown ? (
        <>
          {layers.countdown.label} <CountdownText c={layers.countdown} />
        </>
      ) : null;
    case "message":
      return <>{layers.stage_message ?? ""}</>;
    case "song_timer":
      return <>{d.songSince != null && live ? fmtSecs((now - d.songSince) / 1000) : ""}</>;
    case "notes":
      return <>{it.text}</>;
    case "section_map": {
      if (!p) return null;
      // Runs of the same group in the song's order; the run holding the live slide is lit.
      const seq = sequence(p);
      const runs: { label: string; from: number; to: number }[] = [];
      seq.forEach((x, i) => {
        const last = runs[runs.length - 1];
        if (last && last.label === x.slide.label && last.to === i - 1) last.to = i;
        else runs.push({ label: x.slide.label, from: i, to: i });
      });
      const at = live?.index ?? seq.findIndex((x) => x.slide.id === live?.slide);
      return (
        <div className="stage-map">
          {runs.map((r, i) => (
            <span key={i} className={at >= r.from && at <= r.to ? "on" : ""} style={{ ["--group" as string]: groupColor(r.label, p) }}>
              {short(r.label)}
            </span>
          ))}
        </div>
      );
    }
  }
}

/** "Verse 1" → "V1", "Pre-Chorus" → "PC", "Chorus" → "C", "Bridge" → "B". */
function short(label: string) {
  const words = label.replace(/[()]/g, "").split(/[\s-]+/).filter(Boolean);
  const num = words.find((w) => /^\d+$/.test(w)) ?? "";
  const letters = words.filter((w) => !/^\d+$/.test(w)).map((w) => w[0].toUpperCase()).join("");
  return (letters || label.slice(0, 2)) + num;
}

function StageBox({ it, d }: { it: StageItem; d: StageData }) {
  const fitted = it.kind === "current_slide" || it.kind === "next_slide" || it.kind === "notes" || it.kind === "message";
  const content = it.kind + (d.live?.text ?? "") + (d.live?.next?.join(",") ?? "") + (d.layers.stage_message ?? "") + it.text + it.w + it.h;
  const ref = useFit(fitted ? content : null, it.size);
  if (!it.visible) return null;
  if (it.kind === "message" && !d.layers.stage_message) return null;
  if (it.kind === "countdown" && !d.layers.countdown) return null;
  const caption = it.caption && it.kind !== "next_slide" ? STAGE_KINDS.find((k) => k.kind === it.kind)?.caption : null;
  return (
    <div
      ref={ref}
      className={`stage-box kind-${it.kind}`}
      style={{
        left: `${it.x * 100}%`,
        top: `${it.y * 100}%`,
        width: `${it.w * 100}%`,
        height: `${it.h * 100}%`,
        color: it.color,
        textAlign: it.align,
        fontWeight: it.bold ? 700 : 400,
        background: it.fill || undefined,
        ["--size" as string]: it.size,
        // Slide text starts at the top of its box; one-line boxes sit in the middle.
        justifyContent: fitted && it.kind !== "message" ? "flex-start" : "center",
      }}
    >
      {caption && <div className="stage-cap">{caption}</div>}
      <div className="stage-text">
        <ItemBody it={it} d={d} />
      </div>
    </div>
  );
}

/** Draws a layout. The parent decides the size (full screen, or a 16:9 box in the editor). */
export default function StageView({ layout, d }: { layout: StageLayout; d: StageData }) {
  return (
    <div className="stage-view" style={{ background: layout.background || "#000" }}>
      {layout.items.map((it) => (
        <StageBox key={it.id} it={it} d={d} />
      ))}
    </div>
  );
}

/** When the live song changed (for the song timer). */
export function useSongSince(live: LiveSlide | null): number | null {
  const [since, setSince] = useState<{ p: number | null; at: number | null }>({ p: null, at: null });
  const pid = live?.presentation ?? null;
  if (pid !== since.p) setSince({ p: pid, at: pid == null ? null : Date.now() });
  return since.at;
}
