// Lighting › Match background ⚙: which lights follow the background, and how fast they fade.
// Each group has a role (house lights, front wash and spots stay out by default); a group can be
// switched on/off here, and single lights can be overridden. Mirrors suite_core lighting::matching.

import { useState } from "react";
import { updateShow } from "../../shared/store";
import type { Group, GroupRole, Show } from "../../shared/types";

export const ROLES: [GroupRole, string][] = [
  ["stage", "Stage"],
  ["back_wall", "Back wall"],
  ["side", "Side"],
  ["house", "House lights"],
  ["front_wash", "Front wash"],
  ["spot", "Followspot / spot"],
  ["effects", "Effects"],
];

/** Same rules as GroupRole::guess in Rust. */
export function guessRole(name: string): GroupRole {
  const n = name.toLowerCase();
  const has = (w: string[]) => w.some((x) => n.includes(x));
  if (has(["house", "audience", "room", "congregation"])) return "house";
  if (has(["front", "face", "key light", "keylight", "podium", "pulpit"])) return "front_wash";
  if (has(["follow", "spot", "special"])) return "spot";
  if (has(["back wall", "backwall", "curtain", "cyc", "backdrop", "upstage"])) return "back_wall";
  if (has(["side"])) return "side";
  if (has(["mover", "moving", "effect", "strobe", "laser", "beam"])) return "effects";
  return "stage";
}

export const roleOf = (g: Group): GroupRole => g.role ?? guessRole(g.name);
const roleFollows = (r: GroupRole) => r !== "house" && r !== "front_wash" && r !== "spot";
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

export function groupFollows(show: Show, name: string): boolean {
  const c = show.match_background.groups.find((g) => same(g.group, name));
  if (c) return c.follow;
  const g = show.groups.find((x) => same(x.name, name));
  return !g || roleFollows(roleOf(g));
}

export function fixtureFollows(show: Show, id: number): boolean {
  const c = show.match_background.fixtures.find((f) => f.fixture === id);
  if (c) return c.follow;
  return show.groups.filter((g) => g.fixtures.includes(id)).every((g) => groupFollows(show, g.name));
}

export default function MatchSettingsPanel({ show, onClose }: { show: Show; onClose: () => void }) {
  const [open, setOpen] = useState<string | null>(null);
  const ms = show.match_background;
  const [fade, setFade] = useState(String(ms.fade_ms / 1000));
  const count = show.fixtures.filter((f) => fixtureFollows(show, f.id)).length;

  const setGroupFollow = (name: string, follow: boolean) =>
    updateShow((d) => {
      const g = d.groups.find((x) => same(x.name, name));
      const byRole = !g || roleFollows(roleOf(g));
      d.match_background.groups = d.match_background.groups.filter((x) => !same(x.group, name));
      // Only store a choice that differs from the role's default.
      if (follow !== byRole) d.match_background.groups.push({ group: name, follow });
      // Ticking a group resets its lights' own choices.
      const ids = g?.fixtures ?? [];
      d.match_background.fixtures = d.match_background.fixtures.filter((f) => !ids.includes(f.fixture));
    });
  const setRole = (name: string, role: GroupRole) =>
    updateShow((d) => {
      const g = d.groups.find((x) => x.name === name);
      if (g) g.role = role;
      d.match_background.groups = d.match_background.groups.filter((x) => !same(x.group, name));
    });
  const setFixtureFollow = (id: number, follow: boolean) =>
    updateShow((d) => {
      d.match_background.fixtures = d.match_background.fixtures.filter((f) => f.fixture !== id);
      const tmp: Show = { ...d, match_background: { ...d.match_background } };
      if (fixtureFollows(tmp, id) !== follow) d.match_background.fixtures.push({ fixture: id, follow });
    });
  const commitFade = () => {
    const s = Number(fade);
    if (!Number.isFinite(s) || s < 0 || s > 60) return setFade(String(ms.fade_ms / 1000));
    void updateShow((d) => void (d.match_background.fade_ms = Math.round(s * 1000)));
  };

  const grouped = new Set(show.groups.flatMap((g) => g.fixtures));
  const loose = show.fixtures.filter((f) => !grouped.has(f.id));
  const fixtureRow = (id: number) => {
    const f = show.fixtures.find((x) => x.id === id);
    if (!f) return null;
    const own = ms.fixtures.find((x) => x.fixture === id);
    return (
      <label key={id} className="match-fx">
        <input type="checkbox" checked={fixtureFollows(show, id)} onChange={(e) => void setFixtureFollow(id, e.target.checked)} />
        {f.name}
        {own && <small className="muted"> · own choice</small>}
      </label>
    );
  };

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal match-settings" onClick={(e) => e.stopPropagation()}>
        <h3>Match background</h3>
        <small className="muted">
          Ticked lights take their colour from the background on screen. House lights, front wash and spots stay out unless you tick them —
          they light people. {count} of {show.fixtures.length} lights follow.
        </small>
        <div className="row">
          <span>Fade when the background changes</span>
          <input
            type="number"
            min={0}
            max={60}
            step={0.5}
            value={fade}
            onChange={(e) => setFade(e.target.value)}
            onBlur={commitFade}
            onKeyDown={(e) => e.key === "Enter" && commitFade()}
            style={{ width: 64 }}
          />
          <span className="muted">seconds</span>
        </div>
        <div className="match-groups">
          {show.groups.map((g) => {
            const r = roleOf(g);
            const on = groupFollows(show, g.name);
            const mixed = g.fixtures.some((id) => fixtureFollows(show, id) !== on);
            return (
              <div key={g.name} className="match-group">
                <div className="row">
                  <label className="grow">
                    <input type="checkbox" checked={on} onChange={(e) => void setGroupFollow(g.name, e.target.checked)} /> <b>{g.name}</b>{" "}
                    <small className="muted">
                      {g.fixtures.length} lights{mixed ? " · some changed" : ""}
                    </small>
                  </label>
                  <select value={r} onChange={(e) => void setRole(g.name, e.target.value as GroupRole)} title="What this group is for">
                    {ROLES.map(([v, l]) => (
                      <option key={v} value={v}>
                        {l}
                        {g.role == null && v === r ? " (guessed)" : ""}
                      </option>
                    ))}
                  </select>
                  <button className="icon" onClick={() => setOpen(open === g.name ? null : g.name)} title="Choose single lights">
                    {open === g.name ? "▾" : "▸"}
                  </button>
                </div>
                {open === g.name && <div className="match-fxs">{g.fixtures.map(fixtureRow)}</div>}
              </div>
            );
          })}
          {loose.length > 0 && (
            <div className="match-group">
              <div className="row">
                <b className="grow">Not in a group</b>
                <button className="icon" onClick={() => setOpen(open === "" ? null : "")}>
                  {open === "" ? "▾" : "▸"}
                </button>
              </div>
              {open === "" && <div className="match-fxs">{loose.map((f) => fixtureRow(f.id))}</div>}
            </div>
          )}
          {show.groups.length === 0 && <div className="muted">No groups yet — every light follows.</div>}
        </div>
        <small className="muted">A light in two groups follows only if both groups do (unless you tick the light itself).</small>
        <div className="row end">
          <button onClick={onClose}>Done</button>
        </div>
      </div>
    </div>
  );
}
