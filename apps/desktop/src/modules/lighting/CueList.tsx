// Lighting › ▶ Show › Cue List: the service's lighting in order. Each cue = one or more programmed
// scenes (combined; later ones win) + effects, with a fade time and notes. GO / Back step through;
// the engine does the work (Command::CueListGo / CueListBack / CueListJump), so MIDI and the
// show-page GO / Back buttons work the same way.

import { useEffect, useRef, useState } from "react";
import { confirmDialog } from "../../shared/bridge";
import { startDrag, useDropTarget, wasDragging, type DragPayload, type Point } from "../../shared/drag";
import { send, updateShow, useEngine } from "../../shared/store";
import type { CueListEntry, Show } from "../../shared/types";
import { effectSwatch } from "./Effects";
import { cueGroups } from "./Cues";

type Zone = "before" | "after" | "add";

/** Drop a recorded cue (kind "cue") or another step (kind "cl-entry") on a step. */
function useStepDrop(ref: React.RefObject<HTMLDivElement | null>, onDrop: (zone: Zone, p: DragPayload) => void) {
  const [zone, setZone] = useState<Zone | null>(null);
  const zoneAt = (pt: Point, p: DragPayload): Zone => {
    const r = ref.current!.getBoundingClientRect();
    const f = (pt.y - r.top) / r.height;
    if (p.kind === "cl-entry") return f < 0.5 ? "before" : "after";
    return f < 0.3 ? "before" : "add"; // a cue: top edge = new step here, the rest = add to this step
  };
  useDropTarget(ref, ["cue", "cl-entry"], {
    onOver: (pt, p) => setZone(zoneAt(pt, p)),
    onLeave: () => setZone(null),
    onDrop: (pt, p) => {
      setZone(null);
      onDrop(zoneAt(pt, p), p);
    },
  });
  return zone;
}

export default function CueList({ show, onClose }: { show: Show; onClose?: () => void }) {
  const { cueListEntry } = useEngine();
  const [editing, setEditing] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  const [scenesOpen, setScenesOpen] = useState(false);
  const list = show.cue_list;
  const pos = list.findIndex((e) => e.id === cueListEntry);
  const next = list[pos + 1];
  const liveRow = useRef<HTMLDivElement>(null);
  useEffect(() => {
    liveRow.current?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [cueListEntry]);

  // Space = GO while the Show page is open (not while typing).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.closest("input, textarea, select") || e.repeat) return;
      if (e.key === " ") {
        e.preventDefault();
        void send({ type: "cue_list_go" });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const edit = (id: number, patch: Partial<CueListEntry>) =>
    updateShow((d) => {
      const x = d.cue_list.find((e) => e.id === id);
      if (x) Object.assign(x, patch);
    });
  const add = () => {
    const id = Math.max(0, ...list.map((e) => e.id)) + 1;
    void updateShow((d) => void d.cue_list.push({ id, name: `Cue ${d.cue_list.length + 1}`, scenes: [], effects: [], fade_ms: 2000, notes: "" })).then(() => setEditing(id));
  };
  const move = (i: number, d: -1 | 1) =>
    updateShow((s) => {
      const j = i + d;
      if (j < 0 || j >= s.cue_list.length) return;
      [s.cue_list[i], s.cue_list[j]] = [s.cue_list[j], s.cue_list[i]];
    });
  const sceneName = (id: number) => show.cues.find((c) => c.id === id)?.name ?? `#${id} (deleted)`;

  /** A cue or a step dropped at `index` (before it) / onto step `id` / at the end (index = length). */
  const dropAt = (index: number, zone: Zone, p: DragPayload) =>
    updateShow((d) => {
      if (p.kind === "cue") {
        const cue = d.cues.find((c) => c.id === (p.data as { cue: number }).cue);
        if (!cue) return;
        if (zone === "add" && d.cue_list[index]) {
          const e = d.cue_list[index];
          if (!e.scenes.includes(cue.id)) e.scenes.push(cue.id);
          return;
        }
        const id = Math.max(0, ...d.cue_list.map((e) => e.id)) + 1;
        const at = zone === "after" ? index + 1 : index;
        d.cue_list.splice(at, 0, { id, name: cue.name, scenes: [cue.id], effects: [...cue.effects], fade_ms: cue.fade_ms, notes: "" });
      } else {
        const from = d.cue_list.findIndex((e) => e.id === (p.data as { entry: number }).entry);
        if (from < 0) return;
        let to = zone === "after" ? index + 1 : index;
        const [e] = d.cue_list.splice(from, 1);
        if (from < to) to--;
        d.cue_list.splice(to, 0, e);
      }
    });
  const endRef = useRef<HTMLDivElement>(null);
  const [endOver, setEndOver] = useState(false);
  useDropTarget(endRef, ["cue", "cl-entry"], {
    onOver: () => setEndOver(true),
    onLeave: () => setEndOver(false),
    onDrop: (_, p) => {
      setEndOver(false);
      void dropAt(list.length, "before", p);
    },
  });

  if (collapsed)
    return (
      <div className="lk-cl collapsed">
        <button className="icon" onClick={() => setCollapsed(false)} title="Show the cue list">
          ▸ Cue list
        </button>
      </div>
    );

  return (
    <div className="lk-cl">
      <div className="lk-cl-head">
        {onClose ? (
          <button className="icon" onClick={onClose} title="Close the cue list">
            ✕
          </button>
        ) : (
          <button className="icon" onClick={() => setCollapsed(true)} title="Hide the cue list">
            ◂
          </button>
        )}
        <h3>Cue list</h3>
        <span className="grow" />
        <button className={`icon ${scenesOpen ? "on" : ""}`} onClick={() => setScenesOpen(!scenesOpen)} title="Recorded scenes — drag one onto a step, or between steps">
          ✦ Scenes
        </button>
        <button className="icon" onClick={add} title="Add a cue at the end">
          + Cue
        </button>
      </div>
      {scenesOpen && <ScenePalette show={show} onAdd={(cue) => void dropAt(list.length, "before", { kind: "cue", data: { cue }, label: "" })} />}
      <div className="lk-cl-go">
        <button className="lk-cl-back" onClick={() => send({ type: "cue_list_back" })} disabled={pos <= 0} title="Previous cue">
          ◀
        </button>
        <button className="lk-cl-gobtn" onClick={() => send({ type: "cue_list_go" })} disabled={list.length === 0 || pos >= list.length - 1} title="Next cue (Space)">
          GO
          <small>{next ? next.name : pos < 0 && list[0] ? list[0].name : "end of list"}</small>
        </button>
      </div>
      <div className="lk-cl-rows">
        {list.map((e, i) => {
          const live = e.id === cueListEntry;
          const isNext = (pos < 0 && i === 0) || i === pos + 1;
          return (
            <StepRow key={e.id} liveRef={live ? liveRow : undefined} className={`lk-cl-row ${live ? "live" : ""} ${isNext ? "next" : ""}`} onDrop={(zone, p) => void dropAt(i, zone, p)}>
              <div
                className="lk-cl-main"
                onPointerDown={(ev) => {
                  if ((ev.target as HTMLElement).closest("button, input, textarea, select") || editing === e.id) return;
                  startDrag(ev, { kind: "cl-entry", data: { entry: e.id }, label: e.name || `Cue ${i + 1}` });
                }}
                onClick={() => !wasDragging() && editing !== e.id && send({ type: "cue_list_jump", entry: e.id })}
                title="Click to go to this cue · drag to reorder · drop recorded cues here to add them"
              >
                <span className="lk-cl-num">{i + 1}</span>
                <span className="grow">
                  <b>{e.name || "(unnamed)"}</b>
                  <small className="muted"> · {(e.fade_ms / 1000).toFixed(1)}s</small>
                  <div className="lk-cl-chips">
                    {e.scenes.map((s) => (
                      <span key={s} className="lk-cl-chip">
                        {sceneName(s)}
                      </span>
                    ))}
                    {e.effects.map((x) => {
                      const fx = show.effects.find((f) => f.id === x);
                      return (
                        <span key={`fx${x}`} className="lk-cl-chip fx" style={{ borderImage: fx ? `${effectSwatch(fx)} 1` : undefined }}>
                          {fx?.name ?? "effect"}
                        </span>
                      );
                    })}
                    {e.scenes.length + e.effects.length === 0 && <span className="muted">empty — ✎ to add scenes</span>}
                  </div>
                  {e.notes && <div className="lk-cl-notes">{e.notes}</div>}
                </span>
                <button
                  className="icon"
                  title="Edit"
                  onClick={(ev) => {
                    ev.stopPropagation();
                    setEditing(editing === e.id ? null : e.id);
                  }}
                >
                  ✎
                </button>
              </div>
              {editing === e.id && (
                <div className="lk-cl-edit">
                  <label>Name</label>
                  <input value={e.name} onChange={(x) => void edit(e.id, { name: x.target.value })} placeholder="e.g. Walk-in, Song 1 verse" />
                  <label>Scenes (combined in this order — later ones win)</label>
                  <div className="lk-cl-picks">
                    {show.cues.map((c) => {
                      const on = e.scenes.includes(c.id);
                      return (
                        <label key={c.id} className={`inline lk-cl-pick ${on ? "on" : ""}`}>
                          <input
                            type="checkbox"
                            checked={on}
                            onChange={() => void edit(e.id, { scenes: on ? e.scenes.filter((s) => s !== c.id) : [...e.scenes, c.id] })}
                          />
                          {c.name}
                        </label>
                      );
                    })}
                    {show.cues.length === 0 && <span className="muted">No scenes yet — record some in ✎ Program.</span>}
                  </div>
                  {show.effects.length > 0 && (
                    <>
                      <label>Effects during this cue</label>
                      <div className="lk-cl-picks">
                        {show.effects.map((f) => {
                          const on = e.effects.includes(f.id);
                          return (
                            <label key={f.id} className={`inline lk-cl-pick ${on ? "on" : ""}`}>
                              <input
                                type="checkbox"
                                checked={on}
                                onChange={() => void edit(e.id, { effects: on ? e.effects.filter((s) => s !== f.id) : [...e.effects, f.id] })}
                              />
                              {f.name}
                            </label>
                          );
                        })}
                      </div>
                    </>
                  )}
                  <label>
                    Transition <b>{(e.fade_ms / 1000).toFixed(1)} s</b>
                  </label>
                  <input type="range" min={0} max={20000} step={250} value={e.fade_ms} onChange={(x) => void edit(e.id, { fade_ms: Number(x.target.value) })} />
                  <label>Notes</label>
                  <textarea rows={2} value={e.notes} onChange={(x) => void edit(e.id, { notes: x.target.value })} placeholder="e.g. wait for the pastor to walk on" />
                  <div className="row">
                    <button className="icon" disabled={i === 0} onClick={() => void move(i, -1)} title="Move up">
                      ↑
                    </button>
                    <button className="icon" disabled={i === list.length - 1} onClick={() => void move(i, 1)} title="Move down">
                      ↓
                    </button>
                    <span className="grow" />
                    <button
                      className="danger-btn"
                      onClick={() =>
                        void confirmDialog(`Delete cue “${e.name}”? (The scenes in it are kept.)`).then(
                          (yes) => yes && void updateShow((d) => void (d.cue_list = d.cue_list.filter((x) => x.id !== e.id))),
                        )
                      }
                    >
                      Delete
                    </button>
                    <button className="primary" onClick={() => setEditing(null)}>
                      Done
                    </button>
                  </div>
                </div>
              )}
            </StepRow>
          );
        })}
        <div ref={endRef} className={`lk-cl-end ${endOver ? "over" : ""}`}>
          {list.length ? "Drop a recorded cue here to add a step" : "Drag recorded cues here to build the list"}
        </div>
        {list.length === 0 && (
          <p className="muted lk-cl-empty">
            Build the service's lighting in order: press <b>+ Cue</b>, give it a name, tick the scenes (and effects) it uses, set the transition and add notes.
            Then <b>GO</b> (or Space) steps through.
          </p>
        )}
      </div>
    </div>
  );
}

function StepRow({ className, liveRef, onDrop, children }: { className: string; liveRef?: React.RefObject<HTMLDivElement | null>; onDrop: (zone: Zone, p: DragPayload) => void; children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const zone = useStepDrop(ref, onDrop);
  return (
    <div
      ref={(el) => {
        ref.current = el;
        if (liveRef) (liveRef as React.MutableRefObject<HTMLDivElement | null>).current = el;
      }}
      className={`${className} ${zone ? `drop-${zone}` : ""}`}
    >
      {children}
    </div>
  );
}

/** Every recorded scene, by cue group: drag onto the list (or click to add a step at the end). */
function ScenePalette({ show, onAdd }: { show: Show; onAdd: (cue: number) => void }) {
  const groups = [{ name: "", color: "" }, ...cueGroups(show)];
  return (
    <div className="lk-cl-scenes">
      {show.cues.length === 0 && <small className="muted">No scenes yet — record some in ✎ Program.</small>}
      {groups.map((g) => {
        const cues = show.cues.filter((c) => (c.group ?? "") === g.name);
        if (!cues.length) return null;
        return (
          <div key={g.name} className="lk-cl-scene-group">
            {g.name && (
              <small className="muted" style={g.color ? { borderLeft: `3px solid ${g.color}`, paddingLeft: 4 } : undefined}>
                {g.name}
              </small>
            )}
            <div className="lk-cl-picks">
              {cues.map((c) => (
                <span
                  key={c.id}
                  className="lk-cl-chip lk-cl-scene"
                  title="Drag onto a step (adds it) or between steps (new step) — click to add a step at the end"
                  onPointerDown={(e) => startDrag(e, { kind: "cue", data: { cue: c.id }, label: c.name })}
                  onClick={() => !wasDragging() && onAdd(c.id)}
                >
                  {c.name}
                </span>
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}
