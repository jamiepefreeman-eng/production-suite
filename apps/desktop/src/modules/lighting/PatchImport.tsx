// Patch › Import…: a Lightkey (or any spreadsheet) patch export → preview → replace or merge.
// Parsing + matching happen in suite_core::lighting::patch_import (via the `patch_import_preview`
// command); this file shows the preview and writes the chosen result into the show.

import { useMemo, useState } from "react";
import { api, confirmDialog, pickPatchFile } from "../../shared/bridge";
import { pushLog, updateShow } from "../../shared/store";
import type { Fixture, FixtureKind, FixtureProfile, ImportPreview, PreviewRow, Show } from "../../shared/types";
import { defaultPlacement, libraryCandidates, profileForKey, slug } from "./library";

type GroupMode = "type" | "column" | "none";

/** Placeholder profile for a fixture nothing matched: generic channels of the file's footprint. */
export function placeholderProfile(manufacturer: string, model: string, mode: string, channels: number): FixtureProfile {
  const n = Math.max(1, channels);
  return {
    id: `needs-profile-${slug(`${manufacturer} ${model} ${mode}`) || "fixture"}-${n}ch`,
    manufacturer: manufacturer || "Unknown",
    model: model || "Fixture",
    mode: mode || "unknown mode",
    kind: "generic",
    channels: Array.from({ length: n }, (_, i) => ({ attr: "other" as const, default: 0, name: `Channel ${i + 1}` })),
    gobo_slots: [],
    color_wheel: [],
    pan_range: 0,
    tilt_range: 0,
    beam_angle: 25,
    needs_verification: false,
    needs_profile: true,
  };
}

/** Remove fixtures everywhere they're used (groups, cues, positions). */
function dropFixtures(d: Show, ids: Set<number>) {
  d.fixtures = d.fixtures.filter((f) => !ids.has(f.id));
  for (const g of d.groups) g.fixtures = g.fixtures.filter((x) => !ids.has(x));
  for (const c of d.cues) for (const id of ids) delete c.look.fixtures[String(id)];
  for (const p of d.positions) p.values = p.values.filter((v) => !ids.has(v.fixture));
  d.match_background.fixtures = d.match_background.fixtures.filter((f) => !ids.has(f.fixture));
}

/** Spread each fixture type across the stage on its own line, at the usual height for its kind. */
function layOut(list: { kind: FixtureKind; type: string }[]): Pick<Fixture, "position" | "rotation">[] {
  const types = [...new Set(list.map((x) => x.type))];
  const byZ = new Map<string, number>(); // how many types already sit at a kind's depth
  const lineOf = new Map<string, number>();
  for (const t of types) {
    const kind = list.find((x) => x.type === t)!.kind;
    const z = defaultPlacement(kind, 0).position[2];
    const k = String(z);
    lineOf.set(t, byZ.get(k) ?? 0);
    byZ.set(k, (byZ.get(k) ?? 0) + 1);
  }
  const seen = new Map<string, number>();
  return list.map(({ kind, type }) => {
    const all = list.filter((x) => x.type === type).length;
    const i = seen.get(type) ?? 0;
    seen.set(type, i + 1);
    const base = defaultPlacement(kind, 0);
    const width = Math.min(12, Math.max(0, (all - 1) * 1.2));
    const x = all === 1 ? 0 : -width / 2 + (width * i) / (all - 1);
    const line = lineOf.get(type) ?? 0;
    const z = base.position[2] + (base.position[2] >= 0 ? -1 : 1) * line;
    return { position: [Math.round(x * 100) / 100, base.position[1], z], rotation: base.rotation };
  });
}

/** Place fixtures from the file's own stage plan (Lightkey "Position X / Y"): fitted into 12 m × 8 m,
 *  centred; a bigger Y is taken as further downstage (towards the audience). VERIFY against a real Lightkey plan.
 *  Height and aim come from the fixture kind. */
function fromPlan(list: { kind: FixtureKind; x: number; y: number }[]): Pick<Fixture, "position" | "rotation">[] {
  const xs = list.map((p) => p.x);
  const ys = list.map((p) => p.y);
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const s = Math.min(12 / Math.max(1e-6, x1 - x0), 8 / Math.max(1e-6, y1 - y0), 0.1);
  const r = (v: number) => Math.round(v * 100) / 100;
  return list.map(({ kind, x, y }) => {
    const base = defaultPlacement(kind, 0);
    return { position: [r((x - (x0 + x1) / 2) * s), base.position[1], r((y - (y0 + y1) / 2) * s)], rotation: base.rotation };
  });
}

export default function PatchImport({ show, onClose }: { show: Show; onClose: () => void }) {
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [pv, setPv] = useState<ImportPreview | null>(null);
  const [replace, setReplace] = useState(show.fixtures.length === 0);
  const [groupMode, setGroupMode] = useState<GroupMode>("type");
  const [layout, setLayout] = useState(true);
  /** Fuzzy matches the operator turned down (row index) → imported as "needs profile". */
  const [rejected, setRejected] = useState<Set<number>>(new Set());

  const choose = async () => {
    setError(null);
    const path = await pickPatchFile();
    if (!path) return;
    setBusy("Reading the file and matching fixtures…");
    try {
      const lib = await libraryCandidates();
      const res = await api.patchImportPreview(path, lib);
      setFile(path.split(/[\\/]/).pop() ?? path);
      setPv(res);
      setRejected(new Set());
      setGroupMode(res.rows.some((r) => r.row.group.trim()) ? "column" : "type");
    } catch (e) {
      setError(String(e));
      setPv(null);
    } finally {
      setBusy(null);
    }
  };

  const status = (r: PreviewRow, i: number) => (r.matched.kind === "fuzzy" && rejected.has(i) ? "needs_profile" : r.matched.kind);
  const counts = useMemo(() => {
    const c = { exact: 0, fuzzy: 0, needs_profile: 0 };
    pv?.rows.forEach((r, i) => c[status(r, i)]++);
    return c;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pv, rejected]);
  /** The file has its own stage plan (positions on every fixture, not all the same). */
  const usePlan = !!pv && pv.rows.every((r) => r.row.x != null && r.row.y != null) && new Set(pv.rows.map((r) => `${r.row.x},${r.row.y}`)).size > 1;
  const overlapsOf = (r: PreviewRow) => [...r.overlaps_file, ...(replace ? [] : r.overlaps_patch)];
  const problems = pv ? pv.rows.filter((r) => overlapsOf(r).length || r.past_end).length : 0;

  const commit = async () => {
    if (!pv) return;
    if (replace && show.fixtures.length) {
      const ok = await confirmDialog(
        `Replace the patch? The ${show.fixtures.length} fixtures in it are removed — cues, groups and positions that used them lose those lights.`,
      );
      if (!ok) return;
    }
    setBusy("Importing…");
    try {
      // Resolve every row's profile first (library profiles are built from the bundled library).
      const profiles: FixtureProfile[] = [];
      for (const [i, r] of pv.rows.entries()) {
        const m = r.matched;
        let p: FixtureProfile | null = null;
        if (status(r, i) !== "needs_profile" && m.key) {
          p = m.source === "show" ? (show.profiles.find((x) => x.id === m.key) ?? null) : await profileForKey(m.key);
        }
        profiles.push(p ?? placeholderProfile(r.row.manufacturer, r.row.model, r.row.mode, m.footprint));
      }
      const groupNames = (r: PreviewRow, p: FixtureProfile) =>
        groupMode === "type"
          ? [p.model]
          : groupMode === "column"
            ? r.row.group
                .split(/[,;|]/)
                .map((g) => g.trim())
                .filter(Boolean)
            : [];
      const places = !layout
        ? null
        : usePlan
          ? fromPlan(profiles.map((p, i) => ({ kind: p.kind, x: pv.rows[i].row.x ?? 0, y: pv.rows[i].row.y ?? 0 })))
          : layOut(profiles.map((p) => ({ kind: p.kind, type: `${p.manufacturer} ${p.model}` })));

      await updateShow((d) => {
        if (replace) dropFixtures(d, new Set(d.fixtures.map((f) => f.id)));
        let id = Math.max(0, ...d.fixtures.map((f) => f.id));
        const perModel = new Map<string, number>();
        pv.rows.forEach((r, i) => {
          const p = profiles[i];
          if (!d.profiles.some((x) => x.id === p.id)) d.profiles.push(p);
          const n = (perModel.get(p.model) ?? d.fixtures.filter((f) => d.profiles.find((x) => x.id === f.profile_id)?.model === p.model).length) + 1;
          perModel.set(p.model, n);
          const place = places?.[i] ?? defaultPlacement(p.kind, n - 1);
          const f: Fixture = {
            id: ++id,
            name: r.row.name.trim() || `${p.model} ${n}`,
            profile_id: p.id,
            universe: r.universe,
            address: r.address,
            position: place.position,
            rotation: place.rotation,
          };
          d.fixtures.push(f);
          for (const g of groupNames(r, p)) {
            let grp = d.groups.find((x) => x.name.toLowerCase() === g.toLowerCase());
            if (!grp) d.groups.push((grp = { name: g, role: null, aliases: [], fixtures: [] }));
            if (!grp.fixtures.includes(f.id)) grp.fixtures.push(f.id);
          }
        });
        // Drop placeholders nobody uses any more (from an earlier import).
        d.profiles = d.profiles.filter((p) => !p.needs_profile || d.fixtures.some((f) => f.profile_id === p.id));
      });
      pushLog(
        counts.needs_profile ? "warn" : "info",
        `Imported ${pv.rows.length} fixtures from ${file}` + (counts.needs_profile ? ` — ${counts.needs_profile} need a profile (orange in the patch)` : ""),
      );
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const icon = { exact: "✓", fuzzy: "≈", needs_profile: "⚠" } as const;
  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal patch-import" onClick={(e) => e.stopPropagation()}>
        <h3>Import patch</h3>
        {!pv && (
          <p className="muted">
            Choose a patch export: Lightkey's patch exported as CSV, or any spreadsheet saved as CSV / tab-separated text, with a heading row
            like <i>Name, Manufacturer, Model, Mode, Universe, Address, Channels, Group</i>. Addresses can be written 1.001 or 1/1. Nothing
            changes until you press Import.
          </p>
        )}
        <div className="row">
          <button onClick={() => void choose()} disabled={!!busy}>
            {pv ? "Choose another file…" : "Choose file…"}
          </button>
          {file && <b className="ellipsis">{file}</b>}
          {busy && <span className="muted">{busy}</span>}
        </div>
        {error && <div className="warn">{error}</div>}
        {pv && (
          <>
            <div className="row wrap pi-summary">
              <span className="pi-ok">✓ {counts.exact} matched</span>
              <span className="pi-fuzzy">≈ {counts.fuzzy} to check</span>
              <span className="pi-needs">⚠ {counts.needs_profile} need a profile</span>
              {problems > 0 && <span className="pi-bad">✕ {problems} address problems</span>}
              <span className="grow" />
              <small className="muted">
                {pv.parsed.delimiter}-separated · headings on line {pv.parsed.header_line} ·{" "}
                {pv.parsed.columns
                  .filter((c) => c.field)
                  .map((c) => `${c.header} → ${c.field}`)
                  .join(", ")}
              </small>
            </div>
            {pv.parsed.notes.map((n) => (
              <div key={n} className="muted">
                ℹ {n}
              </div>
            ))}
            <div className="pi-table-wrap">
              <table className="pi-table">
                <thead>
                  <tr>
                    <th />
                    <th>Name</th>
                    <th>In the file</th>
                    <th>Profile</th>
                    <th>Address</th>
                    <th>Ch</th>
                  </tr>
                </thead>
                <tbody>
                  {pv.rows.map((r, i) => {
                    const st = status(r, i);
                    const ov = overlapsOf(r);
                    return (
                      <tr key={i} className={`pi-${st}`}>
                        <td className="pi-icon" title={st.replace("_", " ")}>
                          {icon[st]}
                        </td>
                        <td>{r.row.name || <span className="muted">line {r.row.line}</span>}</td>
                        <td>
                          {[r.row.manufacturer, r.row.model].filter(Boolean).join(" ")}
                          {r.row.mode && <small className="muted"> · {r.row.mode}</small>}
                        </td>
                        <td>
                          {st === "needs_profile" ? (
                            <span className="pi-needs">Needs profile — {r.matched.footprint} generic channels</span>
                          ) : (
                            <>
                              {r.matched.label}
                              {r.matched.source === "show" && <small className="muted"> (your profile)</small>}
                            </>
                          )}
                          {r.matched.note && st !== "needs_profile" && <div className="muted small">{r.matched.note}</div>}
                          {r.matched.kind === "fuzzy" && (
                            <label className="inline small">
                              <input
                                type="checkbox"
                                checked={!rejected.has(i)}
                                onChange={(e) => {
                                  const s = new Set(rejected);
                                  if (e.target.checked) s.delete(i);
                                  else s.add(i);
                                  setRejected(s);
                                }}
                              />
                              use this match
                            </label>
                          )}
                        </td>
                        <td className={ov.length || r.past_end ? "pi-bad" : ""}>
                          {r.universe}.{String(r.address).padStart(3, "0")}
                          {r.address_assigned && <small className="muted"> (next free)</small>}
                          {ov.length > 0 && <div className="small">overlaps {ov.slice(0, 3).join(", ")}{ov.length > 3 ? "…" : ""}</div>}
                          {r.past_end && <div className="small">runs past 512</div>}
                        </td>
                        <td>{r.matched.footprint}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            {pv.parsed.skipped.length > 0 && (
              <small className="muted">
                Skipped: {pv.parsed.skipped.map(([l, why]) => `line ${l} (${why})`).join(", ")}
              </small>
            )}
            <div className="pi-options">
              <div className="seg">
                <button className={replace ? "on" : ""} onClick={() => setReplace(true)} title="Remove the current fixtures and use the file's">
                  Replace the patch
                </button>
                <button className={!replace ? "on" : ""} onClick={() => setReplace(false)} title="Keep the current fixtures and add the file's">
                  Merge
                </button>
              </div>
              <label className="inline">
                Groups
                <select value={groupMode} onChange={(e) => setGroupMode(e.target.value as GroupMode)}>
                  <option value="type">one per fixture type</option>
                  <option value="column" disabled={!pv.parsed.columns.some((c) => c.field === "group")}>
                    from the file's Group column
                  </option>
                  <option value="none">don't create groups</option>
                </select>
              </label>
              <label className="inline" title="Each fixture type on its own line across the stage (move them in the Visualizer after)">
                <input type="checkbox" checked={layout} onChange={(e) => setLayout(e.target.checked)} />{" "}
                {usePlan ? "Place fixtures in the Visualizer from the file's stage plan" : "Lay fixtures out in the Visualizer"}
              </label>
            </div>
            {!replace && pv.rows.some((r) => r.overlaps_patch.length) && (
              <div className="warn">Some fixtures land on addresses already used in the patch — they'll show red until you move them.</div>
            )}
          </>
        )}
        <div className="row end">
          <button onClick={onClose}>Cancel</button>
          <button className="primary" disabled={!pv || !!busy} onClick={() => void commit()}>
            Import {pv ? pv.rows.length : ""} fixtures
          </button>
        </div>
      </div>
    </div>
  );
}
