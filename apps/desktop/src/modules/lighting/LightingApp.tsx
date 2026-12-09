import ListInput, { parseList } from "../../shared/ListInput";
import Inspector from "./Inspector";
import CueStrip from "./Cues";
import CueList from "./CueList";
import { toHex } from "./color";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { api, confirmDialog, on } from "../../shared/bridge";
import PatchView from "./PatchView";
import Stage3D from "./Stage3D";
import ShowPage from "./ShowPage";
import Outputs from "../../shared/settings/DmxOutputs";
import MidiSetup from "../../shared/settings/MidiInputs";
import MatchWheel, { MatchProgress } from "../../shared/MatchWheel";
import { matchStatus, requestMatching } from "../../shared/bgmatch";
import MatchSettingsPanel from "./MatchSettings";
import { pushLog, send, updateShow, useEngine } from "../../shared/store";
import type {
  AiStatus,
  FixtureVisual,
  Show,
} from "../../shared/types";

/** Setup = build the rig (layout, patch, outputs, MIDI); Program = make looks, cues and effects
 *  (lights can't be moved by accident); Show = just the buttons and faders for the service. */
type Mode = "setup" | "program" | "show";
type SetupTab = "stage" | "patch" | "positions" | "outputs" | "midi";

const remember = (k: string, v: string) => {
  try {
    localStorage.setItem(k, v);
  } catch {
    /* private mode */
  }
};
const recall = <T extends string>(k: string, ok: readonly T[], d: T): T => {
  try {
    const v = localStorage.getItem(k) as T | null;
    return v && ok.includes(v) ? v : d;
  } catch {
    return d;
  }
};

export default function LightingApp() {
  const [mode, setModeState] = useState<Mode>(() =>
    recall("lk-mode", ["setup", "program", "show"] as const, "program"),
  );
  const [tab, setTabState] = useState<SetupTab>(() =>
    recall(
      "lk-setup-tab",
      ["stage", "patch", "positions", "outputs", "midi"] as const,
      "stage",
    ),
  );
  const setMode = (m: Mode) => (setModeState(m), remember("lk-mode", m));
  const setTab = (t: SetupTab) => (setTabState(t), remember("lk-setup-tab", t));
  const { show } = useEngine();
  if (!show) return <div className="empty">Loading show…</div>;
  const view = mode === "setup" ? `setup-${tab}` : mode;
  return (
    <div className={`lighting view-${view}`}>
      <div className="lk-modebar">
        <div className="seg lk-modes">
          {(
            [
              [
                "setup",
                "⚙ Setup",
                "Patch, layout and moving lights, outputs, MIDI controllers",
              ],
              [
                "program",
                "✎ Program",
                "Build looks, record cues and effects — lights are locked in place",
              ],
              [
                "show",
                "▶ Show",
                "Just your buttons and faders for the service",
              ],
            ] as [Mode, string, string][]
          ).map(([m, label, title]) => (
            <button
              key={m}
              className={m === mode ? "on" : ""}
              onClick={() => setMode(m)}
              title={title}
            >
              {label}
            </button>
          ))}
        </div>
        {mode === "setup" && (
          <div className="seg small lk-setup-tabs">
            {(
              [
                ["stage", "Stage layout"],
                ["patch", "Patch"],
                ["positions", "Positions"],
                ["outputs", "Outputs"],
                ["midi", "MIDI"],
              ] as [SetupTab, string][]
            ).map(([t, l]) => (
              <button
                key={t}
                className={t === tab ? "on" : ""}
                onClick={() => setTab(t)}
              >
                {l}
              </button>
            ))}
          </div>
        )}
        <span className="grow" />
        <MatchProgress />
      </div>
      {mode === "program" && <Live show={show} mode="program" />}
      {mode === "show" && <ShowPage show={show} />}
      {mode === "setup" && tab === "stage" && <Live show={show} mode="setup" />}
      {mode === "setup" && tab === "patch" && <PatchView show={show} />}
      {mode === "setup" && tab === "positions" && <Positions show={show} />}
      {mode === "setup" && tab === "outputs" && <Outputs show={show} />}
      {mode === "setup" && tab === "midi" && <MidiSetup />}
    </div>
  );
}

// ─────────────────────────────────────────────── Live (Lightkey-style)
function Live({ show, mode }: { show: Show; mode: "setup" | "program" }) {
  const setup = mode === "setup";
  const { activeCue, programmer } = useEngine();
  const [sel, setSel] = useState<number[]>([]);
  const [cueListOpen, setCueListOpenState] = useState(() => recall("lk-cuelist", ["1", "0"] as const, "0") === "1");
  const setCueListOpen = (v: boolean) => (setCueListOpenState(v), remember("lk-cuelist", v ? "1" : "0"));
  const [visuals, setVisuals] = useState<Record<number, FixtureVisual>>({});
  const [view, setView] = useState<"plan" | "3d">(() =>
    localStorage.getItem("lk-view") === "3d" ? "3d" : "plan",
  );
  const changeView = (v: "plan" | "3d") => {
    setView(v);
    try {
      localStorage.setItem("lk-view", v);
    } catch {
      /* private mode */
    }
  };

  // What the rig is actually doing right now (20 Hz from the engine), for the stage plan.
  useEffect(
    () =>
      on("visualizer-frame", (f) => {
        if (f.source !== "internal") return;
        const m: Record<number, FixtureVisual> = {};
        for (const v of f.fixtures) m[v.id] = v;
        setVisuals(m);
      }),
    [],
  );

  const profileOf = (id: number) =>
    show.profiles.find(
      (p) => p.id === show.fixtures.find((f) => f.id === id)?.profile_id,
    );
  const click = (id: number, e: React.MouseEvent) => {
    if (e.shiftKey || e.metaKey || e.ctrlKey)
      setSel((s) => (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]));
    else setSel([id]);
  };

  return (
    <div className={`lk-live ${setup ? "setup" : ""} ${!setup && cueListOpen ? "with-cl" : ""}`}>
      {!setup && <SceneBuilder show={show} />}

      <aside className="lk-fixtures">
        <GroupsPanel show={show} sel={sel} setSel={setSel} />
        <h3>
          Fixtures
          <span className="grow" />
          <button
            className="link"
            onClick={() => setSel(show.fixtures.map((f) => f.id))}
          >
            all
          </button>
          <button className="link" onClick={() => setSel([])}>
            none
          </button>
        </h3>
        <ul className="lk-list fixtures">
          {show.fixtures.map((f) => {
            const v = visuals[f.id];
            return (
              <li
                key={f.id}
                className={`${sel.includes(f.id) ? "sel" : ""} ${programmer.fixtures[String(f.id)] ? "prog" : ""}`}
                title={programmer.fixtures[String(f.id)] ? "In the programmer" : undefined}
                onClick={(e) => click(f.id, e)}
              >
                <span
                  className="lk-dot"
                  style={{
                    background: v ? toHex(v.color) : "#000",
                    opacity: v ? 0.25 + 0.75 * v.intensity : 0.25,
                  }}
                />
                <span className="grow ellipsis">{f.name}</span>
                <small>{v ? Math.round(v.intensity * 100) : 0}%</small>
              </li>
            );
          })}
        </ul>
      </aside>

      <section className="lk-stage">
        <div className="lk-viewtoggle seg small">
          <button
            className={view === "plan" ? "on" : ""}
            onClick={() => changeView("plan")}
            title="Top-down plan: quick to read, drag lights to move"
          >
            Plan
          </button>
          <button
            className={view === "3d" ? "on" : ""}
            onClick={() => changeView("3d")}
            title="The Visualizer's 3D stage: move lights in height too"
          >
            3D
          </button>
        </div>
        {view === "plan" ? (
          <StagePlan
            show={show}
            visuals={visuals}
            sel={sel}
            onClick={click}
            onClear={() => setSel([])}
            locked={!setup}
          />
        ) : (
          <Stage3D show={show} sel={sel} setSel={setSel} locked={!setup} />
        )}
      </section>

      {setup ? (
        <SetupInspector show={show} sel={sel} />
      ) : (
        <Inspector
          show={show}
          sel={sel}
          setSel={setSel}
          programmer={programmer}
          profileOf={profileOf}
        />
      )}

      {!setup && (
        <CueStrip
          show={show}
          activeCue={activeCue}
          programmed={Object.keys(programmer.fixtures).length}
          sel={sel}
          cueListOpen={cueListOpen}
          onToggleCueList={() => setCueListOpen(!cueListOpen)}
        />
      )}
      {!setup && cueListOpen && (
        <div className="lk-live-cl">
          <CueList show={show} onClose={() => setCueListOpen(false)} />
        </div>
      )}
    </div>
  );
}

/** Groups: click to select, ✎ to edit (rename, other names, add / remove the selected lights). */
function GroupsPanel({
  show,
  sel,
  setSel,
}: {
  show: Show;
  sel: number[];
  setSel: (s: number[]) => void;
}) {
  const [editing, setEditing] = useState<number | null>(null);
  const edit = (gi: number, fn: (g: Show["groups"][number]) => void) =>
    updateShow((d) => void (d.groups[gi] && fn(d.groups[gi])));
  const newGroup = () => {
    let n = 1;
    while (show.groups.some((g) => g.name === `Group ${n}`)) n++;
    void updateShow(
      (d) =>
        void d.groups.push({
          name: `Group ${n}`,
          role: null,
          aliases: [],
          fixtures: [...sel],
        }),
    );
    setEditing(show.groups.length);
  };
  return (
    <>
      <h3>
        Groups
        <span className="grow" />
        <button
          className="link"
          onClick={newGroup}
          title={
            sel.length
              ? `New group from the ${sel.length} selected light(s)`
              : "New empty group"
          }
        >
          + new{sel.length ? ` (${sel.length})` : ""}
        </button>
      </h3>
      <ul className="lk-list">
        {show.groups.map((g, gi) => {
          const all =
            g.fixtures.length > 0 && g.fixtures.every((f) => sel.includes(f));
          return (
            <li
              key={gi}
              className={`lk-group ${all ? "sel" : ""} ${editing === gi ? "editing" : ""}`}
            >
              <div
                className="lk-group-row"
                onClick={(e) =>
                  e.shiftKey
                    ? setSel([...new Set([...sel, ...g.fixtures])])
                    : setSel(g.fixtures)
                }
              >
                <span className="grow ellipsis">{g.name}</span>
                <small>{g.fixtures.length}</small>
                <button
                  className="icon"
                  title="Edit group"
                  onClick={(e) => {
                    e.stopPropagation();
                    setEditing(editing === gi ? null : gi);
                  }}
                >
                  ✎
                </button>
              </div>
              {editing === gi && (
                <div
                  className="lk-group-edit"
                  onClick={(e) => e.stopPropagation()}
                >
                  <input
                    value={g.name}
                    onChange={(e) =>
                      void edit(gi, (x) => void (x.name = e.target.value))
                    }
                    placeholder="Group name"
                  />
                  <ListInput
                    value={g.aliases}
                    onChange={(list) => void edit(gi, (x) => void (x.aliases = list))}
                    placeholder="Other names, e.g. drums, kit lights"
                    title="The scene builder understands these names too — separate them with commas"
                  />
                  <div className="lk-group-btns">
                    <button
                      disabled={!sel.length}
                      onClick={() =>
                        edit(
                          gi,
                          (x) =>
                            void (x.fixtures = [
                              ...new Set([...x.fixtures, ...sel]),
                            ]),
                        )
                      }
                    >
                      + Add selected
                    </button>
                    <button
                      disabled={!sel.some((id) => g.fixtures.includes(id))}
                      onClick={() =>
                        edit(
                          gi,
                          (x) =>
                            void (x.fixtures = x.fixtures.filter(
                              (id) => !sel.includes(id),
                            )),
                        )
                      }
                    >
                      − Remove selected
                    </button>
                    <button
                      disabled={!sel.length}
                      onClick={() =>
                        edit(gi, (x) => void (x.fixtures = [...sel]))
                      }
                      title="Make the group exactly the selected lights"
                    >
                      = Selection
                    </button>
                    <button
                      onClick={() =>
                        void confirmDialog(
                          `Delete group “${g.name}”? The lights stay patched.`,
                        ).then((yes) => {
                          if (!yes) return;
                          setEditing(null);
                          void updateShow((d) => void d.groups.splice(gi, 1));
                        })
                      }
                    >
                      Delete
                    </button>
                  </div>
                </div>
              )}
            </li>
          );
        })}
        {show.groups.length === 0 && (
          <li className="muted">Select lights, then “+ new”.</li>
        )}
      </ul>
    </>
  );
}

function SceneBuilder({ show }: { show: Show }) {
  const { lastScene } = useEngine();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [engineUsed, setEngineUsed] = useState<string | null>(null);
  const [ai, setAi] = useState<AiStatus | null>(null);
  const [showResult, setShowResult] = useState(false);
  useEffect(() => {
    api
      .aiStatus()
      .then(setAi)
      .catch(() => {});
  }, []);

  const matching = useSyncExternalStore(matchStatus.subscribe, matchStatus.get);
  const matchOn = useEngine().matchBackground;
  const [matchSettings, setMatchSettings] = useState(false);

  const build = async (force: boolean) => {
    if (!text.trim()) return;
    // "match background [on back wall]" / "stop matching" go through the scene builder to the engine.
    setBusy(true);
    try {
      const r = await api.aiBuildScene(text, force);
      setEngineUsed(r.engine);
      setShowResult(true);
    } catch (e) {
      pushLog("warn", String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="lk-builder">
      <span className="lk-builder-icon" title="Describe a look in plain words">
        ✦
      </span>
      <input
        className="grow"
        value={text}
        placeholder="Describe a look… e.g. back wall rainbow chase, front wash at 75, movers circle centre stage slow"
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && build(e.shiftKey)}
      />
      <button
        className="primary"
        disabled={busy}
        onClick={() => build(false)}
        title="Enter"
      >
        Build
      </button>
      <button
        disabled={busy || !ai?.has_api_key}
        onClick={() => build(true)}
        title={
          ai?.has_api_key ? "Shift+Enter" : "Add an API key in AI settings"
        }
      >
        Ask AI
      </button>
      <ApiKey
        hasKey={!!ai?.has_api_key}
        onSaved={() => api.aiStatus().then(setAi)}
      />
      {matchOn ? (
        <button
          className="lk-match on"
          onClick={() => requestMatching(false)}
          title={`Lights are following the background (${matchOn.fixtures.length} lights, ${matchOn.fade_ms / 1000}s fades). Click to stop.`}
        >
          <MatchWheel size={16} />{" "}
          {matching.phase === "loading"
            ? "Opening background…"
            : matching.phase === "waiting"
              ? "Waiting for a background"
              : "Matching background"}{" "}
          · Stop
        </button>
      ) : (
        <button
          className="lk-match"
          onClick={() => requestMatching(true)}
          title="Lights follow the colours and movement of the background on screen. Type “match background on back wall” for one group."
        >
          Match background
        </button>
      )}
      <button className="icon" onClick={() => setMatchSettings(true)} title="Which lights follow the background, and the fade time">
        ⚙
      </button>
      {matchSettings && <MatchSettingsPanel show={show} onClose={() => setMatchSettings(false)} />}
      {showResult && lastScene && (
        <div
          className="lk-scene-result"
          onClick={() => setShowResult(false)}
          title="Click to hide"
        >
          {engineUsed && <span className="tag">{engineUsed}</span>}
          {lastScene.applied.map((a, i) => (
            <span key={i} className="ok">
              ✓ {a}
            </span>
          ))}
          {lastScene.issues.map((a, i) => (
            <span key={i} className="warn">
              ⚠ {a}
            </span>
          ))}
          {lastScene.unknown.map((a, i) => (
            <span key={i} className="muted">
              ? “{a}”
            </span>
          ))}
        </div>
      )}
    </section>
  );
}

let planJustDragged = false;

/** Top-down plan of the stage: each fixture drawn where it hangs, in its live colour. */
function StagePlan({
  show,
  visuals,
  sel,
  onClick,
  onClear,
  locked,
}: {
  show: Show;
  visuals: Record<number, FixtureVisual>;
  sel: number[];
  onClick: (id: number, e: React.MouseEvent) => void;
  onClear: () => void;
  /** Program mode: lights can be selected but not dragged. */
  locked: boolean;
}) {
  const plan = useRef<HTMLDivElement>(null);
  // While dragging: which lights, how far (metres), and the scale frozen at the start.
  const [drag, setDrag] = useState<{
    ids: number[];
    dx: number;
    dz: number;
    b: [number, number, number, number];
  } | null>(null);
  const { width, depth } = show.stage;
  // Scenery as seen from above: hidden items and the built-in stage (drawn by the plan itself) left out;
  // a split model shows the footprint of its pieces.
  const planScenery = show.scenery
    .filter((s) => s.visible !== false && s.kind !== "default_stage")
    .map((s) => {
      const parts = (s.parts ?? []).filter((p) => !p.deleted && p.visible);
      if (s.kind !== "model" || !parts.length) return s;
      const x0 = Math.min(...parts.map((p) => p.min[0])), x1 = Math.max(...parts.map((p) => p.max[0]));
      const z0 = Math.min(...parts.map((p) => p.min[2])), z1 = Math.max(...parts.map((p) => p.max[2]));
      return { ...s, size: [(x1 - x0) * s.size[0], s.size[1], (z1 - z0) * s.size[2]] as [number, number, number], color: "#3f3f4680" };
    });
  // Front-of-house fixtures can sit beyond the stage edge: fit everything.
  const xs = [
    ...show.fixtures.map((f) => f.position[0]),
    ...planScenery.flatMap((s) => [
      s.position[0] - s.size[0] / 2,
      s.position[0] + s.size[0] / 2,
    ]),
  ];
  const zs = [
    ...show.fixtures.map((f) => f.position[2]),
    ...planScenery.map((s) => s.position[2]),
  ];
  const [minX, maxX, minZ, maxZ] = drag?.b ?? [
    Math.min(-width / 2, ...xs) - 0.8,
    Math.max(width / 2, ...xs) + 0.8,
    Math.min(-depth / 2, ...zs) - 0.8,
    Math.max(depth / 2, ...zs) + 0.8,
  ];
  const posOf = (f: Show["fixtures"][number]) =>
    drag?.ids.includes(f.id)
      ? ([f.position[0] + drag.dx, f.position[2] + drag.dz] as const)
      : ([f.position[0], f.position[2]] as const);

  /** Drag a light (or all selected lights) around the plan; the Visualizer moves with it. */
  const startMove = (e: React.PointerEvent, f: Show["fixtures"][number]) => {
    if (locked || e.button !== 0 || !plan.current) return;
    const ids = sel.includes(f.id) && sel.length > 1 ? sel : [f.id];
    const r = plan.current.getBoundingClientRect();
    const b: [number, number, number, number] = [minX, maxX, minZ, maxZ];
    const mx = (b[1] - b[0]) / r.width;
    const mz = (b[3] - b[2]) / r.height;
    const x0 = e.clientX;
    const y0 = e.clientY;
    let moved = false;
    const snap = (v: number) => Math.round(v * 20) / 20; // 5 cm
    const move = (ev: PointerEvent) => {
      if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 4) return;
      moved = true;
      setDrag({
        ids,
        dx: snap((ev.clientX - x0) * mx),
        dz: snap((ev.clientY - y0) * mz),
        b,
      });
    };
    const up = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      setDrag(null);
      if (!moved) return;
      planJustDragged = true;
      setTimeout(() => (planJustDragged = false), 0);
      const dx = snap((ev.clientX - x0) * mx);
      const dz = snap((ev.clientY - y0) * mz);
      for (const id of ids) {
        const fx = show.fixtures.find((x) => x.id === id);
        if (fx)
          void send({
            type: "move_fixture",
            fixture: id,
            position: [
              fx.position[0] + dx,
              fx.position[1],
              fx.position[2] + dz,
            ],
            rotation: fx.rotation,
          });
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const px = (x: number) => ((x - minX) / (maxX - minX)) * 100;
  const pz = (z: number) => ((z - minZ) / (maxZ - minZ)) * 100;

  return (
    <div
      className="lk-plan"
      ref={plan}
      onClick={(e) => e.target === e.currentTarget && onClear()}
    >
      <div
        className="lk-plan-stage"
        style={{
          left: `${px(-width / 2)}%`,
          width: `${px(width / 2) - px(-width / 2)}%`,
          top: `${pz(-depth / 2)}%`,
          height: `${pz(depth / 2) - pz(-depth / 2)}%`,
        }}
      >
        <span>Stage</span>
      </div>
      {planScenery.map((s) => {
        // Top-down footprint: width along its own X, thickness along Z, turned by its Y rotation.
        const w = (s.size[0] / (maxX - minX)) * 100;
        const t = (Math.max(0.12, s.size[2]) / (maxZ - minZ)) * 100;
        return (
          <div
            key={`sc-${s.id}`}
            className={`lk-scenery ${s.kind}`}
            title={s.name}
            style={{
              left: `${px(s.position[0]) - w / 2}%`,
              top: `${pz(s.position[2]) - t / 2}%`,
              width: `${w}%`,
              height: `${t}%`,
              minHeight: 4,
              background: s.color,
              transform: `rotate(${-s.rotation[1]}deg)`,
            }}
          >
            <span>{s.name}</span>
          </div>
        );
      })}
      <div className="lk-plan-audience" style={{ top: `${pz(depth / 2)}%` }}>
        Audience
      </div>
      {show.fixtures.map((f) => {
        const v = visuals[f.id];
        const on = v && v.intensity > 0.01;
        const hex = v ? toHex(v.color) : "#000000";
        return (
          <button
            key={f.id}
            className={`lk-fixture ${sel.includes(f.id) ? "sel" : ""} ${on ? "on" : ""}`}
            onPointerDown={(e) => startMove(e, f)}
            style={{
              left: `${px(posOf(f)[0])}%`,
              top: `${pz(posOf(f)[1])}%`,
              ["--c" as string]: hex,
              ["--i" as string]: v ? v.intensity : 0,
            }}
            title={`${f.name} — ${v ? Math.round(v.intensity * 100) : 0}%`}
            onClick={(e) => {
              e.stopPropagation();
              if (!planJustDragged) onClick(f.id, e);
            }}
          >
            <span className="lk-fixture-glow" />
            <span className="lk-fixture-name">{f.name}</span>
          </button>
        );
      })}
      <small className="lk-plan-hint">
        {locked
          ? "Click to select · Shift-click to add · lights are locked here — move them in ⚙ Setup"
          : "Click to select · Shift-click to add · drag to move (moves in the Visualizer too)"}
      </small>
    </div>
  );
}

function ApiKey({ hasKey, onSaved }: { hasKey: boolean; onSaved: () => void }) {
  const [open, setOpen] = useState(false);
  const [key, setKey] = useState("");
  return (
    <span className="lk-ai-settings">
      <button
        className="icon"
        title={hasKey ? "AI: key saved" : "AI settings (optional API key)"}
        onClick={() => setOpen(!open)}
      >
        ⚙
      </button>
      {open && (
        <div className="popover">
          <label>
            Anthropic API key (optional; the offline parser works without it)
          </label>
          <div className="row">
            <input
              type="password"
              className="grow"
              placeholder={hasKey ? "Saved — paste to replace" : "sk-ant-…"}
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
            <button
              className="primary"
              disabled={!key.trim()}
              onClick={async () => {
                await api
                  .setApiKey(key)
                  .catch((e) => pushLog("warn", String(e)));
                setOpen(false);
                setKey("");
                onSaved();
              }}
            >
              Save
            </button>
          </div>
        </div>
      )}
    </span>
  );
}

// ─────────────────────────────────────────────── Positions
function Positions({ show }: { show: Show }) {
  const movers = show.fixtures.filter((f) => {
    const p = show.profiles.find((x) => x.id === f.profile_id);
    return p?.channels.some((c) => c.attr === "pan");
  });
  const [sel, setSel] = useState<number[]>(movers.map((m) => m.id));
  const [pan, setPan] = useState(50);
  const [tilt, setTilt] = useState(50);
  const [name, setName] = useState("");
  const [aliases, setAliases] = useState("");

  const push = (p: number, t: number) =>
    send({
      type: "set_fixture_state",
      fixtures: sel,
      state: { pan: p / 100, tilt: t / 100, intensity: 1 },
    });

  return (
    <div className="positions">
      <div className="card">
        <h3>Focus movers</h3>
        <div className="row wrap">
          {movers.map((m) => (
            <label key={m.id} className="inline">
              <input
                type="checkbox"
                checked={sel.includes(m.id)}
                onChange={(e) =>
                  setSel(
                    e.target.checked
                      ? [...sel, m.id]
                      : sel.filter((x) => x !== m.id),
                  )
                }
              />
              {m.name}
            </label>
          ))}
        </div>
        <label>Pan {pan}%</label>
        <input
          type="range"
          min={0}
          max={100}
          step={0.5}
          value={pan}
          onChange={(e) => {
            setPan(Number(e.target.value));
            void push(Number(e.target.value), tilt);
          }}
        />
        <label>Tilt {tilt}%</label>
        <input
          type="range"
          min={0}
          max={100}
          step={0.5}
          value={tilt}
          onChange={(e) => {
            setTilt(Number(e.target.value));
            void push(pan, Number(e.target.value));
          }}
        />
        <p className="muted">
          Tip: open the Visualizer (or watch the stage) while focusing. Do one
          mover at a time for accurate presets.
        </p>
        <div className="row">
          <input
            placeholder="Preset name e.g. Centre Stage"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <input
            className="grow"
            placeholder="Other names, comma separated (optional)"
            value={aliases}
            onChange={(e) => setAliases(e.target.value)}
          />
          <button
            className="primary"
            disabled={!name.trim()}
            onClick={() => {
              void send({ type: "record_position", name: name.trim(), aliases: parseList(aliases) });
              setName("");
              setAliases("");
            }}
          >
            Store position
          </button>
        </div>
      </div>
      <div className="card">
        <h3>Stored positions</h3>
        {show.positions.map((p, pi) => (
          <div key={p.name} className="row">
            <strong className="group-name">{p.name}</strong>
            <small>{p.values.length} fixtures</small>
            <ListInput
              className="grow"
              placeholder="Other names, e.g. pulpit, preacher"
              value={p.aliases}
              onChange={(list) => void updateShow((d) => void (d.positions[pi].aliases = list))}
            />
            <button
              onClick={() =>
                send({ type: "apply_text", text: `movers ${p.name}` })
              }
            >
              Recall
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}

// ─────────────────────────────────────────────── Outputs

// ─────────────────────────────────────────────── Setup: where the lights are

/** Number box that keeps what you type ("2.", "-0.") while focused (re-formatting swallows decimals). */
function Num({
  value,
  step,
  onChange,
}: {
  value: number;
  step: number;
  onChange: (v: number) => void;
}) {
  const [text, setText] = useState(String(Number(value.toFixed(2))));
  const [focused, setFocused] = useState(false);
  useEffect(() => {
    if (!focused) setText(String(Number(value.toFixed(2))));
  }, [value, focused]);
  return (
    <input
      type="number"
      step={step}
      value={text}
      onFocus={() => setFocused(true)}
      onBlur={() => setFocused(false)}
      onChange={(e) => {
        setText(e.target.value);
        const n = Number(e.target.value);
        if (e.target.value.trim() !== "" && Number.isFinite(n)) onChange(n);
      }}
    />
  );
}

function SetupInspector({ show, sel }: { show: Show; sel: number[] }) {
  const fx = show.fixtures.filter((f) => sel.includes(f.id));
  type V3 = [number, number, number];
  const move = (f: Show["fixtures"][number], position: V3, rotation: V3) =>
    send({ type: "move_fixture", fixture: f.id, position, rotation });
  const setAll = (which: "position" | "rotation", axis: number, v: number) =>
    fx.forEach((f) => {
      const p = [...f.position] as V3;
      const r = [...f.rotation] as V3;
      (which === "position" ? p : r)[axis] = v;
      void move(f, p, r);
    });
  const same = (vals: number[]) =>
    vals.every((v) => Math.abs(v - vals[0]) < 1e-6);
  return (
    <aside className="lk-inspector">
      <h3>Stage layout</h3>
      {fx.length === 0 ? (
        <p className="muted">
          Select lights on the plan (or in 3D) and drag them where they hang.
          Shift-click to move several together. Type exact positions here.
          <br />
          <br />
          Lights are locked in ✎ Program and ▶ Show so nothing moves by accident
          while you build cues.
        </p>
      ) : (
        <>
          <p className="muted">
            {fx.length === 1
              ? fx[0].name
              : `${fx.length} lights — boxes set all of them`}
          </p>
          {(["position", "rotation"] as const).map((which) => (
            <div key={which}>
              <label className="muted">
                {which === "position"
                  ? "Position (m) — X across, Y height, Z toward audience"
                  : "Rotation (°)"}
              </label>
              <div className="lk-xyz">
                {["X", "Y", "Z"].map((a, axis) => {
                  const vals = fx.map((f) => f[which][axis]);
                  return (
                    <label key={a} className="inline">
                      {a}
                      {same(vals) ? (
                        <Num
                          value={vals[0]}
                          step={which === "position" ? 0.1 : 5}
                          onChange={(v) => setAll(which, axis, v)}
                        />
                      ) : (
                        <input
                          type="number"
                          placeholder="mixed"
                          onChange={(e) =>
                            e.target.value !== "" &&
                            setAll(which, axis, Number(e.target.value))
                          }
                        />
                      )}
                    </label>
                  );
                })}
              </div>
            </div>
          ))}
          {fx.length > 1 && (
            <button
              title="Even gaps left to right between the outermost two"
              onClick={() => {
                const sorted = [...fx].sort(
                  (a, b) => a.position[0] - b.position[0],
                );
                const lo = sorted[0].position[0];
                const hi = sorted[sorted.length - 1].position[0];
                sorted.forEach(
                  (f, i) =>
                    void move(
                      f,
                      [
                        Math.round(
                          (lo + ((hi - lo) * i) / (sorted.length - 1)) * 100,
                        ) / 100,
                        f.position[1],
                        f.position[2],
                      ],
                      f.rotation,
                    ),
                );
              }}
            >
              ↔ Spread evenly
            </button>
          )}
        </>
      )}
    </aside>
  );
}

/** "♩ 72" on a cue tile: firing the cue sets the master tempo. Click to edit (empty = none). */
