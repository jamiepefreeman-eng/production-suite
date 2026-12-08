// Visualizer › imported venue models (SketchUp Free exports STL):
//  * ImportModelDialog — several STL files at once, units (inches default) + Z-up, split into pieces;
//    shows the resulting size in metres before adding (src-tauri models.rs does the work).
//  * PartsPanel — every piece of a split model: name, material / colour, show, lock, delete; multi-select.
//  * replaceModelFile — re-import an updated file in place, keeping names / colours / deletions of pieces
//    that still match (by size and position).
//  * (ViewControls lives in shared/stage3d/ViewControls.tsx — the Lighting 3D view uses it too.)

import { useEffect, useState } from "react";
import { api, pickModelFiles } from "../../shared/bridge";
import { getEngine, pushLog, updateShow } from "../../shared/store";
import { MATERIALS } from "../../shared/stage3d/scene";
import type { Material, ModelImport, ModelPart, Scenery, Show } from "../../shared/types";

const UNITS: [string, string][] = [
  ["in", "inches (SketchUp)"],
  ["ft", "feet"],
  ["mm", "millimetres"],
  ["cm", "centimetres"],
  ["m", "metres"],
];
const PREFS = "visualizer.import.v1";
type Prefs = { unit: string; zUp: boolean; split: boolean };
function readPrefs(): Prefs {
  try {
    return { unit: "in", zUp: true, split: true, ...JSON.parse(localStorage.getItem(PREFS) ?? "{}") };
  } catch {
    return { unit: "in", zUp: true, split: true };
  }
}
const m = (v: number) => `${v.toFixed(v < 10 ? 2 : 1)} m`;
const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;

async function showPath(): Promise<string | null> {
  try {
    return (await api.status()).show_path ?? null;
  } catch {
    return null;
  }
}

export function MaterialPick({ value, onChange, mixed }: { value: Material | undefined; onChange: (m: Material) => void; mixed?: boolean }) {
  return (
    <select value={mixed ? "" : (value ?? "custom")} onChange={(e) => e.target.value && onChange(e.target.value as Material)} title="Surface">
      {mixed && <option value="">— mixed —</option>}
      {(Object.keys(MATERIALS) as Material[]).map((k) => (
        <option key={k} value={k}>
          {MATERIALS[k].label}
        </option>
      ))}
    </select>
  );
}

const nextId = (show: Show) => Math.max(0, ...show.scenery.map((s) => s.id)) + 1;

function toParts(r: ModelImport): ModelPart[] {
  return r.parts.map((p, i) => ({
    id: i + 1,
    name: p.name,
    path: p.path,
    color: "#a8a29e",
    material: "custom",
    roughness: 0.8,
    visible: true,
    locked: false,
    deleted: false,
    min: p.min,
    max: p.max,
    triangles: p.triangles,
  }));
}

/** Import one or more model files. STL goes through the splitter; .obj / .dae / .glb are added whole. */
export function ImportModelDialog({ onClose, onAdded }: { onClose: () => void; onAdded: (ids: number[]) => void }) {
  const [files, setFiles] = useState<string[]>([]);
  const [prefs, setPrefs] = useState<Prefs>(readPrefs);
  const [results, setResults] = useState<Record<string, ModelImport | string>>({});
  const [busy, setBusy] = useState(false);
  const stl = files.filter((f) => /\.stl$/i.test(f));
  const other = files.filter((f) => !/\.stl$/i.test(f));

  const run = async (list: string[], p: Prefs) => {
    setBusy(true);
    const sp = await showPath();
    const out: Record<string, ModelImport | string> = {};
    for (const f of list.filter((x) => /\.stl$/i.test(x))) {
      try {
        out[f] = await api.importModel(f, p.unit, p.zUp, p.split, sp);
      } catch (e) {
        out[f] = String(e);
      }
    }
    setResults(out);
    setBusy(false);
  };
  const choose = async () => {
    const picked = await pickModelFiles();
    if (!picked.length) return;
    setFiles(picked);
    void run(picked, prefs);
  };
  const change = (patch: Partial<Prefs>) => {
    const p = { ...prefs, ...patch };
    setPrefs(p);
    try {
      localStorage.setItem(PREFS, JSON.stringify(p));
    } catch {
      /* ignore */
    }
    if (files.length) void run(files, p);
  };

  const add = async () => {
    const show = getEngine().show;
    if (!show) return;
    let id = nextId(show);
    const ids: number[] = [];
    const items: Scenery[] = [];
    for (const f of stl) {
      const r = results[f];
      if (!r || typeof r === "string") continue;
      items.push({
        id,
        name: r.name,
        kind: "model",
        position: [0, 0, 0],
        size: [1, 1, 1],
        rotation: [0, 0, 0],
        color: "#a8a29e",
        model_path: r.source,
        model_unit: prefs.unit,
        model_z_up: prefs.zUp,
        visible: true,
        locked: false,
        material: "custom",
        roughness: 0.8,
        parts: toParts(r),
      });
      ids.push(id++);
    }
    for (const f of other) {
      items.push({
        id,
        name: fileName(f).replace(/\.[^.]+$/, ""),
        kind: "model",
        position: [0, 0, 0],
        size: [1, 1, 1],
        rotation: [0, 0, 0],
        color: "#a8a29e",
        model_path: f,
        model_unit: "m",
        model_z_up: !/\.(dae|glb|gltf)$/i.test(f),
        visible: true,
        locked: false,
        material: "custom",
        roughness: 0.8,
        parts: [],
      });
      ids.push(id++);
    }
    if (!items.length) return;
    await updateShow((d) => {
      // The first model replaces the built-in stage pieces (hidden, not deleted).
      if (!d.scenery.some((s) => s.kind === "model")) for (const s of d.scenery) if (s.kind === "default_stage") s.visible = false;
      d.scenery.push(...items);
    });
    pushLog("info", `Added ${items.length} model${items.length > 1 ? "s" : ""} to the stage`);
    onAdded(ids);
  };

  const ok = stl.filter((f) => results[f] && typeof results[f] !== "string").length + other.length;
  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="modal model-import" onMouseDown={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">Import 3D model</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <small className="muted">
          SketchUp: <b>File › Download › STL</b> (SketchUp Free), or Export › 3D Model. You can import several files at once (e.g. stage.stl, back
          wall.stl, ceiling.stl) — each becomes its own item, and each is split into its separate pieces.
        </small>
        <div className="row wrap">
          <button className="primary" onClick={() => void choose()}>
            Choose files…
          </button>
          <label className="inline" title="The units the model was drawn in. SketchUp's STL is usually inches.">
            Units
            <select value={prefs.unit} onChange={(e) => change({ unit: e.target.value })}>
              {UNITS.map(([k, l]) => (
                <option key={k} value={k}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label className="inline" title="SketchUp and most CAD files have Z pointing up">
            <input type="checkbox" checked={prefs.zUp} onChange={(e) => change({ zUp: e.target.checked })} /> Z is up
          </label>
          <label className="inline" title="Separate walls, steps, platforms and clouds you can colour, hide or delete one by one">
            <input type="checkbox" checked={prefs.split} onChange={(e) => change({ split: e.target.checked })} /> Split into pieces
          </label>
        </div>
        {files.length > 0 && (
          <table className="model-import-table">
            <tbody>
              {files.map((f) => {
                const r = results[f];
                return (
                  <tr key={f}>
                    <td className="ellipsis" title={f}>
                      {fileName(f)}
                    </td>
                    <td>
                      {!/\.stl$/i.test(f) ? (
                        <span className="muted">added whole (units in its inspector)</span>
                      ) : busy && !r ? (
                        <span className="muted">reading…</span>
                      ) : typeof r === "string" ? (
                        <span className="warn">{r}</span>
                      ) : r ? (
                        <>
                          <b>
                            {m(r.size[0])} × {m(r.size[1])} high × {m(r.size[2])} deep
                          </b>{" "}
                          <span className="muted">
                            · {r.parts.length} piece{r.parts.length > 1 ? "s" : ""}
                            {r.merged ? " (tiny ones merged into “Small details”)" : ""}
                          </span>
                          {(r.size[0] > 200 || r.size[1] > 60) && <div className="warn">That's very big — check the units.</div>}
                          {r.size[0] < 1 && r.size[2] < 1 && <div className="warn">That's very small — check the units.</div>}
                        </>
                      ) : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
        <div className="row end">
          <small className="muted grow">The pieces are saved in a “… models” folder next to the show file — keep it with the show.</small>
          <button onClick={onClose}>Cancel</button>
          <button className="primary" disabled={!ok || busy} onClick={() => void add()}>
            Add to stage
          </button>
        </div>
      </div>
    </div>
  );
}

/** Re-import an updated file in place: keep the item's position / scale / colour and, for pieces that
 *  still match, their names, colours, visibility and deletions. */
export async function replaceModelFile(s: Scenery, path: string) {
  const sp = await showPath();
  const parts = s.parts ?? [];
  const r = await api.importModel(path, s.model_unit || "in", s.model_z_up, true, sp, parts.map((p) => [p.min, p.max]));
  let nextPart = Math.max(0, ...parts.map((p) => p.id)) + 1;
  const kept = new Set<number>();
  const fresh: ModelPart[] = r.parts.map((np) => {
    const old = np.matched != null ? parts[np.matched] : undefined;
    if (old) kept.add(old.id);
    return old
      ? { ...old, path: np.path, min: np.min, max: np.max, triangles: np.triangles }
      : { id: nextPart++, name: `${np.name} (new)`, path: np.path, color: "#a8a29e", material: "custom", roughness: 0.8, visible: true, locked: false, deleted: false, min: np.min, max: np.max, triangles: np.triangles };
  });
  const gone = parts.filter((p) => !kept.has(p.id) && !p.deleted);
  await updateShow((d) => {
    const x = d.scenery.find((y) => y.id === s.id);
    if (x) Object.assign(x, { model_path: r.source, parts: fresh });
  });
  const added = fresh.filter((p) => p.name.endsWith("(new)")).length;
  pushLog(
    "info",
    `Replaced “${s.name}”: ${fresh.length - added} pieces kept their settings${added ? `, ${added} new (marked “(new)”)` : ""}${gone.length ? `, ${gone.length} no longer in the file (${gone.map((g) => g.name).slice(0, 5).join(", ")}${gone.length > 5 ? "…" : ""})` : ""}`,
  );
}

/** Every piece of a split model. Click to select (several with Shift / ⌘ / Ctrl), then change them together. */
export function PartsPanel({ s, focus }: { s: Scenery; focus?: number }) {
  const parts = s.parts ?? [];
  const [sel, setSel] = useState<number[]>([]);
  const [showDeleted, setShowDeleted] = useState(false);
  useEffect(() => {
    if (focus != null) setSel([focus]);
  }, [focus]);
  const edit = (ids: number[], patch: Partial<ModelPart>) =>
    updateShow((d) => {
      const x = d.scenery.find((y) => y.id === s.id);
      for (const p of x?.parts ?? []) if (ids.includes(p.id)) Object.assign(p, patch);
    });
  const list = parts.filter((p) => showDeleted || !p.deleted);
  const deleted = parts.filter((p) => p.deleted).length;
  const click = (id: number) => (e: React.MouseEvent) => {
    if (e.shiftKey && sel.length) {
      const ids = list.map((p) => p.id);
      const [a, b] = [ids.indexOf(sel[sel.length - 1]), ids.indexOf(id)].sort((x, y) => x - y);
      setSel([...new Set([...sel, ...ids.slice(a, b + 1)])]);
    } else if (e.metaKey || e.ctrlKey) setSel(sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id]);
    else setSel([id]);
  };
  const target = sel.length ? sel : [];
  const chosen = parts.filter((p) => target.includes(p.id));
  const common = chosen.length && chosen.every((p) => p.material === chosen[0].material) ? chosen[0] : undefined;
  return (
    <div className="parts-panel">
      <div className="row">
        <b className="grow">Pieces ({parts.length - deleted})</b>
        <button className="link" onClick={() => setSel(list.map((p) => p.id))}>
          select all
        </button>
      </div>
      {target.length > 0 && (
        <div className="row wrap parts-bulk">
          <small className="muted">{target.length} selected:</small>
          <MaterialPick
            value={common?.material}
            mixed={!common}
            onChange={(mtl) => void edit(target, { material: mtl })} />
          <input type="color" title="Colour" value={chosen[0]?.color ?? "#9ca3af"} onChange={(e) => void edit(target, { color: e.target.value, material: "custom" })} />
          <button className="small" onClick={() => void edit(target, { visible: false })}>
            Hide
          </button>
          <button className="small" onClick={() => void edit(target, { visible: true })}>
            Show
          </button>
          <button className="small" onClick={() => void edit(target, { locked: !parts.find((p) => p.id === target[0])?.locked })}>
            Lock
          </button>
          <button className="small" onClick={() => void edit(target, { deleted: true }).then(() => setSel([]))} title="Removed from view; a re-import keeps it out">
            Delete
          </button>
        </div>
      )}
      <ul className="parts-list">
        {list.map((p) => (
          <li key={p.id} className={`${sel.includes(p.id) ? "sel" : ""} ${p.deleted ? "deleted" : ""}`} onClick={click(p.id)}>
            <span className="viz-swatch" style={{ background: p.material === "custom" ? p.color : MATERIALS[p.material].color }} />
            {sel.length === 1 && sel[0] === p.id && !p.deleted ? (
              <input className="grow" value={p.name} onClick={(e) => e.stopPropagation()} onChange={(e) => void edit([p.id], { name: e.target.value })} />
            ) : (
              <span className="grow ellipsis" title={`${p.name} · ${p.triangles} triangles`}>
                {p.name}
              </span>
            )}
            {p.deleted ? (
              <button className="icon" title="Restore" onClick={(e) => (e.stopPropagation(), void edit([p.id], { deleted: false }))}>
                ↺
              </button>
            ) : (
              <>
                <button className={`icon ${p.visible ? "" : "off"}`} title={p.visible ? "Hide" : "Show"} onClick={(e) => (e.stopPropagation(), void edit([p.id], { visible: !p.visible }))}>
                  {p.visible ? "👁" : "◌"}
                </button>
                <button className={`icon ${p.locked ? "on" : ""}`} title={p.locked ? "Unlock" : "Lock"} onClick={(e) => (e.stopPropagation(), void edit([p.id], { locked: !p.locked }))}>
                  {p.locked ? "🔒" : "🔓"}
                </button>
              </>
            )}
          </li>
        ))}
      </ul>
      {deleted > 0 && (
        <button className="link" onClick={() => setShowDeleted(!showDeleted)}>
          {showDeleted ? "Hide" : "Show"} deleted pieces ({deleted})
        </button>
      )}
    </div>
  );
}
