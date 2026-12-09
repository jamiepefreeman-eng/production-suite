// Lighting › Program: the recorded cues along the bottom, Lightkey-style.
//  • Groups ("Walk-in", "Song 1"…): each is a block of tiles with a coloured header; collapse, rename
//    (double-click), recolour, delete (its cues are kept, ungrouped). Record files new cues into the
//    chosen group.
//  • Drag a tile onto another tile (goes before it, into that group), onto a group (goes to its end), onto
//    "+ Group" (new group) or onto the cue list (adds it to a step / makes a new step).
//  • Edit a cue: ✎ opens its editor — name, fade, group, tempo, the lights in it (remove one), and
//    "Edit lights": the cue goes into the programmer, you change anything, then Save cue (replace) — or
//    "Add programmer" merges what's in the programmer on top. Engine: load_cue / update_cue.

import { useRef, useState } from "react";
import { confirmDialog } from "../../shared/bridge";
import { requestMatching } from "../../shared/bgmatch";
import { startDrag, useDropTarget, wasDragging } from "../../shared/drag";
import { getEngine, send, updateShow, useEngine } from "../../shared/store";
import type { Cue, CueGroup, Show } from "../../shared/types";
import EffectTiles, { CueEffects } from "./Effects";
import { toHex } from "./color";

export interface CueDrag {
  cue: number;
}

/** The groups in order: the show's list plus any name a cue uses that isn't in it. */
export function cueGroups(show: Show): CueGroup[] {
  const out = [...(show.cue_groups ?? [])];
  for (const c of show.cues) if (c.group && !out.some((g) => g.name === c.group)) out.push({ name: c.group, color: "", collapsed: false });
  return out;
}

/** Move a cue into `group`, before cue `before` (or to the end of that group). */
export function moveCue(id: number, group: string, before: number | null) {
  return updateShow((d) => {
    const i = d.cues.findIndex((c) => c.id === id);
    if (i < 0 || before === id) return;
    const [c] = d.cues.splice(i, 1);
    c.group = group;
    let at = before == null ? -1 : d.cues.findIndex((x) => x.id === before);
    if (at < 0) {
      const last = d.cues.map((x) => x.group ?? "").lastIndexOf(group);
      at = last < 0 ? d.cues.length : last + 1;
    }
    d.cues.splice(at, 0, c);
    d.cue_groups ??= [];
    if (group && !d.cue_groups.some((g) => g.name === group)) d.cue_groups.push({ name: group, color: "", collapsed: false });
  });
}

function newGroupName(show: Show) {
  const names = cueGroups(show).map((g) => g.name);
  let n = names.length + 1;
  while (names.includes(`Group ${n}`)) n++;
  return `Group ${n}`;
}

export default function CueStrip({
  show,
  activeCue,
  programmed,
  sel,
  cueListOpen,
  onToggleCueList,
}: {
  show: Show;
  activeCue: number | null;
  programmed: number;
  sel: number[];
  cueListOpen: boolean;
  onToggleCueList: () => void;
}) {
  const { grandMaster } = useEngine();
  const gm = Math.round(grandMaster * 100);
  const [cueName, setCueName] = useState("");
  const [fade, setFade] = useState(2);
  const groups = cueGroups(show);
  const [recordGroup, setRecordGroup] = useState("");
  const [editing, setEditing] = useState<number | null>(null); // cue whose lights are in the programmer
  const [open, setOpen] = useState<number | null>(null); // cue editor
  const editingCue = show.cues.find((c) => c.id === editing);
  const target = groups.some((g) => g.name === recordGroup) ? recordGroup : "";

  const record = () => {
    void send({ type: "record_cue", name: cueName.trim() || `Cue ${show.cues.length + 1}`, fade_ms: fade * 1000, group: target });
    setCueName("");
  };
  const clearProgrammer = () => {
    if (getEngine().matchBackground) requestMatching(false); // otherwise the next frame fills the programmer again
    void send({ type: "clear_programmer" });
  };
  const startEdit = (c: Cue) => {
    setEditing(c.id);
    setOpen(null);
    void send({ type: "load_cue", cue: c.id });
  };

  return (
    <section className="lk-cues">
      <div className={`lk-cues-head ${editingCue ? "editing" : ""}`}>
        {editingCue ? (
          <>
            <h3>
              Editing <b>{editingCue.name}</b>
            </h3>
            <span className="muted">Change the lights, then save. {programmed} light(s) in the programmer.</span>
            <div className="grow" />
            <button
              className="primary"
              onClick={() => {
                void send({ type: "update_cue", cue: editingCue.id, mode: "replace" });
                setEditing(null);
              }}
              title="The cue becomes exactly what the programmer holds"
            >
              ✓ Save cue
            </button>
            <button
              onClick={() => {
                clearProgrammer();
                setEditing(null);
              }}
            >
              Cancel
            </button>
          </>
        ) : (
          <>
            <h3>Cues</h3>
            <div className="grow" />
            <span className="muted">{programmed} light(s) in programmer</span>
            <input placeholder="New cue name" value={cueName} onChange={(e) => setCueName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && programmed > 0 && record()} />
            {groups.length > 0 && (
              <select value={target} onChange={(e) => setRecordGroup(e.target.value)} title="Record into this group">
                <option value="">No group</option>
                {groups.map((g) => (
                  <option key={g.name} value={g.name}>
                    {g.name}
                  </option>
                ))}
              </select>
            )}
            <label className="inline muted">
              Fade
              <input type="number" min={0} step={0.5} value={fade} onChange={(e) => setFade(Number(e.target.value))} />s
            </label>
            <button className="primary" disabled={!programmed} onClick={record}>
              ● Record
            </button>
            <button onClick={clearProgrammer}>Clear programmer</button>
            <button onClick={() => send({ type: "release_cue" })}>Release</button>
          </>
        )}
        <button className={cueListOpen ? "on" : ""} onClick={onToggleCueList} title="Show the cue list beside the cues — drag cues into it">
          ☰ Cue list
        </button>
        <label className="inline lk-gm">
          Master {gm}%
          <input type="range" min={0} max={100} value={gm} onChange={(e) => void send({ type: "grand_master", level: Number(e.target.value) / 100 })} />
        </label>
      </div>
      <div className="lk-cue-tiles">
        <GroupBlock show={show} group={null} activeCue={activeCue} editing={editing} onOpen={setOpen} />
        {groups.map((g) => (
          <GroupBlock key={g.name} show={show} group={g} activeCue={activeCue} editing={editing} onOpen={setOpen} />
        ))}
        <NewGroup show={show} onMade={setRecordGroup} />
        <EffectTiles show={show} sel={sel} />
      </div>
      {open != null && show.cues.some((c) => c.id === open) && (
        <CueEditor show={show} cue={show.cues.find((c) => c.id === open)!} programmed={programmed} onClose={() => setOpen(null)} onEditLights={startEdit} />
      )}
    </section>
  );
}

/** One group (or, with `group` null, the cues in no group). Drop a cue on it to move it to the end. */
function GroupBlock({
  show,
  group,
  activeCue,
  editing,
  onOpen,
}: {
  show: Show;
  group: CueGroup | null;
  activeCue: number | null;
  editing: number | null;
  onOpen: (id: number) => void;
}) {
  const name = group?.name ?? "";
  const cues = show.cues.filter((c) => (c.group ?? "") === name);
  const ref = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState(false);
  const [renaming, setRenaming] = useState(false);
  useDropTarget(ref, ["cue"], {
    onOver: () => setOver(true),
    onLeave: () => setOver(false),
    onDrop: (_, p) => {
      setOver(false);
      void moveCue((p.data as CueDrag).cue, name, null);
    },
  });
  const editGroup = (f: (g: CueGroup) => void) =>
    updateShow((d) => {
      d.cue_groups ??= [];
      let g = d.cue_groups.find((x) => x.name === name);
      if (!g) d.cue_groups.push((g = { name, color: "", collapsed: false }));
      f(g);
    });
  const rename = (to: string) => {
    const next = to.trim();
    setRenaming(false);
    if (!next || next === name) return;
    void updateShow((d) => {
      if (d.cue_groups.some((g) => g.name === next)) return;
      const g = d.cue_groups.find((x) => x.name === name);
      if (g) g.name = next;
      else d.cue_groups.push({ name: next, color: "", collapsed: false });
      for (const c of d.cues) if (c.group === name) c.group = next;
    });
  };
  if (!group && cues.length === 0 && show.cues.length > 0) {
    // Everything is grouped: keep a slim drop zone to take cues out of their groups.
    return (
      <div ref={ref} className={`lk-cue-group ungrouped empty ${over ? "over" : ""}`} title="Drop a cue here to take it out of its group">
        <div className="lk-cue-group-head">
          <span className="muted">No group</span>
        </div>
      </div>
    );
  }
  const color = group?.color || "";
  return (
    <div ref={ref} className={`lk-cue-group ${group ? "" : "ungrouped"} ${group?.collapsed ? "collapsed" : ""} ${over ? "over" : ""}`} style={color ? ({ "--grp": color } as React.CSSProperties) : undefined}>
      {group && (
        <div className="lk-cue-group-head">
          <button className="icon" title={group.collapsed ? "Open" : "Fold"} onClick={() => void editGroup((g) => void (g.collapsed = !g.collapsed))}>
            {group.collapsed ? "▸" : "▾"}
          </button>
          {renaming ? (
            <input autoFocus defaultValue={name} onBlur={(e) => rename(e.target.value)} onKeyDown={(e) => (e.key === "Enter" ? rename(e.currentTarget.value) : e.key === "Escape" && setRenaming(false))} />
          ) : (
            <b className="grow ellipsis" onDoubleClick={() => setRenaming(true)} title="Double-click to rename">
              {name}
            </b>
          )}
          <small className="muted">{cues.length}</small>
          <input type="color" title="Group colour" value={color || "#6b7280"} onChange={(e) => void editGroup((g) => void (g.color = e.target.value))} />
          <button
            className="icon"
            title="Delete the group (its cues are kept)"
            onClick={() =>
              void confirmDialog(`Delete the group “${name}”? Its ${cues.length} cue(s) are kept, without a group.`).then(
                (yes) =>
                  yes &&
                  void updateShow((d) => {
                    d.cue_groups = d.cue_groups.filter((g) => g.name !== name);
                    for (const c of d.cues) if (c.group === name) c.group = "";
                  }),
              )
            }
          >
            ✕
          </button>
        </div>
      )}
      {!group?.collapsed && (
        <div className="lk-cue-row">
          {cues.map((c) => (
            <CueTile key={c.id} show={show} cue={c} group={name} active={c.id === activeCue} editing={c.id === editing} onOpen={() => onOpen(c.id)} />
          ))}
          {cues.length === 0 && <div className="muted lk-cue-empty">{group ? "Drag cues here" : "No cues yet: build a look, then press Record."}</div>}
        </div>
      )}
    </div>
  );
}

function CueTile({ show, cue: c, group, active, editing, onOpen }: { show: Show; cue: Cue; group: string; active: boolean; editing: boolean; onOpen: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState(false);
  useDropTarget(ref, ["cue"], {
    onOver: (_, p) => setOver((p.data as CueDrag).cue !== c.id),
    onLeave: () => setOver(false),
    onDrop: (_, p) => {
      setOver(false);
      void moveCue((p.data as CueDrag).cue, group, c.id);
    },
  });
  const colours = Object.values(c.look.fixtures)
    .map((s) => s.color)
    .filter(Boolean)
    .slice(0, 6)
    .map((x) => toHex(x!));
  return (
    <div
      ref={ref}
      className={`lk-cue ${active ? "active" : ""} ${editing ? "editing" : ""} ${over ? "drop-before" : ""}`}
      onPointerDown={(e) => {
        if ((e.target as HTMLElement).closest("button, input, .cue-bpm")) return;
        startDrag(e, { kind: "cue", data: { cue: c.id } satisfies CueDrag, label: c.name });
      }}
      onClick={() => !wasDragging() && send({ type: "go_cue", cue: c.id })}
      onDoubleClick={onOpen}
      title="Click to go · double-click or ✎ to edit · drag to move or into the cue list"
    >
      <div className="lk-cue-num">{c.id}</div>
      <div className="lk-cue-name">{c.name}</div>
      {colours.length > 0 && (
        <div className="lk-cue-colours">
          {colours.map((h, i) => (
            <span key={i} style={{ background: h }} />
          ))}
        </div>
      )}
      <div className="lk-cue-meta">
        <span>{(c.fade_ms / 1000).toFixed(1)}s</span>
        <span>{Object.keys(c.look.fixtures).length} lights</span>
        <CueBpm cue={c.id} bpm={c.bpm ?? null} />
        <CueEffects show={show} cue={c.id} />
      </div>
      <button
        className="icon lk-cue-edit"
        title="Edit cue"
        onClick={(e) => {
          e.stopPropagation();
          onOpen();
        }}
      >
        ✎
      </button>
    </div>
  );
}

/** "+ Group": click for an empty group, or drop a cue on it to start a group with that cue. */
function NewGroup({ show, onMade }: { show: Show; onMade: (name: string) => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const [over, setOver] = useState(false);
  const make = (cue?: number) => {
    const name = newGroupName(show);
    onMade(name);
    if (cue != null) return moveCue(cue, name, null);
    return updateShow((d) => {
      d.cue_groups ??= [];
      d.cue_groups.push({ name, color: "", collapsed: false });
    });
  };
  useDropTarget(ref, ["cue"], {
    onOver: () => setOver(true),
    onLeave: () => setOver(false),
    onDrop: (_, p) => {
      setOver(false);
      void make((p.data as CueDrag).cue);
    },
  });
  return (
    <button ref={ref} className={`lk-cue-newgroup ${over ? "over" : ""}`} onClick={() => void make()} title="New cue group — or drop a cue here">
      + Group
    </button>
  );
}

function CueEditor({ show, cue: c, programmed, onClose, onEditLights }: { show: Show; cue: Cue; programmed: number; onClose: () => void; onEditLights: (c: Cue) => void }) {
  const edit = (f: (x: Cue) => void) =>
    updateShow((d) => {
      const x = d.cues.find((y) => y.id === c.id);
      if (x) f(x);
    });
  const groups = cueGroups(show);
  const lights = Object.entries(c.look.fixtures).map(([id, st]) => ({ id: Number(id), st, name: show.fixtures.find((f) => f.id === Number(id))?.name ?? `#${id}` }));
  const describe = (st: Cue["look"]["fixtures"][string]) =>
    [
      st.intensity != null && `${Math.round(st.intensity * 100)}%`,
      st.pan != null && "position",
      st.gobo != null && (st.gobo ? `gobo ${st.gobo}` : "open"),
      ...Object.keys(st.params ?? {}).map((k) => k.replace(/_/g, " ")),
    ]
      .filter(Boolean)
      .join(" · ");
  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="modal lk-cue-editor" onMouseDown={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">Cue {c.id}</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <div className="lk-cue-editor-grid">
          <label>Name</label>
          <input value={c.name} onChange={(e) => void edit((x) => void (x.name = e.target.value))} />
          <label>Fade</label>
          <span className="row">
            <input type="number" min={0} step={0.5} value={c.fade_ms / 1000} onChange={(e) => void edit((x) => void (x.fade_ms = Math.max(0, Number(e.target.value)) * 1000))} />s
          </span>
          <label>Group</label>
          <select value={c.group ?? ""} onChange={(e) => void moveCue(c.id, e.target.value, null)}>
            <option value="">No group</option>
            {groups.map((g) => (
              <option key={g.name} value={g.name}>
                {g.name}
              </option>
            ))}
          </select>
          <label>Tempo</label>
          <input
            type="number"
            placeholder="none"
            min={20}
            max={300}
            value={c.bpm ?? ""}
            onChange={(e) => void edit((x) => void (x.bpm = e.target.value === "" ? null : Math.min(300, Math.max(20, Number(e.target.value)))))}
          />
        </div>
        <div className="lk-cue-editor-actions">
          <button className="primary" onClick={() => onEditLights(c)} title="Puts the cue's lights in the programmer; change them on stage, then Save cue">
            ✎ Edit lights
          </button>
          <button
            disabled={!programmed}
            onClick={() => void send({ type: "update_cue", cue: c.id, mode: "merge" })}
            title="Put what's in the programmer on top of this cue (other lights stay)"
          >
            ⊕ Add programmer ({programmed})
          </button>
          <button
            onClick={() =>
              void updateShow((d) => {
                const id = Math.max(0, ...d.cues.map((x) => x.id)) + 1;
                const i = d.cues.findIndex((x) => x.id === c.id);
                d.cues.splice(i + 1, 0, { ...structuredClone(c), id, name: `${c.name} copy` });
              })
            }
          >
            Duplicate
          </button>
          <span className="grow" />
          <button
            className="danger-btn"
            onClick={() =>
              void confirmDialog(`Delete cue “${c.name}”?`).then((yes) => {
                if (!yes) return;
                void send({ type: "delete_cue", cue: c.id });
                onClose();
              })
            }
          >
            Delete
          </button>
        </div>
        <h4>Lights in this cue ({lights.length})</h4>
        <ul className="lk-cue-lights">
          {lights.map(({ id, st, name }) => (
            <li key={id}>
              <span className="lk-dot" style={{ background: st.color ? toHex(st.color) : "#888" }} />
              <span className="grow ellipsis">{name}</span>
              <small className="muted">{describe(st)}</small>
              <button className="icon" title="Take this light out of the cue" onClick={() => void edit((x) => void delete x.look.fixtures[String(id)])}>
                ✕
              </button>
            </li>
          ))}
          {lights.length === 0 && <li className="muted">No lights — use Edit lights or Add programmer.</li>}
        </ul>
      </div>
    </div>
  );
}

export function CueBpm({ cue, bpm }: { cue: number; bpm: number | null }) {
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState("");
  const commit = () => {
    setEditing(false);
    const v = Number(text);
    const next = text.trim() === "" || !Number.isFinite(v) || v <= 0 ? null : Math.min(300, Math.max(20, v));
    if (next !== bpm) void updateShow((d) => void d.cues.filter((c) => c.id === cue).forEach((c) => (c.bpm = next)));
  };
  if (editing)
    return (
      <input
        className="cue-bpm-edit"
        type="number"
        autoFocus
        placeholder="BPM"
        value={text}
        onClick={(e) => e.stopPropagation()}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") setEditing(false);
        }}
      />
    );
  return (
    <span
      className={`cue-bpm ${bpm ? "set" : ""}`}
      title={bpm ? `Sets the tempo to ${bpm} BPM — click to change` : "Give this cue a tempo (BPM)"}
      onClick={(e) => {
        e.stopPropagation();
        setText(bpm ? String(bpm) : "");
        setEditing(true);
      }}
    >
      ♩{bpm ? ` ${bpm}` : ""}
    </span>
  );
}
