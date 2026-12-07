// Media inspector (ProPresenter-style): look, transition and playback settings of one media bin item.
// Saved in MediaItem.settings; applied by render.tsx wherever the media plays (outputs, Live preview)
// and by the Visualizer's screens. Changes show on screen straight away.

import { useState } from "react";
import { updateShow } from "../../shared/store";
import { DEFAULT_MEDIA_SETTINGS, mediaSettings } from "../../shared/mediaLook";
import type { MediaEnd, MediaItem, MediaScale, MediaSettings, MediaTransition } from "../../shared/types";
import { MediaFill } from "./render";

type Tab = "effects" | "transition" | "playback";

const LOOKS: { name: string; s: Partial<MediaSettings> }[] = [
  { name: "None", s: {} },
  { name: "Black & white", s: { saturation: 0, contrast: 1.1 } },
  { name: "Warm", s: { tint: "#ff8a3d", tint_amount: 0.25, saturation: 1.1 } },
  { name: "Cool", s: { tint: "#3d7bff", tint_amount: 0.25 } },
  { name: "Darker", s: { brightness: 0.6 } },
  { name: "Soft focus", s: { blur: 1.2, brightness: 0.9 } },
  { name: "Vintage", s: { sepia: 0.6, contrast: 0.9, vignette: 0.5 } },
  { name: "Dreamy", s: { blur: 0.6, saturation: 1.3, brightness: 1.1, vignette: 0.3 } },
];
const LOOK_KEYS: (keyof MediaSettings)[] = ["brightness", "contrast", "saturation", "hue", "blur", "sepia", "invert", "tint", "tint_amount", "vignette"];

function edit(id: number, patch: Partial<MediaSettings>) {
  return updateShow((d) => {
    const m = d.media.find((x) => x.id === id);
    if (m) m.settings = { ...mediaSettings(m), ...patch };
  });
}

function Slider({
  label,
  value,
  min,
  max,
  step,
  show,
  onChange,
  neutral,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  show: (v: number) => string;
  onChange: (v: number) => void;
  neutral?: number;
}) {
  return (
    <label className="mi-slider">
      <span className="mi-label">{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} onDoubleClick={() => neutral != null && onChange(neutral)} />
      <span className="mi-value">{show(value)}</span>
    </label>
  );
}

/** Seconds box that keeps what's typed until you leave it (typing "1." mustn't be reformatted). */
function Seconds({ value, onChange, placeholder }: { value: number | null; onChange: (v: number | null) => void; placeholder: string }) {
  const [text, setText] = useState<string | null>(null);
  return (
    <input
      className="short"
      inputMode="decimal"
      placeholder={placeholder}
      value={text ?? (value == null ? "" : String(Math.round(value * 100) / 100))}
      onFocus={() => setText(value == null ? "" : String(value))}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => {
        const t = (text ?? "").trim().replace(",", ".");
        setText(null);
        if (!t) return onChange(null);
        // 1:23.5 or 83.5
        const parts = t.split(":").map(Number);
        const v = parts.length === 2 ? parts[0] * 60 + parts[1] : parts[0];
        if (Number.isFinite(v) && v >= 0) onChange(v);
      }}
    />
  );
}

export default function MediaInspector({ item, onClose, isLive }: { item: MediaItem; onClose: () => void; isLive: boolean }) {
  const [tab, setTab] = useState<Tab>("effects");
  const [playing, setPlaying] = useState(false);
  const s = mediaSettings(item);
  const set = (patch: Partial<MediaSettings>) => void edit(item.id, patch);
  const isVideo = item.kind === "video";
  const pct = (v: number) => `${Math.round(v * 100)}%`;
  const changedLook = LOOK_KEYS.some((k) => s[k] !== DEFAULT_MEDIA_SETTINGS[k]);

  if (item.kind === "audio")
    return (
      <div className="media-inspector">
        <header className="row">
          <b className="grow ellipsis">⚙ {item.name}</b>
          <button className="icon" title="Close the inspector" onClick={onClose}>
            ✕
          </button>
        </header>
        <small className="muted">Audio files play on the audio layer — set looping and fades in the Audio panel (right-hand Tools › Audio).</small>
      </div>
    );

  return (
    <div className="media-inspector">
      <header className="row">
        <b className="grow ellipsis" title={item.name}>
          ⚙ {item.name}
        </b>
        {isLive && <span className="pp-mb-live">ON SCREEN</span>}
        <button className="icon" title="Close the inspector" onClick={onClose}>
          ✕
        </button>
      </header>
      <div className="pp-mb-preview-pic mi-preview" onClick={() => isVideo && setPlaying(!playing)} title={isVideo ? (playing ? "Click to stop the preview" : "Click to preview with these settings") : ""}>
        <MediaFill item={item} play={item.kind === "input" || (isVideo && playing)} />
        {isVideo && !playing && <span className="mi-play">▶</span>}
      </div>
      <div className="seg small fill mi-tabs">
        {(["effects", "transition", "playback"] as Tab[])
          .filter((t) => t !== "playback" || isVideo)
          .map((t) => (
            <button key={t} className={tab === t ? "on" : ""} onClick={() => setTab(t)}>
              {{ effects: "Effects", transition: "Transition", playback: "Playback" }[t]}
            </button>
          ))}
      </div>

      {tab === "effects" && (
        <div className="mi-body">
          <div className="mi-looks">
            {LOOKS.map((l) => (
              <button
                key={l.name}
                className="small"
                onClick={() => set({ ...Object.fromEntries(LOOK_KEYS.map((k) => [k, DEFAULT_MEDIA_SETTINGS[k]])), ...l.s })}
              >
                {l.name}
              </button>
            ))}
          </div>
          <Slider label="Brightness" value={s.brightness} min={0} max={2} step={0.05} show={pct} onChange={(v) => set({ brightness: v })} neutral={1} />
          <Slider label="Contrast" value={s.contrast} min={0} max={2} step={0.05} show={pct} onChange={(v) => set({ contrast: v })} neutral={1} />
          <Slider label="Saturation" value={s.saturation} min={0} max={2} step={0.05} show={pct} onChange={(v) => set({ saturation: v })} neutral={1} />
          <Slider label="Colour shift" value={s.hue} min={-180} max={180} step={5} show={(v) => `${v}°`} onChange={(v) => set({ hue: v })} neutral={0} />
          <Slider label="Blur" value={s.blur} min={0} max={5} step={0.1} show={(v) => v.toFixed(1)} onChange={(v) => set({ blur: v })} neutral={0} />
          <Slider label="Sepia" value={s.sepia} min={0} max={1} step={0.05} show={pct} onChange={(v) => set({ sepia: v })} neutral={0} />
          <Slider label="Vignette" value={s.vignette} min={0} max={1} step={0.05} show={pct} onChange={(v) => set({ vignette: v })} neutral={0} />
          <div className="mi-row">
            <span className="mi-label">Colour wash</span>
            <input type="color" value={s.tint ?? "#3366ff"} onChange={(e) => set({ tint: e.target.value, tint_amount: s.tint_amount || 0.3 })} />
            <input type="range" className="grow" min={0} max={1} step={0.05} value={s.tint_amount} onChange={(e) => set({ tint: s.tint ?? "#3366ff", tint_amount: Number(e.target.value) })} />
            <span className="mi-value">{pct(s.tint_amount)}</span>
          </div>
          <label className="inline">
            <input type="checkbox" checked={s.invert} onChange={(e) => set({ invert: e.target.checked })} /> Invert colours
          </label>
          <div className="mi-row">
            <span className="mi-label">Size</span>
            <div className="seg small">
              {(["fill", "fit", "stretch"] as MediaScale[]).map((k) => (
                <button key={k} className={s.scale === k ? "on" : ""} onClick={() => set({ scale: k })} title={{ fill: "Cover the screen (edges may be cropped)", fit: "Whole picture (may leave bars)", stretch: "Stretch to the screen's shape" }[k]}>
                  {{ fill: "Fill", fit: "Fit", stretch: "Stretch" }[k]}
                </button>
              ))}
            </div>
          </div>
          <div className="mi-row">
            <span className="mi-label">Flip</span>
            <label className="inline">
              <input type="checkbox" checked={s.flip_h} onChange={(e) => set({ flip_h: e.target.checked })} /> ↔
            </label>
            <label className="inline">
              <input type="checkbox" checked={s.flip_v} onChange={(e) => set({ flip_v: e.target.checked })} /> ↕
            </label>
          </div>
          {changedLook && <small className="muted">Double-click a slider to put it back.</small>}
        </div>
      )}

      {tab === "transition" && (
        <div className="mi-body">
          <small className="muted">How this comes on screen (and goes off when it's cleared).</small>
          <div className="seg small fill">
            {(["cut", "dissolve", "dip", "zoom"] as MediaTransition[]).map((k) => (
              <button key={k} className={s.transition === k ? "on" : ""} onClick={() => set({ transition: k })}>
                {{ cut: "Cut", dissolve: "Dissolve", dip: "Dip to black", zoom: "Zoom" }[k]}
              </button>
            ))}
          </div>
          {s.transition !== "cut" && (
            <Slider label="Length" value={s.transition_ms} min={100} max={4000} step={100} show={(v) => `${(v / 1000).toFixed(1)} s`} onChange={(v) => set({ transition_ms: v })} neutral={500} />
          )}
        </div>
      )}

      {tab === "playback" && isVideo && (
        <div className="mi-body">
          <span className="mi-label">At the end</span>
          <div className="seg small fill">
            {(["loop", "hold", "clear", "next_slide"] as MediaEnd[]).map((k) => (
              <button
                key={k}
                className={s.end === k ? "on" : ""}
                onClick={() => set({ end: k })}
                title={{ loop: "Play again from the start point", hold: "Stop on the last frame", clear: "Take it off screen", next_slide: "Go to the next slide in the service" }[k]}
              >
                {{ loop: "Loop", hold: "Stop", clear: "Clear", next_slide: "Next slide" }[k]}
              </button>
            ))}
          </div>
          <div className="mi-row">
            <span className="mi-label">Start at</span>
            <Seconds value={s.start_s || null} placeholder="0" onChange={(v) => set({ start_s: v ?? 0 })} />
            <span className="mi-label">End at</span>
            <Seconds value={s.end_s} placeholder="end" onChange={(v) => set({ end_s: v })} />
            <small className="muted">s</small>
          </div>
          <Slider label="Speed" value={s.rate} min={0.25} max={2} step={0.05} show={(v) => `${v.toFixed(2)}×`} onChange={(v) => set({ rate: v })} neutral={1} />
          <Slider label="Fade in" value={s.fade_in_ms} min={0} max={5000} step={100} show={(v) => (v ? `${(v / 1000).toFixed(1)} s` : "off")} onChange={(v) => set({ fade_in_ms: v })} neutral={0} />
          <Slider label="Fade out" value={s.fade_out_ms} min={0} max={5000} step={100} show={(v) => (v ? `${(v / 1000).toFixed(1)} s` : "off")} onChange={(v) => set({ fade_out_ms: v })} neutral={0} />
          {s.end === "loop" && s.fade_out_ms > 0 && <small className="muted">Fade out happens only when it doesn't loop.</small>}
          <Slider label="Sound" value={s.volume} min={0} max={1} step={0.05} show={(v) => (v ? pct(v) : "muted")} onChange={(v) => set({ volume: v })} neutral={0} />
          {s.volume > 0 && <small className="muted">Heard from this computer's sound output (like the audio layer), not from the screens.</small>}
        </div>
      )}

      <div className="row">
        <button className="small" onClick={() => void edit(item.id, { ...DEFAULT_MEDIA_SETTINGS })} title="Back to how the file looks and plays">
          Reset all
        </button>
      </div>
    </div>
  );
}
