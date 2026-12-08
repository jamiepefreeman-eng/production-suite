// Presenter › Stage: edit what the stage displays show and where (Show.stage_layouts), and send a message to
// the stage. Boxes are dragged on a live 16:9 preview (pointer events; snapped to 1 %), the corner handle
// resizes, and the right column sets text size, colour, alignment and so on. Edits are kept locally while
// dragging and saved through updateShow when the pointer is released.

import { useEffect, useRef, useState } from "react";
import { send, updateShow, useEngine } from "../../shared/store";
import { screensOf } from "../../shared/screens";
import type { Show, StageItem, StageLayout } from "../../shared/types";
import StageView, { DEFAULT_STAGE_LAYOUT, STAGE_KINDS, stageLayoutFor, useSongSince } from "./StageView";

const snap = (v: number) => Math.round(v * 100) / 100;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Make sure the show has its own layouts (copies the built-in one the first time) and edit them. */
function editLayouts(fn: (ls: StageLayout[]) => void) {
  return updateShow((d) => {
    if (!d.stage_layouts?.length) d.stage_layouts = [structuredClone(DEFAULT_STAGE_LAYOUT)];
    fn(d.stage_layouts);
  });
}

export function StageMessageBox({ compact }: { compact?: boolean }) {
  const { layers } = useEngine();
  const [text, setText] = useState("");
  const current = layers.stage_message ?? null;
  const sendIt = () => {
    void send({ type: "set_stage_message", text: text.trim() || null });
  };
  return (
    <div className={`stage-msg ${compact ? "compact" : ""}`}>
      <input
        value={text}
        placeholder={current ? `On stage: “${current}”` : "Message to stage (e.g. 2 minutes)"}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            sendIt();
          }
        }}
        title="Shows on the stage displays (in the Message box of their layout). Enter sends."
      />
      <button className="small primary" disabled={!text.trim()} onClick={sendIt}>
        Send
      </button>
      <button className="small" disabled={!current} onClick={() => void send({ type: "set_stage_message", text: null })} title="Take the message off the stage displays">
        Clear
      </button>
    </div>
  );
}

const SAMPLE = {
  presentation: -1,
  slide: -1,
  title: "Sample song",
  label: "Verse 1",
  text: "This is how the words of the\ncurrent slide will look\non the stage display",
  next: null,
  index: 0,
};

export default function StageEditor({ onClose }: { onClose: () => void }) {
  const { show, live, layers } = useEngine();
  const songSince = useSongSince(live);
  const layouts = show?.stage_layouts?.length ? show.stage_layouts : [DEFAULT_STAGE_LAYOUT];
  const [layoutId, setLayoutId] = useState<number>(layouts[0].id);
  const saved = layouts.find((l) => l.id === layoutId) ?? layouts[0];
  // Local copy while dragging (saved on release).
  const [draft, setDraft] = useState<StageLayout | null>(null);
  const layout = draft ?? saved;
  const [sel, setSel] = useState<number | null>(null);
  const it = layout.items.find((i) => i.id === sel) ?? null;
  const canvas = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.closest("input, textarea, select")) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", k, true);
    return () => window.removeEventListener("keydown", k, true);
  }, [onClose]);

  const editLayout = (fn: (l: StageLayout) => void) =>
    editLayouts((ls) => {
      const l = ls.find((x) => x.id === layout.id) ?? ls[0];
      fn(l);
    });
  const editItem = (patch: Partial<StageItem>) =>
    editLayout((l) => {
      const x = l.items.find((i) => i.id === sel);
      if (x) Object.assign(x, patch);
    });

  /** Drag a box (move) or its corner (resize). */
  const startDrag = (e: React.PointerEvent, id: number, mode: "move" | "size") => {
    e.preventDefault();
    e.stopPropagation();
    setSel(id);
    const rect = canvas.current!.getBoundingClientRect();
    const start = layout.items.find((i) => i.id === id)!;
    const x0 = e.clientX;
    const y0 = e.clientY;
    let latest = layout;
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - x0) / rect.width;
      const dy = (ev.clientY - y0) / rect.height;
      const next =
        mode === "move"
          ? { x: snap(clamp(start.x + dx, 0, 1 - start.w)), y: snap(clamp(start.y + dy, 0, 1 - start.h)) }
          : { w: snap(clamp(start.w + dx, 0.04, 1 - start.x)), h: snap(clamp(start.h + dy, 0.03, 1 - start.y)) };
      latest = { ...layout, items: layout.items.map((i) => (i.id === id ? { ...i, ...next } : i)) };
      setDraft(latest);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      const moved = latest.items.find((i) => i.id === id)!;
      void editLayouts((ls) => {
        const l = ls.find((x) => x.id === latest.id) ?? ls[0];
        const target = l.items.find((i) => i.id === id);
        if (target) Object.assign(target, { x: moved.x, y: moved.y, w: moved.w, h: moved.h });
      }).then(() => setDraft(null));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const addBox = (kind: StageItem["kind"]) => {
    const id = Math.max(0, ...layout.items.map((i) => i.id)) + 1;
    const base = DEFAULT_STAGE_LAYOUT.items.find((i) => i.kind === kind);
    void editLayout((l) =>
      l.items.push({
        ...(base ?? { x: 0.3, y: 0.4, w: 0.4, h: 0.15, size: 5, color: "#ffffff", align: "left", bold: false, caption: false, fill: "" }),
        id,
        kind,
        visible: true,
        text: kind === "notes" ? "Notes for the band" : "",
        x: 0.3,
        y: 0.4,
        w: base?.w && base.w < 0.6 ? base.w : 0.4,
        h: base?.h && base.h < 0.3 ? base.h : 0.15,
      } as StageItem),
    ).then(() => setSel(id));
  };

  const newLayout = (copy: boolean) => {
    const ids = (show?.stage_layouts ?? [DEFAULT_STAGE_LAYOUT]).map((l) => l.id);
    const id = Math.max(0, ...ids) + 1;
    const src = copy ? layout : DEFAULT_STAGE_LAYOUT;
    void editLayouts((ls) => ls.push({ ...structuredClone(src), id, name: copy ? `${layout.name} copy` : `Layout ${id}` })).then(() => {
      setLayoutId(id);
      setSel(null);
    });
  };

  const sample = live ?? SAMPLE;
  const usedBy = (l: StageLayout) => screensOf(show as Show).filter((s) => s.kind === "stage" && stageLayoutFor(show, s.stage_layout).id === l.id);

  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="modal stage-editor" onMouseDown={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">Stage display</h3>
          <button className="icon" title="Close" onClick={onClose}>
            ✕
          </button>
        </header>
        <StageMessageBox />

        <div className="se-body">
          <aside className="se-layouts">
            <small className="muted">LAYOUTS</small>
            {layouts.map((l) => (
              <button key={l.id} className={`se-layout ${l.id === layout.id ? "on" : ""}`} onClick={() => (setLayoutId(l.id), setSel(null))}>
                <span className="ellipsis">{l.name}</span>
                <small className="muted">{usedBy(l).map((s) => s.name).join(", ")}</small>
              </button>
            ))}
            <div className="row wrap">
              <button className="small" onClick={() => newLayout(false)}>
                + New
              </button>
              <button className="small" onClick={() => newLayout(true)}>
                Duplicate
              </button>
            </div>
            <label className="se-field">
              Name
              <input value={layout.name} onChange={(e) => void editLayout((l) => void (l.name = e.target.value))} />
            </label>
            <label className="se-field">
              Background
              <input type="color" value={layout.background || "#000000"} onChange={(e) => void editLayout((l) => void (l.background = e.target.value))} />
            </label>
            <button
              className="small"
              disabled={layouts.length < 2}
              onClick={() =>
                void editLayouts((ls) => {
                  const i = ls.findIndex((x) => x.id === layout.id);
                  if (i >= 0) ls.splice(i, 1);
                }).then(() => setLayoutId(layouts.find((l) => l.id !== layout.id)!.id))
              }
            >
              Delete layout
            </button>
            <small className="muted">Choose which layout each stage screen uses in ⚙ Settings › Screens.</small>
          </aside>

          <div className="se-canvas-wrap">
            <div className="se-canvas" ref={canvas} onPointerDown={() => setSel(null)}>
              <StageView layout={layout} d={{ show, live: sample, layers: { ...layers, stage_message: layers.stage_message ?? (it?.kind === "message" ? "Message to stage" : null) }, songSince }} />
              {layout.items.map((i) => (
                <div
                  key={i.id}
                  className={`se-box ${sel === i.id ? "sel" : ""} ${i.visible ? "" : "hidden"}`}
                  style={{ left: `${i.x * 100}%`, top: `${i.y * 100}%`, width: `${i.w * 100}%`, height: `${i.h * 100}%` }}
                  onPointerDown={(e) => startDrag(e, i.id, "move")}
                  title={`${STAGE_KINDS.find((k) => k.kind === i.kind)?.label} — drag to move`}
                >
                  <span className="se-tag">{STAGE_KINDS.find((k) => k.kind === i.kind)?.label}</span>
                  <span className="se-handle" onPointerDown={(e) => startDrag(e, i.id, "size")} title="Drag to resize" />
                </div>
              ))}
            </div>
            <small className="muted">
              {live ? "Showing what's live now." : "Sample words — put a slide live to see real ones."} Drag a box to move it, its corner to resize. Click an empty
              spot to deselect.
            </small>
          </div>

          <aside className="se-inspector">
            <label className="se-field">
              Add a box
              <select value="" onChange={(e) => e.target.value && addBox(e.target.value as StageItem["kind"])}>
                <option value="">Choose…</option>
                {STAGE_KINDS.map((k) => (
                  <option key={k.kind} value={k.kind} title={k.hint}>
                    {k.label}
                  </option>
                ))}
              </select>
            </label>
            {it ? (
              <>
                <b>{STAGE_KINDS.find((k) => k.kind === it.kind)?.label}</b>
                <small className="muted">{STAGE_KINDS.find((k) => k.kind === it.kind)?.hint}</small>
                <label className="inline">
                  <input type="checkbox" checked={it.visible} onChange={(e) => void editItem({ visible: e.target.checked })} /> Show
                </label>
                <label className="inline">
                  <input type="checkbox" checked={it.caption} onChange={(e) => void editItem({ caption: e.target.checked })} /> Caption above
                </label>
                <label className="se-field">
                  Text size {it.size.toFixed(1)}
                  <input type="range" min={1.5} max={20} step={0.5} value={it.size} onChange={(e) => void editItem({ size: Number(e.target.value) })} />
                </label>
                <div className="row">
                  <label className="se-field">
                    Colour
                    <input type="color" value={it.color} onChange={(e) => void editItem({ color: e.target.value })} />
                  </label>
                  <label className="se-field">
                    Box
                    <input type="color" value={it.fill || "#000000"} onChange={(e) => void editItem({ fill: e.target.value })} />
                  </label>
                  {it.fill && (
                    <button className="small" onClick={() => void editItem({ fill: "" })} title="No box colour">
                      None
                    </button>
                  )}
                </div>
                <div className="seg small fill">
                  {(["left", "center", "right"] as const).map((a) => (
                    <button key={a} className={it.align === a ? "on" : ""} onClick={() => void editItem({ align: a })}>
                      {{ left: "Left", center: "Centre", right: "Right" }[a]}
                    </button>
                  ))}
                </div>
                <label className="inline">
                  <input type="checkbox" checked={it.bold} onChange={(e) => void editItem({ bold: e.target.checked })} /> Bold
                </label>
                {it.kind === "notes" && (
                  <label className="se-field">
                    Notes
                    <textarea value={it.text} onChange={(e) => void editItem({ text: e.target.value })} rows={4} />
                  </label>
                )}
                <button
                  className="small"
                  onClick={() =>
                    void editLayout((l) => void (l.items = l.items.filter((x) => x.id !== it.id))).then(() => setSel(null))
                  }
                >
                  Remove box
                </button>
              </>
            ) : (
              <small className="muted">Click a box on the preview to change it.</small>
            )}
          </aside>
        </div>
      </div>
    </div>
  );
}
