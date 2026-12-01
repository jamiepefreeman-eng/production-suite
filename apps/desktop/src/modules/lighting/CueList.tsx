// Lighting › ▶ Show › Cue List: the service's lighting in order. Each cue = one or more programmed
// scenes (combined; later ones win) + effects, with a fade time and notes. GO / Back step through;
// the engine does the work (Command::CueListGo / CueListBack / CueListJump), so MIDI and the
// show-page GO / Back buttons work the same way.

import { useEffect, useRef, useState } from "react";
import { confirmDialog } from "../../shared/bridge";
import { send, updateShow, useEngine } from "../../shared/store";
import type { CueListEntry, Show } from "../../shared/types";
import { effectSwatch } from "./Effects";

export default function CueList({ show }: { show: Show }) {
  const { cueListEntry } = useEngine();
  const [editing, setEditing] = useState<number | null>(null);
  const [collapsed, setCollapsed] = useState(false);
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
        <button className="icon" onClick={() => setCollapsed(true)} title="Hide the cue list">
          ◂
        </button>
        <h3>Cue list</h3>
        <span className="grow" />
        <button className="icon" onClick={add} title="Add a cue at the end">
          + Cue
        </button>
      </div>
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
            <div key={e.id} ref={live ? liveRow : undefined} className={`lk-cl-row ${live ? "live" : ""} ${isNext ? "next" : ""}`}>
              <div className="lk-cl-main" onClick={() => editing !== e.id && send({ type: "cue_list_jump", entry: e.id })} title="Click to go to this cue">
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
            </div>
          );
        })}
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
