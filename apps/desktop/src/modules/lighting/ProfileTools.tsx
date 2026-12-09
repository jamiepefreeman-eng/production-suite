// Fixing a fixture's profile from the Patch: "Edit profile" (channel editor) and "Find profile"
// (search the library and swap every fixture using a profile over to a library mode).
// Made for imported fixtures that came in as "needs profile", but works on any profile.

import { useEffect, useMemo, useState } from "react";
import { confirmDialog } from "../../shared/bridge";
import { pushLog, updateShow } from "../../shared/store";
import type { Attr, FixtureKind, FixtureProfile, Show } from "../../shared/types";
import { loadLibrary, profileFromLibrary, type Library } from "./library";

const ATTRS: [Attr, string][] = [
  ["dimmer", "Dimmer"],
  ["dimmer_fine", "Dimmer fine"],
  ["red", "Red"],
  ["green", "Green"],
  ["blue", "Blue"],
  ["white", "White"],
  ["amber", "Amber"],
  ["uv", "UV"],
  ["lime", "Lime"],
  ["cyan", "Cyan"],
  ["magenta", "Magenta"],
  ["yellow", "Yellow"],
  ["color_temp", "Colour temperature"],
  ["color_wheel", "Colour wheel"],
  ["pan", "Pan"],
  ["pan_fine", "Pan fine"],
  ["tilt", "Tilt"],
  ["tilt_fine", "Tilt fine"],
  ["speed", "Pan/tilt speed"],
  ["gobo", "Gobo"],
  ["gobo_rotation", "Gobo rotation"],
  ["prism", "Prism"],
  ["focus", "Focus"],
  ["zoom", "Zoom"],
  ["iris", "Iris"],
  ["frost", "Frost"],
  ["shutter", "Shutter"],
  ["strobe", "Strobe"],
  ["effect", "Effect / macro"],
  ["control", "Control / reset"],
  ["other", "Other"],
  ["unused", "Not used"],
];
const KINDS: [FixtureKind, string][] = [
  ["par", "Par / wash light"],
  ["wash", "Wash (flood)"],
  ["puck", "Puck / uplight"],
  ["strip", "Strip / batten"],
  ["moving_spot", "Moving head spot"],
  ["moving_wash", "Moving head wash"],
  ["generic", "Other"],
];

type Ch = FixtureProfile["channels"][number];
const ch = (attr: Attr, name = "", dflt = 0): Ch => ({ attr, name, default: dflt });

/** Starting points for a new fixture (the channel order most fixtures of that kind use — check the manual). */
const TEMPLATES: { label: string; kind: FixtureKind; mode: string; channels: Ch[]; beam?: number }[] = [
  { label: "Dimmer", kind: "par", mode: "1ch", channels: [ch("dimmer")] },
  { label: "RGB", kind: "par", mode: "3ch", channels: [ch("red"), ch("green"), ch("blue")] },
  { label: "RGBW", kind: "par", mode: "4ch", channels: [ch("red"), ch("green"), ch("blue"), ch("white")] },
  { label: "RGBA", kind: "par", mode: "4ch", channels: [ch("red"), ch("green"), ch("blue"), ch("amber")] },
  { label: "Dimmer + RGB + strobe", kind: "par", mode: "5ch", channels: [ch("dimmer"), ch("red"), ch("green"), ch("blue"), ch("strobe")] },
  {
    label: "RGBWA+UV",
    kind: "par",
    mode: "8ch",
    channels: [ch("dimmer"), ch("red"), ch("green"), ch("blue"), ch("white"), ch("amber"), ch("uv"), ch("strobe")],
  },
  {
    label: "Moving head spot",
    kind: "moving_spot",
    mode: "14ch",
    beam: 15,
    channels: [
      ch("pan"), ch("pan_fine"), ch("tilt"), ch("tilt_fine"), ch("speed"), ch("color_wheel"), ch("gobo"), ch("gobo_rotation"),
      ch("prism"), ch("focus"), ch("dimmer"), ch("shutter", "", 255), ch("effect"), ch("control"),
    ],
  },
  {
    label: "Moving head wash",
    kind: "moving_wash",
    mode: "13ch",
    beam: 25,
    channels: [
      ch("pan"), ch("pan_fine"), ch("tilt"), ch("tilt_fine"), ch("speed"), ch("dimmer"), ch("shutter", "", 255), ch("red"), ch("green"),
      ch("blue"), ch("white"), ch("zoom"), ch("control"),
    ],
  },
];

const users = (show: Show, id: string) => show.fixtures.filter((f) => f.profile_id === id);
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "x";
const hex = (c: { r: number; g: number; b: number }) => "#" + [c.r, c.g, c.b].map((v) => Math.round(v * 255).toString(16).padStart(2, "0")).join("");
const rgb = (h: string) => ({ r: parseInt(h.slice(1, 3), 16) / 255, g: parseInt(h.slice(3, 5), 16) / 255, b: parseInt(h.slice(5, 7), 16) / 255 });

function blank(): FixtureProfile {
  return {
    id: "",
    manufacturer: "",
    model: "",
    mode: "",
    kind: "par",
    channels: [],
    gobo_slots: [],
    color_wheel: [],
    pan_range: 0,
    tilt_range: 0,
    beam_angle: 25,
    needs_verification: true,
    needs_profile: false,
  };
}

/** Free id for a hand-made profile. */
function newId(show: Show, p: FixtureProfile) {
  const base = `custom-${slug(p.manufacturer)}-${slug(p.model)}-${slug(p.mode || `${p.channels.length}ch`)}`;
  let id = base;
  for (let n = 2; show.profiles.some((x) => x.id === id); n++) id = `${base}-${n}`;
  return id;
}

/** Edit an existing profile (`profile`), or build a new fixture type (no `profile`): channels, colour wheel,
 *  gobos, movement range. A new one can be patched straight away (`onPatch`). */
export function ProfileEditor({
  show,
  profile,
  onClose,
  onPatch,
}: {
  show: Show;
  profile?: FixtureProfile | null;
  onClose: () => void;
  onPatch?: (p: FixtureProfile, count: number) => void;
}) {
  const isNew = !profile;
  const [p, setP] = useState<FixtureProfile>(() => (profile ? structuredClone(profile) : blank()));
  const [count, setCount] = useState(1);
  const [patchNow, setPatchNow] = useState(true);
  const n = profile ? users(show, profile.id).length : 0;
  const set = (patch: Partial<FixtureProfile>) => setP((x) => ({ ...x, ...patch }));
  const setCh = (i: number, patch: Partial<Ch>) => set({ channels: p.channels.map((c, j) => (j === i ? { ...c, ...patch } : c)) });
  const moveCh = (i: number, d: -1 | 1) => {
    const j = i + d;
    if (j < 0 || j >= p.channels.length) return;
    const cs = [...p.channels];
    [cs[i], cs[j]] = [cs[j], cs[i]];
    set({ channels: cs });
  };
  const attrs = new Set(p.channels.map((c) => c.attr));
  const moves = attrs.has("pan") || attrs.has("tilt");
  const lights = ["dimmer", "red", "green", "blue", "white", "cyan", "color_wheel"].some((a) => attrs.has(a as Attr));
  const problems = [
    !p.model.trim() && "Give it a model name",
    p.channels.length === 0 && "Add at least one channel",
    p.channels.length > 0 && !lights && "No dimmer or colour channel — it won't light up from the inspector",
    attrs.has("pan_fine") && !attrs.has("pan") && "Pan fine without Pan",
    attrs.has("tilt_fine") && !attrs.has("tilt") && "Tilt fine without Tilt",
  ].filter(Boolean) as string[];
  const blocking = !p.model.trim() || p.channels.length === 0;

  const finished = (x: FixtureProfile): FixtureProfile => ({
    ...x,
    manufacturer: x.manufacturer.trim() || "Custom",
    model: x.model.trim(),
    // "14ch" from a template follows the real channel count; a mode the user named stays.
    mode: !x.mode.trim() || /^\d+\s*ch$/i.test(x.mode.trim()) ? `${x.channels.length}ch` : x.mode.trim(),
    needs_profile: false,
    pan_range: attrs.has("pan") ? x.pan_range || 540 : 0,
    tilt_range: attrs.has("tilt") ? x.tilt_range || 270 : 0,
    kind: x.kind === "generic" && moves ? "moving_spot" : x.kind,
    gobo_slots: attrs.has("gobo") ? (x.gobo_slots.length ? x.gobo_slots : [0]) : [],
    color_wheel: attrs.has("color_wheel") ? x.color_wheel : [],
  });

  const saveNew = async (asMode: boolean) => {
    const next = finished({ ...p, id: "" });
    next.id = newId(show, next);
    await updateShow((d) => void d.profiles.push(next));
    pushLog("info", `${asMode ? "Saved new mode" : "Built"} ${next.manufacturer} ${next.model} (${next.mode}, ${next.channels.length} ch)`);
    if (!asMode && patchNow && onPatch) onPatch(next, count);
    onClose();
  };
  const save = async () => {
    if (isNew) return saveNew(false);
    if (p.channels.length !== profile!.channels.length && n > 0) {
      const ok = await confirmDialog(
        `This changes the footprint from ${profile!.channels.length} to ${p.channels.length} channels for ${n} fixture${n === 1 ? "" : "s"}. ` +
          "Fixtures may then overlap (they show red in the patch). Continue?",
      );
      if (!ok) return;
    }
    await updateShow((d) => {
      const i = d.profiles.findIndex((x) => x.id === profile!.id);
      if (i >= 0) d.profiles[i] = finished(p);
    });
    pushLog("info", `Saved ${p.manufacturer} ${p.model} (${p.mode})`);
    onClose();
  };

  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="modal profile-editor" onMouseDown={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">{isNew ? "Build a fixture" : "Edit fixture type"}</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <small className="muted">
          {isNew
            ? "For a light that isn't in the library. Copy the DMX chart for the mode it's set to from its manual — channel 1 is its start address."
            : `Used by ${n} fixture${n === 1 ? "" : "s"}. Copy the channel list from the fixture's manual (DMX chart for this mode).`}
        </small>
        {isNew && (
          <div className="pe-templates">
            <small className="muted">Start from</small>
            {TEMPLATES.map((t) => (
              <button
                key={t.label}
                onClick={() => set({ kind: t.kind, mode: p.mode || t.mode, channels: structuredClone(t.channels), beam_angle: t.beam ?? p.beam_angle })}
              >
                {t.label}
              </button>
            ))}
            <select
              value=""
              onChange={(e) => {
                const src = show.profiles.find((x) => x.id === e.target.value);
                if (src) setP({ ...structuredClone(src), id: "", mode: `${src.mode} (copy)`, needs_profile: false });
              }}
            >
              <option value="">Copy a fixture in this show…</option>
              {show.profiles.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.manufacturer} {x.model} · {x.mode}
                </option>
              ))}
            </select>
          </div>
        )}
        <div className="pe-head">
          <label>
            Manufacturer
            <input value={p.manufacturer} placeholder="e.g. Chauvet" onChange={(e) => set({ manufacturer: e.target.value })} />
          </label>
          <label>
            Model
            <input value={p.model} placeholder="e.g. SlimPAR 56" onChange={(e) => set({ model: e.target.value })} />
          </label>
          <label>
            Mode
            <input value={p.mode} placeholder={`${p.channels.length}ch`} onChange={(e) => set({ mode: e.target.value })} />
          </label>
          <label>
            Type
            <select value={p.kind} onChange={(e) => set({ kind: e.target.value as FixtureKind })}>
              {KINDS.map(([v, l]) => (
                <option key={v} value={v}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label>
            Beam °
            <input type="number" min={1} max={90} value={p.beam_angle} onChange={(e) => set({ beam_angle: Number(e.target.value) || 25 })} />
          </label>
          {attrs.has("pan") && (
            <label>
              Pan range °
              <input type="number" min={0} max={720} value={p.pan_range || 540} onChange={(e) => set({ pan_range: Number(e.target.value) || 540 })} />
            </label>
          )}
          {attrs.has("tilt") && (
            <label>
              Tilt range °
              <input type="number" min={0} max={360} value={p.tilt_range || 270} onChange={(e) => set({ tilt_range: Number(e.target.value) || 270 })} />
            </label>
          )}
        </div>
        <div className="pe-channels">
          {p.channels.map((c, i) => (
            <div key={i} className="pe-ch">
              <b>{i + 1}</b>
              <select value={c.attr} onChange={(e) => setCh(i, { attr: e.target.value as Attr })}>
                {ATTRS.map(([v, l]) => (
                  <option key={v} value={v}>
                    {l}
                  </option>
                ))}
              </select>
              <input className="grow" value={c.name ?? ""} placeholder="Label (optional)" onChange={(e) => setCh(i, { name: e.target.value })} />
              <input
                type="number"
                min={0}
                max={255}
                value={c.default}
                title="Value sent when nothing controls this channel (e.g. 255 for an open shutter)"
                onChange={(e) => setCh(i, { default: Math.max(0, Math.min(255, Number(e.target.value) || 0)) })}
              />
              <button className="icon" disabled={i === 0} title="Move up" onClick={() => moveCh(i, -1)}>
                ↑
              </button>
              <button className="icon" disabled={i === p.channels.length - 1} title="Move down" onClick={() => moveCh(i, 1)}>
                ↓
              </button>
              <button className="icon" title="Insert a channel below" onClick={() => set({ channels: [...p.channels.slice(0, i + 1), ch("other"), ...p.channels.slice(i + 1)] })}>
                ＋
              </button>
              <button className="icon" title="Remove channel" onClick={() => set({ channels: p.channels.filter((_, j) => j !== i) })}>
                ✕
              </button>
            </div>
          ))}
          {p.channels.length === 0 && <p className="muted">No channels yet — pick a starting point above or add them one by one.</p>}
        </div>
        <div className="row">
          <button onClick={() => set({ channels: [...p.channels, ch("other")] })}>+ Channel</button>
          <span className="muted">{p.channels.length} channels · the number box = value sent when nothing else controls it</span>
        </div>

        {attrs.has("color_wheel") && (
          <div className="pe-slots">
            <b>Colour wheel</b>
            <small className="muted">Each colour and the DMX value that selects it (from the manual). The inspector shows these as buttons.</small>
            {p.color_wheel.map((s, i) => (
              <div key={i} className="pe-slot">
                <input type="color" value={hex(s.rgb)} onChange={(e) => set({ color_wheel: p.color_wheel.map((x, j) => (j === i ? { ...x, rgb: rgb(e.target.value) } : x)) })} />
                <input className="grow" value={s.name} placeholder="Name" onChange={(e) => set({ color_wheel: p.color_wheel.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)) })} />
                <label className="inline muted">
                  DMX
                  <input type="number" min={0} max={255} value={s.dmx} onChange={(e) => set({ color_wheel: p.color_wheel.map((x, j) => (j === i ? { ...x, dmx: Math.max(0, Math.min(255, Number(e.target.value) || 0)) } : x)) })} />
                </label>
                <button className="icon" title="Remove" onClick={() => set({ color_wheel: p.color_wheel.filter((_, j) => j !== i) })}>
                  ✕
                </button>
              </div>
            ))}
            <button
              onClick={() => {
                const last = p.color_wheel[p.color_wheel.length - 1];
                set({ color_wheel: [...p.color_wheel, { name: p.color_wheel.length ? "" : "White", dmx: last ? Math.min(255, last.dmx + 10) : 0, rgb: { r: 1, g: 1, b: 1 } }] });
              }}
            >
              + Colour
            </button>
          </div>
        )}
        {attrs.has("gobo") && (
          <div className="pe-slots">
            <b>Gobos</b>
            <small className="muted">The DMX value for each gobo (the first is "open", no gobo).</small>
            <div className="row wrap">
              {(p.gobo_slots.length ? p.gobo_slots : [0]).map((v, i, all) => (
                <label key={i} className="inline pe-gobo">
                  {i === 0 ? "Open" : `Gobo ${i}`}
                  <input
                    type="number"
                    min={0}
                    max={255}
                    value={v}
                    onChange={(e) => set({ gobo_slots: all.map((x, j) => (j === i ? Math.max(0, Math.min(255, Number(e.target.value) || 0)) : x)) })}
                  />
                  {i > 0 && (
                    <button className="icon" title="Remove" onClick={() => set({ gobo_slots: all.filter((_, j) => j !== i) })}>
                      ✕
                    </button>
                  )}
                </label>
              ))}
              <button
                onClick={() => {
                  const all = p.gobo_slots.length ? p.gobo_slots : [0];
                  set({ gobo_slots: [...all, Math.min(255, (all[all.length - 1] ?? 0) + 10)] });
                }}
              >
                + Gobo
              </button>
            </div>
          </div>
        )}

        <label className="inline">
          <input type="checkbox" checked={p.needs_verification} onChange={(e) => set({ needs_verification: e.target.checked })} />
          Still to check against the manual / the real light
        </label>
        {problems.length > 0 && (
          <div className="warn">
            {problems.map((x) => (
              <div key={x}>⚠ {x}</div>
            ))}
          </div>
        )}
        <div className="row end wrap">
          {isNew && onPatch && (
            <label className="inline grow">
              <input type="checkbox" checked={patchNow} onChange={(e) => setPatchNow(e.target.checked)} />
              Patch
              <input type="number" min={1} max={64} value={count} disabled={!patchNow} onChange={(e) => setCount(Math.max(1, Math.min(64, Number(e.target.value) || 1)))} />
              at the next free address
            </label>
          )}
          {!isNew && (
            <button disabled={blocking} onClick={() => void saveNew(true)} title="Keep this one and save the edits as another mode of the same fixture">
              Save as new mode
            </button>
          )}
          <button onClick={onClose}>Cancel</button>
          <button className="primary" disabled={blocking} onClick={() => void save()}>
            {isNew ? (patchNow && onPatch ? "Build & patch" : "Build fixture") : "Save"}
          </button>
        </div>
      </div>
    </div>
  );
}

export function FindProfile({ show, profile, onClose }: { show: Show; profile: FixtureProfile; onClose: () => void }) {
  const [lib, setLib] = useState<Library | null>(null);
  const [q, setQ] = useState(`${profile.manufacturer === "Unknown" ? "" : profile.manufacturer} ${profile.model}`.trim());
  const [open, setOpen] = useState<string | null>(null);
  const n = users(show, profile.id).length;
  const fp = profile.channels.length;
  useEffect(() => {
    void loadLibrary().then(setLib);
  }, []);

  const results = useMemo(() => {
    if (!lib) return [];
    const words = q
      .toLowerCase()
      .replace(/\b(adj)\b/g, "american dj")
      .split(/\s+/)
      .filter(Boolean);
    const out: { man: string; i: number; score: number }[] = [];
    for (const [man, list] of Object.entries(lib.manufacturers))
      list.forEach((f, i) => {
        const hay = `${man} ${f.model} ${f.type}`.toLowerCase();
        const hits = words.filter((w) => hay.includes(w)).length;
        if (hits && hits >= Math.min(words.length, Math.max(1, words.length - 1)))
          out.push({ man, i, score: hits + (f.modes.some((m) => m.ch.length === fp) ? 0.5 : 0) });
      });
    return out.sort((a, b) => b.score - a.score).slice(0, 60);
  }, [lib, q, fp]);

  const use = async (next: FixtureProfile) => {
    if (next.channels.length !== fp && n > 0) {
      const ok = await confirmDialog(
        `${next.model} (${next.mode}) has ${next.channels.length} channels, the fixtures were patched with ${fp}. ` +
          "Their start addresses stay the same, so they may overlap others. Use it anyway?",
      );
      if (!ok) return;
    }
    await updateShow((d) => {
      if (!d.profiles.some((x) => x.id === next.id)) d.profiles.push(next);
      for (const f of d.fixtures) if (f.profile_id === profile.id) f.profile_id = next.id;
      if (profile.needs_profile) d.profiles = d.profiles.filter((x) => x.id !== profile.id);
    });
    pushLog("info", `${n} fixture${n === 1 ? "" : "s"} now use ${next.manufacturer} ${next.model} (${next.mode})`);
    onClose();
  };

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal find-profile" onClick={(e) => e.stopPropagation()}>
        <h3>Find profile</h3>
        <small className="muted">
          For the {n} fixture{n === 1 ? "" : "s"} using “{profile.manufacturer} {profile.model} · {profile.mode}” ({fp} channels). Modes with {fp}{" "}
          channels are highlighted.
        </small>
        <input autoFocus className="pv-search" value={q} placeholder="Search the library…" onChange={(e) => setQ(e.target.value)} />
        <div className="fp-results">
          {!lib && <div className="muted">Loading fixture library…</div>}
          {lib && results.length === 0 && <div className="muted">Nothing found — try fewer words, or use Edit profile to enter the channels.</div>}
          {lib &&
            results.map(({ man, i }) => {
              const f = lib.manufacturers[man][i];
              const key = `${man}|${i}`;
              const fits = f.modes.some((m) => m.ch.length === fp);
              return (
                <div key={key} className="fp-fixture">
                  <div className="pv-model-head" onClick={() => setOpen(open === key ? null : key)}>
                    <span className="grow ellipsis">
                      <small className="muted">{man} · </small>
                      {f.model}
                    </span>
                    {fits && <small className="fp-fits">{fp} ch mode</small>}
                    <small className="muted">
                      {f.modes.length} mode{f.modes.length === 1 ? "" : "s"}
                    </small>
                  </div>
                  {(open === key || results.length <= 3) &&
                    f.modes.map((m, j) => (
                      <div key={j} className={`pv-mode ${m.ch.length === fp ? "fits" : ""}`}>
                        <span className="grow ellipsis">{m.name}</span>
                        <small className="muted">{m.ch.length} ch</small>
                        <button onClick={() => void use(profileFromLibrary(man, f, m))}>Use</button>
                      </div>
                    ))}
                </div>
              );
            })}
        </div>
        <div className="row end">
          <button onClick={onClose}>Cancel</button>
        </div>
      </div>
    </div>
  );
}
