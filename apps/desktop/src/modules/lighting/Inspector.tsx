// Lighting › Program: the inspector for the selected lights, Lightkey-style. Every kind of channel the
// selected lights have gets a control — intensity, colour (mix, extra emitters, colour wheel), position
// (pad + pan/tilt with fine steps + presets), beam (gobo, zoom, focus, iris, frost, prism, shutter /
// strobe…) and any unnamed channels. Each section has ⟲ to release it from the programmer (the light
// goes back to what the cue underneath says). Values go to the engine as `set_fixture_state`
// (extras in `params`, 0..1 of the channel's DMX range) and `release_fixture_params`.

import { useEffect, useState } from "react";
import { send } from "../../shared/store";
import type { Attr, FixtureProfile, FixtureState, Show } from "../../shared/types";
import { SWATCHES, fromHex, toHex } from "./color";

type ProfileOf = (id: number) => FixtureProfile | undefined;

/** Extra emitters next to the RGB mix. */
const EMITTERS: [Attr, string][] = [
  ["white", "White"],
  ["amber", "Amber"],
  ["uv", "UV"],
  ["lime", "Lime"],
  ["color_temp", "Colour temp"],
];
/** Beam / shape / speed channels, in the order Lightkey shows them. */
const BEAM: [Attr, string][] = [
  ["shutter", "Shutter"],
  ["strobe", "Strobe"],
  ["zoom", "Zoom"],
  ["focus", "Focus"],
  ["iris", "Iris"],
  ["frost", "Frost"],
  ["prism", "Prism"],
  ["gobo_rotation", "Gobo rotation"],
  ["speed", "Pan/tilt speed"],
  ["effect", "Effect / macro"],
  ["control", "Control"],
];

export default function Inspector({
  show,
  sel,
  setSel,
  programmer,
  profileOf,
}: {
  show: Show;
  sel: number[];
  setSel: (ids: number[]) => void;
  programmer: { fixtures: Record<string, FixtureState> };
  profileOf: ProfileOf;
}) {
  const st = (id: number): FixtureState | undefined => programmer.fixtures[String(id)];
  const first = sel.map(st).find(Boolean);
  const [dim, setDim] = useState(100);
  const [color, setColor] = useState("#ffffff");
  // The selection the ◀ ▶ buttons step through (set when stepping starts).
  const [stepping, setStepping] = useState<number[] | null>(null);
  useEffect(() => {
    if (first?.intensity != null) setDim(Math.round(first.intensity * 100));
    if (first?.color) setColor(toHex(first.color));
  }, [sel.join(","), first?.intensity, first?.color?.r, first?.color?.g, first?.color?.b]);
  useEffect(() => {
    if (stepping && !(sel.length === 1 && stepping.includes(sel[0]))) setStepping(null);
  }, [sel.join(",")]);

  const set = (state: Partial<FixtureState>, ids = sel) => ids.length && send({ type: "set_fixture_state", fixtures: ids, state });
  const setParam = (key: string, v: number, ids = sel) => set({ params: { [key]: v } }, ids);
  const release = (params: string[], ids = sel) => ids.length && send({ type: "release_fixture_params", fixtures: ids, params });

  if (sel.length === 0)
    return (
      <aside className="lk-inspector empty-state">
        <h3>Inspector</h3>
        <p className="muted">Select lights on the stage plan or in the list (Shift / ⌘-click for several) to set intensity, colour, position and beam.</p>
      </aside>
    );

  const profiles = sel.map(profileOf);
  const has = (a: Attr) => sel.filter((_, i) => profiles[i]?.channels.some((c) => c.attr === a));
  const movers = has("pan");
  const colorCapable = sel.some((_, i) => {
    const p = profiles[i];
    return p && (p.channels.some((c) => ["red", "cyan"].includes(c.attr)) || p.color_wheel.length > 0);
  });
  const wheel = sel.flatMap((_, i) => profiles[i]?.color_wheel ?? []).filter((s, i, a) => a.findIndex((x) => x.name === s.name && x.dmx === s.dmx) === i);
  const gobos = Math.max(0, ...profiles.map((p) => (p?.gobo_slots.length ?? 1) - 1));
  const emitters = EMITTERS.filter(([a]) => has(a).length);
  const beam = BEAM.filter(([a]) => has(a).length);
  // Unnamed / "other" channels: only when every selected light is the same type (channel numbers match).
  const sameProfile = profiles.every((p) => p && p.id === profiles[0]?.id) ? profiles[0] : undefined;
  const others = (sameProfile?.channels ?? []).map((c, i) => ({ c, i })).filter(({ c }) => c.attr === "other");
  const param = (key: string) => first?.params?.[key] ?? null;
  const programmed = sel.filter((id) => st(id)).length;

  const names = sel.map((id) => show.fixtures.find((f) => f.id === id)?.name).filter(Boolean);
  const order = show.fixtures.map((f) => f.id);
  const sorted = [...sel].sort((a, b) => order.indexOf(a) - order.indexOf(b));
  const step = (d: 1 | -1) => {
    const base = stepping ?? sorted;
    if (base.length < 2) return;
    const at = stepping && sel.length === 1 ? base.indexOf(sel[0]) : d === 1 ? -1 : base.length;
    const next = base[(at + d + base.length) % base.length];
    setStepping(base);
    setSel([next]);
  };

  return (
    <aside className="lk-inspector">
      <div className="lk-insp-title">
        <h3 className="grow ellipsis">{sel.length === 1 ? names[0] : `${sel.length} lights`}</h3>
        <button className="icon" title="Release everything for these lights from the programmer" disabled={!programmed} onClick={() => void release(["*"])}>
          ⟲ All
        </button>
      </div>
      {sel.length > 1 && <small className="muted ellipsis block">{names.join(", ")}</small>}
      <div className="lk-seltools seg small">
        <button title="Previous light on its own" onClick={() => step(-1)} disabled={(stepping ?? sel).length < 2}>
          ◀
        </button>
        <button title="Next light on its own (steps through the selection)" onClick={() => step(1)} disabled={(stepping ?? sel).length < 2}>
          ▶
        </button>
        {stepping && (
          <button title="Back to the whole selection" onClick={() => (setSel(stepping), setStepping(null))}>
            All {stepping.length}
          </button>
        )}
        <button title="Every other light (1st, 3rd…)" disabled={sel.length < 2} onClick={() => setSel(sorted.filter((_, i) => i % 2 === 0))}>
          Odd
        </button>
        <button title="Every other light (2nd, 4th…)" disabled={sel.length < 2} onClick={() => setSel(sorted.filter((_, i) => i % 2 === 1))}>
          Even
        </button>
        <button title="Select every other light instead" onClick={() => setSel(order.filter((id) => !sel.includes(id)))}>
          Invert
        </button>
      </div>

      <Section title="Intensity" value={`${dim}%`} onRelease={() => release(["intensity"])}>
        <input
          type="range"
          className="lk-dimmer"
          min={0}
          max={100}
          value={dim}
          onChange={(e) => {
            const v = Number(e.target.value);
            setDim(v);
            void set({ intensity: v / 100 });
          }}
        />
        <div className="seg small fill">
          {[0, 25, 50, 75, 100].map((v) => (
            <button key={v} onClick={() => (setDim(v), void set({ intensity: v / 100 }))}>
              {v === 0 ? "Off" : v === 100 ? "Full" : v}
            </button>
          ))}
        </div>
      </Section>

      {(colorCapable || emitters.length > 0) && (
        <Section
          title="Colour"
          extra={
            colorCapable && (
              <input
                type="color"
                value={color}
                onChange={(e) => {
                  setColor(e.target.value);
                  void set({ color: fromHex(e.target.value) });
                }}
              />
            )
          }
          onRelease={() => release(["color", ...emitters.map(([a]) => a), "color_wheel"])}
        >
          {colorCapable && (
            <div className="lk-swatches">
              {SWATCHES.map(([name, hex]) => (
                <button
                  key={name}
                  className={`swatch ${color.toLowerCase() === hex ? "on" : ""}`}
                  title={name}
                  style={{ background: hex }}
                  onClick={() => {
                    setColor(hex);
                    void set({ color: fromHex(hex) });
                  }}
                />
              ))}
            </div>
          )}
          {emitters.map(([a, label]) => (
            <ParamSlider key={a} label={label} value={param(a)} onChange={(v) => void setParam(a, v, has(a))} onRelease={() => void release([a], has(a))} hint={a === "white" ? "Overrides the automatic white mix" : undefined} />
          ))}
          {wheel.length > 0 && (
            <>
              <small className="muted">Colour wheel</small>
              <div className="lk-wheel">
                {wheel.map((s) => (
                  <button
                    key={`${s.name}-${s.dmx}`}
                    className={param("color_wheel") != null && Math.round((param("color_wheel") ?? 0) * 255) === s.dmx ? "on" : ""}
                    title={`${s.name} (DMX ${s.dmx})`}
                    onClick={() => void setParam("color_wheel", s.dmx / 255, has("color_wheel"))}
                  >
                    <span className="lk-wheel-dot" style={{ background: toHex(s.rgb) }} />
                    {s.name}
                  </button>
                ))}
              </div>
            </>
          )}
        </Section>
      )}

      {movers.length > 0 && (
        <Section title="Position" value={`${movers.length} mover(s)`} onRelease={() => release(["position"], movers)}>
          <XYPad
            pan={st(movers[0])?.pan ?? 0.5}
            tilt={st(movers[0])?.tilt ?? 0.5}
            onChange={(pan, tilt) => void set({ pan, tilt }, movers)}
          />
          <FineSlider label="Pan" range={profileOf(movers[0])?.pan_range || 540} value={st(movers[0])?.pan ?? 0.5} onChange={(pan) => void set({ pan }, movers)} />
          <FineSlider label="Tilt" range={profileOf(movers[0])?.tilt_range || 270} value={st(movers[0])?.tilt ?? 0.5} onChange={(tilt) => void set({ tilt }, movers)} />
          <div className="lk-presets">
            <button title="Middle of pan and tilt" onClick={() => void set({ pan: 0.5, tilt: 0.5 }, movers)}>
              Centre
            </button>
            {show.positions.map((p) => {
              const vals = p.values.filter((v) => movers.includes(v.fixture));
              return (
                <button
                  key={p.name}
                  disabled={vals.length === 0}
                  title={p.aliases.length ? `Also called: ${p.aliases.join(", ")}` : undefined}
                  onClick={() => {
                    for (const v of vals) void send({ type: "set_fixture_state", fixtures: [v.fixture], state: { pan: v.pan, tilt: v.tilt } });
                  }}
                >
                  {p.name}
                </button>
              );
            })}
          </div>
        </Section>
      )}

      {(gobos > 0 || beam.length > 0) && (
        <Section title="Beam" onRelease={() => release(["gobo", ...beam.map(([a]) => a)])}>
          {gobos > 0 && (
            <div className="lk-gobos">
              {Array.from({ length: gobos + 1 }, (_, g) => (
                <button key={g} className={first?.gobo === g ? "on" : ""} onClick={() => void set({ gobo: g })}>
                  {g === 0 ? "Open" : `Gobo ${g}`}
                </button>
              ))}
            </div>
          )}
          {beam.map(([a, label]) => (
            <ParamSlider key={a} label={label} value={param(a)} onChange={(v) => void setParam(a, v, has(a))} onRelease={() => void release([a], has(a))} />
          ))}
        </Section>
      )}

      {others.length > 0 && sameProfile && (
        <Section title="Other channels" onRelease={() => release(others.map(({ i }) => `ch${i}`))}>
          {others.map(({ c, i }) => (
            <ParamSlider key={i} label={c.name || `Channel ${i + 1}`} value={param(`ch${i}`)} onChange={(v) => void setParam(`ch${i}`, v)} onRelease={() => void release([`ch${i}`])} />
          ))}
        </Section>
      )}
    </aside>
  );
}

function Section({ title, value, extra, onRelease, children }: { title: string; value?: string; extra?: React.ReactNode; onRelease: () => void; children: React.ReactNode }) {
  return (
    <div className="lk-insp-section">
      <div className="lk-insp-head">
        <span>{title}</span>
        <span className="row">
          {value && <b>{value}</b>}
          {extra}
          <button className="icon lk-release" title={`Release ${title.toLowerCase()} from the programmer`} onClick={onRelease}>
            ⟲
          </button>
        </span>
      </div>
      {children}
    </div>
  );
}

/** One channel, 0..1 of its DMX range; shows the DMX value. Dimmed while the programmer doesn't set it. */
function ParamSlider({ label, value, onChange, onRelease, hint }: { label: string; value: number | null; onChange: (v: number) => void; onRelease: () => void; hint?: string }) {
  const dmx = value == null ? null : Math.round(value * 255);
  return (
    <div className={`lk-param ${value == null ? "unset" : ""}`} title={hint}>
      <span className="lk-param-label ellipsis">{label}</span>
      <input type="range" min={0} max={255} value={dmx ?? 0} onChange={(e) => onChange(Number(e.target.value) / 255)} />
      <span className="lk-param-val">{dmx ?? "—"}</span>
      <button className="icon lk-release" title="Release" disabled={value == null} onClick={onRelease}>
        ⟲
      </button>
    </div>
  );
}

/** Pan or tilt in degrees from the centre, with −/+ fine steps (0.1°) for exact focusing. */
function FineSlider({ label, range, value, onChange }: { label: string; range: number; value: number; onChange: (v: number) => void }) {
  const deg = (value - 0.5) * range;
  const nudge = (d: number) => onChange(Math.max(0, Math.min(1, value + d / range)));
  return (
    <div className="lk-param">
      <span className="lk-param-label">{label}</span>
      <input type="range" min={0} max={1} step={0.0005} value={value} onChange={(e) => onChange(Number(e.target.value))} />
      <span className="lk-param-val">{deg.toFixed(1)}°</span>
      <span className="lk-fine">
        <button className="icon" title="−0.1° (fine)" onClick={() => nudge(-0.1)}>
          −
        </button>
        <button className="icon" title="+0.1° (fine)" onClick={() => nudge(0.1)}>
          +
        </button>
      </span>
    </div>
  );
}

function XYPad({ pan, tilt, onChange }: { pan: number; tilt: number; onChange: (pan: number, tilt: number) => void }) {
  const [pos, setPos] = useState({ pan, tilt });
  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    if (!dragging) setPos({ pan, tilt });
  }, [pan, tilt, dragging]);
  const fromEvent = (e: React.PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const p = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const t = Math.max(0, Math.min(1, 1 - (e.clientY - r.top) / r.height));
    setPos({ pan: p, tilt: t });
    onChange(p, t);
  };
  return (
    <div
      className="lk-xy"
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        setDragging(true);
        fromEvent(e);
      }}
      onPointerMove={(e) => dragging && fromEvent(e)}
      onPointerUp={() => setDragging(false)}
    >
      <div className="lk-xy-cross" style={{ left: `${pos.pan * 100}%`, top: `${(1 - pos.tilt) * 100}%` }} />
      <span className="lk-xy-label">
        Pan {Math.round(pos.pan * 100)} · Tilt {Math.round(pos.tilt * 100)}
      </span>
    </div>
  );
}
