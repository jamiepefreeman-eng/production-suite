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

const users = (show: Show, id: string) => show.fixtures.filter((f) => f.profile_id === id);

export function ProfileEditor({ show, profile, onClose }: { show: Show; profile: FixtureProfile; onClose: () => void }) {
  const [p, setP] = useState<FixtureProfile>(() => structuredClone(profile));
  const n = users(show, profile.id).length;
  const set = (patch: Partial<FixtureProfile>) => setP({ ...p, ...patch });
  const setCh = (i: number, patch: Partial<FixtureProfile["channels"][number]>) =>
    set({ channels: p.channels.map((c, j) => (j === i ? { ...c, ...patch } : c)) });
  const attrs = new Set(p.channels.map((c) => c.attr));

  const save = async () => {
    if (p.channels.length !== profile.channels.length && n > 0) {
      const ok = await confirmDialog(
        `This changes the footprint from ${profile.channels.length} to ${p.channels.length} channels for ${n} fixture${n === 1 ? "" : "s"}. ` +
          "Fixtures may then overlap (they show red in the patch). Continue?",
      );
      if (!ok) return;
    }
    const moves = attrs.has("pan") || attrs.has("tilt");
    await updateShow((d) => {
      const i = d.profiles.findIndex((x) => x.id === profile.id);
      const next: FixtureProfile = {
        ...p,
        needs_profile: false,
        pan_range: attrs.has("pan") ? p.pan_range || 540 : 0,
        tilt_range: attrs.has("tilt") ? p.tilt_range || 270 : 0,
        kind: p.kind === "generic" && moves ? "moving_spot" : p.kind,
      };
      if (i >= 0) d.profiles[i] = next;
    });
    pushLog("info", `Saved profile ${p.manufacturer} ${p.model} (${p.mode})`);
    onClose();
  };

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal profile-editor" onClick={(e) => e.stopPropagation()}>
        <h3>Edit profile</h3>
        <small className="muted">
          Used by {n} fixture{n === 1 ? "" : "s"}. Copy the channel list from the fixture's manual (DMX chart for this mode). Channel 1 is the
          fixture's start address.
        </small>
        <div className="pe-head">
          <label>
            Manufacturer
            <input value={p.manufacturer} onChange={(e) => set({ manufacturer: e.target.value })} />
          </label>
          <label>
            Model
            <input value={p.model} onChange={(e) => set({ model: e.target.value })} />
          </label>
          <label>
            Mode
            <input value={p.mode} onChange={(e) => set({ mode: e.target.value })} />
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
              <input className="grow" value={c.name} placeholder="Label (optional)" onChange={(e) => setCh(i, { name: e.target.value })} />
              <input
                type="number"
                min={0}
                max={255}
                value={c.default}
                title="Value sent when nothing controls this channel (e.g. 255 for an open shutter)"
                onChange={(e) => setCh(i, { default: Math.max(0, Math.min(255, Number(e.target.value) || 0)) })}
              />
              <button
                className="icon"
                disabled={i === 0}
                title="Move up"
                onClick={() => set({ channels: p.channels.map((x, j) => (j === i - 1 ? p.channels[i] : j === i ? p.channels[i - 1] : x)) })}
              >
                ↑
              </button>
              <button className="icon" disabled={p.channels.length === 1} title="Remove channel" onClick={() => set({ channels: p.channels.filter((_, j) => j !== i) })}>
                ✕
              </button>
            </div>
          ))}
        </div>
        <div className="row">
          <button onClick={() => set({ channels: [...p.channels, { attr: "other", default: 0, name: "" }] })}>+ Channel</button>
          <span className="muted">
            {p.channels.length} channels · default column = value sent when nothing else controls it
          </span>
        </div>
        {attrs.has("color_wheel") && <small className="muted">Colour-wheel slots aren't editable here yet — use Find profile for wheel fixtures.</small>}
        <div className="row end">
          <button onClick={onClose}>Cancel</button>
          <button className="primary" onClick={() => void save()}>
            Save profile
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
