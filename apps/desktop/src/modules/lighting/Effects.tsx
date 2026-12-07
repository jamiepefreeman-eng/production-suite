// Effects in Program mode: tiles next to the cues (click = start / stop, size fader while running),
// a preset picker and an editor that changes the running effect live (the stage plan and the
// Visualizer show it as you edit). The engine plays them (suite_core::lighting::effects), so they
// run the same from cues, the show page, macros, MIDI and the scene builder.

import { useEffect, useState } from "react";
import { api, confirmDialog } from "../../shared/bridge";
import { send, updateShow, useEngine } from "../../shared/store";
import type {
  ColourBlend,
  Effect,
  EffectDirection,
  EffectLayer,
  EffectPreset,
  EffectRate,
  FixtureOrder,
  IntensityMode,
  MoveShape,
  Rgb,
  Show,
  Waveform,
} from "../../shared/types";

const toHex = (c: Rgb) =>
  "#" +
  [c.r, c.g, c.b]
    .map((v) =>
      Math.round(Math.max(0, Math.min(1, v)) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("");
const fromHex = (h: string): Rgb => ({
  r: parseInt(h.slice(1, 3), 16) / 255,
  g: parseInt(h.slice(3, 5), 16) / 255,
  b: parseInt(h.slice(5, 7), 16) / 255,
});

const LAYERS: [EffectLayer, string][] = [
  ["intensity", "Dimmer"],
  ["colour", "Colour"],
  ["position", "Position"],
];
const WAVES: [Waveform, string][] = [
  ["sine", "Sine (smooth)"],
  ["triangle", "Triangle"],
  ["ramp_up", "Ramp up"],
  ["ramp_down", "Ramp down"],
  ["square", "Square (on / off)"],
  ["step", "Step (one at a time)"],
  ["random", "Random"],
  ["smooth_random", "Smooth random"],
];
const ORDERS: [FixtureOrder, string][] = [
  ["left_to_right", "Left → right"],
  ["group", "Group order"],
  ["centre_out", "Centre out"],
  ["odd_even", "Odd / even"],
  ["random", "Random"],
];
const DIRECTIONS: [EffectDirection, string][] = [
  ["forward", "Forward"],
  ["reverse", "Reverse"],
  ["bounce", "Bounce (there and back)"],
];
const SHAPES: [MoveShape, string][] = [
  ["circle", "Circle"],
  ["figure8", "Figure 8"],
  ["pan_sweep", "Pan sweep"],
  ["tilt_wave", "Tilt wave"],
  ["fan", "Fan in / out"],
  ["cross", "Cross (X)"],
  ["ballyhoo", "Ballyhoo"],
];
/** ×1 = one cycle per bar (4 beats). */
const MULTIPLIERS: [number, string][] = [
  [0.125, "÷8 (8 bars)"],
  [0.25, "÷4 (4 bars)"],
  [0.5, "÷2 (2 bars)"],
  [1, "×1 (1 bar)"],
  [2, "×2 (½ bar)"],
  [4, "×4 (1 beat)"],
  [8, "×8 (½ beat)"],
];
const RAINBOW: Rgb[] = [
  { r: 1, g: 0, b: 0 },
  { r: 1, g: 1, b: 0 },
  { r: 0, g: 1, b: 0 },
  { r: 0, g: 1, b: 1 },
  { r: 0, g: 0, b: 1 },
  { r: 1, g: 0, b: 1 },
];

const label = <T extends string>(list: [T, string][], v: T) => list.find((x) => x[0] === v)?.[1] ?? v;

/** Preview swatch for a tile / chip. */
export function effectSwatch(e: Effect) {
  const pal = e.palette ?? [];
  if (e.layer === "colour" && pal.length) {
    if (pal.length === 1) return toHex(pal[0]);
    const n = pal.length;
    if (e.blend === "snap")
      return `linear-gradient(90deg, ${pal.map((c, i) => `${toHex(c)} ${(i / n) * 100}% ${((i + 1) / n) * 100}%`).join(", ")})`;
    return `linear-gradient(90deg, ${[...pal, pal[0]].map(toHex).join(", ")})`;
  }
  if (e.layer === "position") return "repeating-linear-gradient(90deg, #a78bfa 0 6px, #4c1d95 6px 12px)";
  const c = pal[0] ? toHex(pal[0]) : "#ffffff";
  return `linear-gradient(90deg, #000, ${c}, #000)`;
}

/** "Back Wall, Movers" / "3 lights" / "all lights". */
function targetText(e: Effect) {
  const parts = [...(e.groups ?? [])];
  if (e.fixtures?.length) parts.push(`${e.fixtures.length} light${e.fixtures.length === 1 ? "" : "s"}`);
  return parts.length ? parts.join(", ") : "all lights";
}

let presetCache: EffectPreset[] | null = null;
function usePresets(): EffectPreset[] {
  const [p, setP] = useState<EffectPreset[]>(presetCache ?? []);
  useEffect(() => {
    if (presetCache) return;
    api
      .effectPresets()
      .then((x) => {
        presetCache = x;
        setP(x);
      })
      .catch(() => {});
  }, []);
  return p;
}

export default function EffectTiles({ show, sel }: { show: Show; sel: number[] }) {
  const { activeEffects, effectSizes } = useEngine();
  const [editing, setEditing] = useState<number | null>(null);
  const [picking, setPicking] = useState(false);

  /** New effect from a preset, on the selected lights (the matching group if there is one). */
  const add = (base: Effect) => {
    const g = show.groups.find((x) => sel.length > 0 && x.fixtures.length === sel.length && x.fixtures.every((f) => sel.includes(f)));
    const id = Math.max(0, ...show.effects.map((e) => e.id)) + 1;
    const effect: Effect = {
      ...structuredClone(base),
      id,
      name: base.name || `Effect ${id}`,
      groups: g ? [g.name] : sel.length ? [] : base.groups,
      fixtures: g ? [] : sel.length ? [...sel] : base.fixtures,
    };
    setPicking(false);
    void updateShow((d) => {
      d.effects.push(effect);
      // Put it on the show page too (before the faders).
      if (d.show_page.items.length) {
        const at = d.show_page.items.findIndex((i) => i.kind.type === "grand_master" || i.kind.type === "group_master");
        const item = {
          id: Math.max(0, ...d.show_page.items.map((i) => i.id)) + 1,
          kind: { type: "effect" as const, effect: id },
          label: "",
          color: "",
          midi: null,
        };
        d.show_page.items.splice(at < 0 ? d.show_page.items.length : at, 0, item);
      }
    }).then(() => {
      setEditing(id);
      // Start it, so the edit shows on the plan and in the Visualizer straight away.
      void send({ type: "set_effect", effect: id, on: true });
    });
  };

  const edited = show.effects.find((e) => e.id === editing);
  return (
    <>
      <div className="lk-fx-divider">
        Effects
        <button className="link" onClick={() => setPicking(true)} title="New effect from a preset (on the selected lights)">
          + new
        </button>
        {activeEffects.length > 0 && (
          <button className="link" onClick={() => activeEffects.forEach((id) => void send({ type: "set_effect", effect: id, on: false }))} title="Stop every running effect">
            stop all
          </button>
        )}
      </div>
      {show.effects.map((e) => {
        const on = activeEffects.includes(e.id);
        const size = effectSizes[e.id] ?? 1;
        return (
          <div
            key={e.id}
            className={`lk-cue lk-fx ${on ? "active" : ""} ${e.enabled === false ? "disabled" : ""}`}
            onClick={() => send({ type: "set_effect", effect: e.id, on: !on })}
            title={on ? "Running — click to stop" : "Click to start"}
          >
            <div className="lk-fx-swatch" style={{ background: effectSwatch(e) }} />
            <div className="lk-cue-name">{e.name}</div>
            {on ? (
              <input
                className="lk-fx-size"
                type="range"
                min={0}
                max={100}
                value={Math.round(size * 100)}
                title={`Size ${Math.round(size * 100)}% — how much of the effect shows`}
                onClick={(ev) => ev.stopPropagation()}
                onPointerDown={(ev) => ev.stopPropagation()}
                onChange={(ev) => void send({ type: "set_effect_size", effect: e.id, size: Number(ev.target.value) / 100 })}
              />
            ) : (
              <div className="lk-cue-meta">
                <span>{label(LAYERS, e.layer)}</span>
                <span>{targetText(e)}</span>
              </div>
            )}
            <button
              className="icon lk-cue-del"
              title="Edit effect"
              onClick={(ev) => {
                ev.stopPropagation();
                setEditing(e.id);
              }}
            >
              ✎
            </button>
          </div>
        );
      })}
      {picking && <PresetPicker show={show} onPick={add} onClose={() => setPicking(false)} />}
      {edited && <EffectEditor e={edited} show={show} sel={sel} onClose={() => setEditing(null)} />}
    </>
  );
}

function PresetPicker({ show, onPick, onClose }: { show: Show; onPick: (e: Effect) => void; onClose: () => void }) {
  const presets = usePresets();
  const saved = show.effect_presets ?? [];
  const section = (title: string, items: Effect[]) =>
    items.length > 0 && (
      <div key={title}>
        <h4>{title}</h4>
        <div className="fx-preset-grid">
          {items.map((e, i) => (
            <button key={`${title}${i}`} className="fx-preset" onClick={() => onPick(e)}>
              <span className="lk-fx-swatch" style={{ background: effectSwatch(e) }} />
              {e.name}
            </button>
          ))}
        </div>
      </div>
    );
  const of = (l: EffectLayer) => presets.filter((p) => p.effect.layer === l).map((p) => p.effect);
  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal fx-picker" onClick={(ev) => ev.stopPropagation()}>
        <h3>New effect</h3>
        <small className="muted">Plays on the lights you've selected (or the whole rig). You can change everything after.</small>
        {section("Saved", saved)}
        {section("Dimmer", of("intensity"))}
        {section("Colour", of("colour"))}
        {section("Position (moving lights)", of("position"))}
        {presets.length === 0 && <div className="muted">Loading presets…</div>}
        <div className="row end">
          <button onClick={onClose}>Cancel</button>
        </div>
      </div>
    </div>
  );
}

function EffectEditor({ e, show, sel, onClose }: { e: Effect; show: Show; sel: number[]; onClose: () => void }) {
  const { activeEffects } = useEngine();
  const running = activeEffects.includes(e.id);
  const [presetName, setPresetName] = useState<string | null>(null);
  const set = (patch: Partial<Effect>) =>
    updateShow((d) => {
      const x = d.effects.find((y) => y.id === e.id);
      if (x) Object.assign(x, patch);
    });
  const groups = e.groups ?? [];
  const palette = e.palette ?? [];
  const toggleGroup = (name: string) => void set({ groups: groups.includes(name) ? groups.filter((g) => g !== name) : [...groups, name] });
  const slider = (value: number, min: number, max: number, step: number, onChange: (v: number) => void) => (
    <input type="range" min={min} max={max} step={step} value={value} onChange={(ev) => onChange(Number(ev.target.value))} />
  );

  return (
    <div className="lk-fx-editor floating" onClick={(ev) => ev.stopPropagation()}>
      <div className="row">
        <h3 className="grow">Effect</h3>
        <button className={running ? "on" : ""} onClick={() => void send({ type: "set_effect", effect: e.id, on: !running })} title="Run it while you edit (shows on the plan and in the Visualizer)">
          {running ? "■ Stop" : "▶ Preview"}
        </button>
      </div>
      <div className="lk-fx-preview" style={{ background: effectSwatch(e) }} />
      <label>Name</label>
      <input value={e.name} onChange={(ev) => void set({ name: ev.target.value })} />
      <label className="inline">
        <input type="checkbox" checked={e.enabled !== false} onChange={(ev) => void set({ enabled: ev.target.checked })} /> Enabled
      </label>

      <label>Changes</label>
      <div className="seg">
        {LAYERS.map(([l, t]) => (
          <button key={l} className={e.layer === l ? "on" : ""} onClick={() => void set({ layer: l, ...(l === "colour" && palette.length < 2 ? { palette: RAINBOW } : {}) })}>
            {t}
          </button>
        ))}
      </div>

      <label>Lights</label>
      <div className="fx-chips">
        {show.groups.map((g) => (
          <button key={g.name} className={`chip ${groups.includes(g.name) ? "on" : ""}`} onClick={() => toggleGroup(g.name)}>
            {g.name}
          </button>
        ))}
      </div>
      <div className="row">
        <small className="muted grow">
          {groups.length || e.fixtures?.length ? targetText(e) : "No group picked = every light that can do it"}
        </small>
        {sel.length > 0 && (
          <button className="link" onClick={() => void set({ groups: [], fixtures: [...sel] })} title="Use exactly the lights selected on the plan">
            use selected ({sel.length})
          </button>
        )}
        {(e.fixtures?.length ?? 0) > 0 && (
          <button className="link" onClick={() => void set({ fixtures: [] })}>
            clear lights
          </button>
        )}
      </div>

      <div className="fx-grid">
        <label>Wave</label>
        <select value={e.wave} onChange={(ev) => void set({ wave: ev.target.value as Waveform })}>
          {WAVES.map(([v, t]) => (
            <option key={v} value={v}>
              {t}
            </option>
          ))}
        </select>
        {e.wave === "square" && (
          <>
            <label>
              On for <b>{Math.round(e.duty * 100)}%</b>
            </label>
            {slider(e.duty, 0.05, 0.95, 0.05, (v) => void set({ duty: v }))}
          </>
        )}
        <label>Order</label>
        <select value={e.order} onChange={(ev) => void set({ order: ev.target.value as FixtureOrder })}>
          {ORDERS.map(([v, t]) => (
            <option key={v} value={v}>
              {t}
            </option>
          ))}
        </select>
        <label>Direction</label>
        <select value={e.direction} onChange={(ev) => void set({ direction: ev.target.value as EffectDirection })}>
          {DIRECTIONS.map(([v, t]) => (
            <option key={v} value={v}>
              {t}
            </option>
          ))}
        </select>
        <label title="0° = all together; 360° = one full wave across the lights">
          Spread <b>{Math.round(e.spread * 360)}°</b>
        </label>
        {slider(e.spread, 0, 1, 1 / 72, (v) => void set({ spread: v }))}
        <label title="This many lights next to each other move together">Blocks</label>
        <select value={e.blocks} onChange={(ev) => void set({ blocks: Number(ev.target.value) })}>
          {[1, 2, 3, 4, 6, 8].map((n) => (
            <option key={n} value={n}>
              {n === 1 ? "off" : `${n} together`}
            </option>
          ))}
        </select>
        <label title="Mirror the effect from the centre">Wings</label>
        <select value={e.wings} onChange={(ev) => void set({ wings: Number(ev.target.value) })}>
          <option value={1}>off</option>
          <option value={2}>2 (mirror from the centre)</option>
          <option value={3}>3</option>
          <option value={4}>4</option>
        </select>
      </div>

      <label>
        Speed <small className="muted">— follows the master tempo unless you pick a fixed BPM or free</small>
      </label>
      <div className="effect-rate">
        <select value={e.rate ?? "master"} onChange={(ev) => void set({ rate: ev.target.value as EffectRate })}>
          <option value="master">Master tempo</option>
          <option value="fixed">Fixed BPM</option>
          <option value="free">Free (seconds)</option>
        </select>
        {(e.rate ?? "master") !== "free" && (
          <select value={String(e.multiplier ?? 1)} onChange={(ev) => void set({ multiplier: Number(ev.target.value) })} title="How fast against the tempo: ×1 = one cycle per bar (4 beats)">
            {MULTIPLIERS.map(([v, l]) => (
              <option key={v} value={String(v)}>
                {l}
              </option>
            ))}
          </select>
        )}
        {e.rate === "fixed" && (
          <>
            <input className="bpm-input" type="number" min={20} max={300} step={1} value={e.bpm ?? 120} onChange={(ev) => void set({ bpm: Math.min(300, Math.max(20, Number(ev.target.value) || 120)) })} />
            <span className="muted">BPM</span>
          </>
        )}
      </div>
      {e.rate === "free" && (
        <>
          <label>
            <b>{(1 / Math.max(0.001, e.speed)).toFixed(e.speed > 1 ? 2 : 1)} s</b> per cycle
          </label>
          {/* Log scale: 1 per minute … 20 per second. */}
          {slider(Math.log(e.speed / (1 / 60)) / Math.log(20 * 60), 0, 1, 0.001, (v) => void set({ speed: Math.round((1 / 60) * Math.pow(20 * 60, v) * 1000) / 1000 }))}
        </>
      )}

      {e.layer === "intensity" && (
        <div className="fx-grid">
          <label>
            Low <b>{Math.round(e.min * 100)}%</b>
          </label>
          {slider(e.min, 0, 1, 0.01, (v) => void set({ min: v }))}
          <label>
            High <b>{Math.round(e.max * 100)}%</b>
          </label>
          {slider(e.max, 0, 1, 0.01, (v) => void set({ max: v }))}
          <label>Level</label>
          <select value={e.intensity_mode} onChange={(ev) => void set({ intensity_mode: ev.target.value as IntensityMode })}>
            <option value="multiply">Scale the cue's level</option>
            <option value="replace">Replace the level</option>
          </select>
          <label className="inline">
            <input type="checkbox" checked={palette.length > 0} onChange={(ev) => void set({ palette: ev.target.checked ? [{ r: 1, g: 1, b: 1 }] : [] })} /> Colour
          </label>
          {palette.length > 0 ? <input type="color" value={toHex(palette[0])} onChange={(ev) => void set({ palette: [fromHex(ev.target.value)] })} /> : <small className="muted">keeps the cue's colour</small>}
        </div>
      )}

      {e.layer === "colour" && (
        <>
          <label>Colours</label>
          <div className="fx-palette">
            {palette.map((c, i) => (
              <span key={i} className="fx-pal">
                <input type="color" value={toHex(c)} onChange={(ev) => void set({ palette: palette.map((x, j) => (j === i ? fromHex(ev.target.value) : x)) })} />
                {palette.length > 1 && (
                  <button className="icon" title="Remove" onClick={() => void set({ palette: palette.filter((_, j) => j !== i) })}>
                    ×
                  </button>
                )}
              </span>
            ))}
            <button onClick={() => void set({ palette: [...palette, palette[palette.length - 1] ?? { r: 1, g: 1, b: 1 }] })}>+ colour</button>
            <button onClick={() => void set({ palette: RAINBOW })}>Rainbow</button>
          </div>
          <div className="fx-grid">
            <label>Between colours</label>
            <select value={e.blend} onChange={(ev) => void set({ blend: ev.target.value as ColourBlend })}>
              <option value="fade">Fade</option>
              <option value="snap">Snap</option>
            </select>
            <label>
              Brightness <b>{Math.round(e.max * 100)}%</b>
            </label>
            {slider(e.max, 0, 1, 0.01, (v) => void set({ max: v }))}
          </div>
          <small className="muted">Brightness is used on lights that have no level in the cue.</small>
        </>
      )}

      {e.layer === "position" && (
        <div className="fx-grid">
          <label>Shape</label>
          <select value={e.shape} onChange={(ev) => void set({ shape: ev.target.value as MoveShape })}>
            {SHAPES.map(([v, t]) => (
              <option key={v} value={v}>
                {t}
              </option>
            ))}
          </select>
          <label>Around</label>
          <select
            value={e.centre?.type === "preset" ? e.centre.name : ""}
            onChange={(ev) => void set({ centre: ev.target.value ? { type: "preset", name: ev.target.value } : { type: "current" } })}
          >
            <option value="">Where they point now</option>
            {show.positions.map((p) => (
              <option key={p.name} value={p.name}>
                {p.name}
              </option>
            ))}
          </select>
          <label>
            Width <b>{Math.round(e.width)}°</b>
          </label>
          {slider(e.width, 0, 360, 5, (v) => void set({ width: v }))}
          <label>
            Height <b>{Math.round(e.height)}°</b>
          </label>
          {slider(e.height, 0, 180, 5, (v) => void set({ height: v }))}
        </div>
      )}

      <div className="fx-grid">
        <label>Fade in (s)</label>
        <input type="number" min={0} max={60} step={0.5} value={e.fade_in_ms / 1000} onChange={(ev) => void set({ fade_in_ms: Math.round(Math.max(0, Number(ev.target.value) || 0) * 1000) })} />
        <label>Fade out (s)</label>
        <input type="number" min={0} max={60} step={0.5} value={e.fade_out_ms / 1000} onChange={(ev) => void set({ fade_out_ms: Math.round(Math.max(0, Number(ev.target.value) || 0) * 1000) })} />
      </div>

      {presetName !== null && (
        <div className="row">
          <input autoFocus className="grow" placeholder="Preset name" value={presetName} onChange={(ev) => setPresetName(ev.target.value)} />
          <button
            className="primary"
            disabled={!presetName.trim()}
            onClick={() => {
              const name = presetName.trim();
              setPresetName(null);
              void updateShow((d) => {
                const p: Effect = { ...structuredClone(e), id: 0, name, groups: [], fixtures: [] };
                d.effect_presets = [...(d.effect_presets ?? []).filter((x) => x.name !== name), p];
              });
            }}
          >
            Save
          </button>
        </div>
      )}
      <div className="row end">
        <button
          className="danger-btn"
          onClick={() =>
            void confirmDialog(`Delete effect “${e.name}”?`).then((yes) => {
              if (!yes) return;
              onClose();
              void send({ type: "set_effect", effect: e.id, on: false });
              void updateShow((d) => {
                d.effects = d.effects.filter((x) => x.id !== e.id);
                d.cues.forEach((c) => (c.effects = (c.effects ?? []).filter((x) => x !== e.id)));
                d.cue_list.forEach((c) => (c.effects = c.effects.filter((x) => x !== e.id)));
                d.show_page.items = d.show_page.items.filter((i) => !(i.kind.type === "effect" && i.kind.effect === e.id));
              });
            })
          }
        >
          Delete
        </button>
        <button onClick={() => setPresetName(presetName === null ? e.name : null)} title="Keep these settings as a preset for new effects">
          Save as preset
        </button>
        <span className="grow" />
        <button className="primary" onClick={onClose}>
          Done
        </button>
      </div>
    </div>
  );
}

/** Effects a lighting cue starts (chip on the cue tile; click to pick). */
export function CueEffects({ show, cue }: { show: Show; cue: number }) {
  // Where to open (fixed position: the cue strip scrolls and would clip it).
  const [open, setOpen] = useState<{ left: number; bottom: number } | null>(null);
  const c = show.cues.find((x) => x.id === cue);
  if (!c) return null;
  const list = c.effects ?? [];
  const mb = c.match_background ?? null;
  const setMatch = (v: string) =>
    updateShow((d) =>
      d.cues
        .filter((x) => x.id === cue)
        .forEach((x) => (x.match_background = v === "" ? null : { on: v === "on", fade_ms: x.match_background?.fade_ms ?? null, groups: [] })),
    );
  return (
    <span className="cue-fx-wrap" onClick={(ev) => ev.stopPropagation()}>
      <span className={`cue-bpm ${list.length || mb ? "set" : ""}`} title="Effects this cue starts, and match background — click to choose" onClick={(ev) => {
          const r = ev.currentTarget.getBoundingClientRect();
          setOpen(open ? null : { left: Math.max(8, Math.min(window.innerWidth - 236, r.right - 220)), bottom: window.innerHeight - r.top + 6 });
        }}>
        ✦{list.length ? ` ${list.length}` : ""}
        {mb ? (mb.on ? " 🎨" : " 🎨✕") : ""}
      </span>
      {open && (
        <div className="popover cue-fx-pop" style={{ left: open.left, bottom: open.bottom }} onPointerLeave={() => setOpen(null)}>
          <small className="muted">Starts with the cue, stops when another cue goes:</small>
          {show.effects.map((f) => {
            const on = list.includes(f.id);
            return (
              <label key={f.id} className="inline">
                <input
                  type="checkbox"
                  checked={on}
                  onChange={() => void updateShow((d) => d.cues.filter((x) => x.id === cue).forEach((x) => (x.effects = on ? (x.effects ?? []).filter((y) => y !== f.id) : [...(x.effects ?? []), f.id])))}
                />
                <span className="lk-fx-dot" style={{ background: effectSwatch(f) }} />
                {f.name}
              </label>
            );
          })}
          {show.effects.length === 0 && <small className="muted">No effects yet.</small>}
          <label className="inline" title="Lights follow the colours of the background on screen (Lighting › Match background ⚙ chooses which)">
            🎨 Match background
            <select value={mb ? (mb.on ? "on" : "off") : ""} onChange={(e) => void setMatch(e.target.value)}>
              <option value="">unchanged</option>
              <option value="on">on</option>
              <option value="off">off</option>
            </select>
          </label>
        </div>
      )}
    </span>
  );
}

