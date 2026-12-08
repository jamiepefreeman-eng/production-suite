// View mode (solid + edges / X-ray / wireframe / dollhouse), floor grid and section box for a 3D stage view
// (Visualizer and Lighting › 3D). The mode is remembered per view on this computer.

import { useEffect, useState } from "react";
import type { SectionBox, StageScene, ViewMode } from "./scene";

/** View mode, grid and section box for a 3D view; remembered per view (`storageKey`) on this computer. */
export default function ViewControls({ scene, storageKey, grid, onGrid }: { scene: StageScene | null; storageKey: string; grid: boolean; onGrid: (on: boolean) => void }) {
  const [mode, setMode] = useState<ViewMode>(() => {
    try {
      return (localStorage.getItem(storageKey) as ViewMode) || "solid";
    } catch {
      return "solid";
    }
  });
  const [cut, setCut] = useState<SectionBox | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    scene?.setViewMode(mode);
    try {
      localStorage.setItem(storageKey, mode);
    } catch {
      /* ignore */
    }
  }, [scene, mode, storageKey]);
  useEffect(() => scene?.setSection(cut), [scene, cut]);
  const side = (k: keyof SectionBox, label: string, min: number, max: number, def: number) => (
    <label className="inline section-row">
      <input type="checkbox" checked={cut?.[k] != null} onChange={(e) => setCut({ ...(cut ?? { top: null, left: null, right: null, front: null, back: null }), [k]: e.target.checked ? def : null })} />
      <span className="section-label">{label}</span>
      <input
        type="range"
        min={min}
        max={max}
        step={0.1}
        disabled={cut?.[k] == null}
        value={cut?.[k] ?? def}
        onChange={(e) => setCut({ ...(cut ?? { top: null, left: null, right: null, front: null, back: null }), [k]: Number(e.target.value) })}
      />
      <small>{cut?.[k] != null ? `${cut[k]!.toFixed(1)} m` : "off"}</small>
    </label>
  );
  return (
    <span className="view-controls">
      <select value={mode} onChange={(e) => setMode(e.target.value as ViewMode)} title="How the room and models are drawn (lights always draw normally)">
        <option value="solid">Solid + edges</option>
        <option value="xray">X-ray</option>
        <option value="wireframe">Wireframe</option>
        <option value="dollhouse">Dollhouse (see inside)</option>
      </select>
      <button className={open || cut ? "on" : ""} onClick={() => setOpen(!open)} title="Cut away the ceiling or a wall">
        ✂ Section
      </button>
      <label className="inline" title="Floor grid">
        <input type="checkbox" checked={grid} onChange={(e) => onGrid(e.target.checked)} /> Grid
      </label>
      {open && (
        <div className="popover section-pop" onMouseLeave={() => setOpen(false)}>
          <b>Section box</b>
          <small className="muted">Cut the room away outside these limits (lights aren't cut).</small>
          {side("top", "Ceiling below", 0, 15, 4)}
          {side("back", "Behind", -30, 0, -5)}
          {side("front", "In front of", 0, 30, 6)}
          {side("left", "Left of", -30, 0, -8)}
          {side("right", "Right of", 0, 30, 8)}
          <button className="small" onClick={() => setCut(null)}>
            No cut
          </button>
        </div>
      )}
    </span>
  );
}
