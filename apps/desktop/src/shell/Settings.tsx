// ⚙ Settings: everything about this computer's setup in one place — screens (outputs + their themes and
// displays), views, inputs (video, MIDI, audio), outputs (DMX), audio (mixer, devices) and accounts.
// Uses only shared code (modules stay islands); "Open in …" buttons jump to a module for the rest.

import { useEffect, useState } from "react";
import { api, confirmDialog, type ModuleId } from "../shared/bridge";
import { listVideoInputs, type VideoInput } from "../shared/inputs";
import { DEFAULT_SCREENS, screensOf, toggleScreen, useScreenState } from "../shared/screens";
import DmxOutputs from "../shared/settings/DmxOutputs";
import MidiInputs from "../shared/settings/MidiInputs";
import { pushLog, updateShow, useEngine } from "../shared/store";
import type { AiStatus, AudioDevice, CcliFooter, MixerStatus, PcoStatus, ScreenKind, ScreenOutput, Show } from "../shared/types";

type Section = "screens" | "views" | "inputs" | "outputs" | "audio" | "accounts" | "about";
const SECTIONS: [Section, string, string][] = [
  ["screens", "🖥", "Screens"],
  ["views", "◧", "Views"],
  ["inputs", "⇥", "Inputs"],
  ["outputs", "⇤", "Outputs"],
  ["audio", "♪", "Audio"],
  ["accounts", "🔑", "Accounts & licences"],
  ["about", "ⓘ", "About"],
];

export default function Settings({ onClose, openModule }: { onClose: () => void; openModule: (m: ModuleId) => void }) {
  const { show } = useEngine();
  const [section, setSection] = useState<Section>(() => {
    try {
      return (localStorage.getItem("settings.section") as Section) || "screens";
    } catch {
      return "screens";
    }
  });
  const go = (s: Section) => {
    setSection(s);
    try {
      localStorage.setItem("settings.section", s);
    } catch {
      /* private mode */
    }
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !(e.target as HTMLElement)?.closest("input, textarea, select") && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  if (!show) return null;
  return (
    <div className="settings">
      <nav className="settings-nav">
        <h2>⚙ Settings</h2>
        {SECTIONS.map(([s, icon, label]) => (
          <button key={s} className={s === section ? "on" : ""} onClick={() => go(s)}>
            <span className="settings-icon">{icon}</span>
            {label}
          </button>
        ))}
        <span className="grow" />
        <button className="primary" onClick={onClose}>
          Done
        </button>
      </nav>
      <div className="settings-body">
        {section === "screens" && <Screens show={show} />}
        {section === "views" && <Views />}
        {section === "inputs" && <Inputs show={show} openModule={openModule} />}
        {section === "outputs" && (
          <>
            <h2>Outputs</h2>
            <p className="muted">Lighting data to your fixtures. (Presenter outputs are under Screens.)</p>
            <DmxOutputs show={show} />
          </>
        )}
        {section === "audio" && <Audio openModule={openModule} />}
        {section === "accounts" && <Accounts show={show} />}
        {section === "about" && <About />}
      </div>
    </div>
  );
}

// ─────────────────────────────────────────────── Screens

function Screens({ show }: { show: Show }) {
  const screens = screensOf(show);
  const { open, monitorOf, refresh } = useScreenState();
  const [monitors, setMonitors] = useState<{ index: number; name: string | null; width: number; height: number }[]>([]);
  useEffect(() => void api.monitors().then((m) => setMonitors(m ?? [])).catch(() => {}), []);
  /** Edit screens (saves the standard three into the show the first time). */
  const edit = (fn: (list: ScreenOutput[]) => void) =>
    updateShow((d) => {
      if (!d.screens?.length) d.screens = structuredClone(DEFAULT_SCREENS);
      fn(d.screens);
    });
  return (
    <>
      <h2>Screens</h2>
      <p className="muted">
        Each output the Presenter can open: projector, lobby TV, stage confidence monitor, livestream. Give each its own <b>theme</b> (e.g. bigger text on the
        lobby TV, lower-thirds on the stream) and choose which <b>display</b> it opens on — remembered on this computer.
      </p>
      <div className="settings-list">
        {screens.map((s) => {
          const on = open.includes(s.id);
          return (
            <div key={s.id} className="settings-row">
              <input className="settings-name" value={s.name} onChange={(e) => void edit((l) => void (l.find((x) => x.id === s.id)!.name = e.target.value))} />
              <select value={s.kind} onChange={(e) => void edit((l) => void (l.find((x) => x.id === s.id)!.kind = e.target.value as ScreenKind))} title="What this screen shows">
                <option value="audience">Audience (slides)</option>
                <option value="stage">Stage display (layout from Presenter › Stage)</option>
                <option value="stream">Stream (lower third, see-through)</option>
              </select>
              {s.kind !== "stage" ? (
                <select value={s.theme} onChange={(e) => void edit((l) => void (l.find((x) => x.id === s.id)!.theme = e.target.value))} title="Theme on this screen">
                  <option value="">Each presentation's own theme</option>
                  {show.themes.map((t) => (
                    <option key={t.name} value={t.name}>
                      Theme: {t.name}
                    </option>
                  ))}
                </select>
              ) : (
                <select
                  value={s.stage_layout ?? ""}
                  onChange={(e) => void edit((l) => void (l.find((x) => x.id === s.id)!.stage_layout = e.target.value ? Number(e.target.value) : null))}
                  title="Which stage layout this screen shows (edit layouts in Presenter › Stage)"
                >
                  <option value="">{show.stage_layouts?.length ? `Layout: ${show.stage_layouts[0].name} (first)` : "Layout: built-in"}</option>
                  {(show.stage_layouts ?? []).map((l) => (
                    <option key={l.id} value={l.id}>
                      Layout: {l.name}
                    </option>
                  ))}
                </select>
              )}
              <select
                value={monitorOf[String(s.id)] ?? ""}
                onChange={(e) => void api.setScreenMonitor(s.id, e.target.value === "" ? null : Number(e.target.value)).then(refresh)}
                title="Which display it opens on (this computer)"
              >
                <option value="">In a window</option>
                {monitors.map((m) => (
                  <option key={m.index} value={m.index}>
                    Display {m.index + 1} · {m.width}×{m.height}
                    {m.name ? ` · ${m.name}` : ""}
                  </option>
                ))}
              </select>
              <button className={on ? "on" : ""} onClick={() => void toggleScreen(s, monitorOf).then(refresh)}>
                {on ? "● Close" : "Open"}
              </button>
              <button
                className="icon"
                title="Remove this screen"
                disabled={screens.length <= 1}
                onClick={() => void confirmDialog(`Remove the screen “${s.name}”?`).then((yes) => yes && void edit((l) => l.splice(l.findIndex((x) => x.id === s.id), 1)))}
              >
                ✕
              </button>
            </div>
          );
        })}
      </div>
      <div className="row">
        <button
          onClick={() =>
            void edit((l) => {
              const id = Math.max(0, ...l.map((x) => x.id)) + 1;
              l.push({ id, name: `Screen ${id}`, kind: "audience", theme: "" });
            })
          }
        >
          + Add screen
        </button>
        <small className="muted">Themes are made in Presenter › ◐ Theme. Backgrounds start transparent — black on a projector, see-through on a stream.</small>
      </div>
    </>
  );
}

// ─────────────────────────────────────────────── Views

function Views() {
  const [mode, setMode] = useState(() => {
    try {
      return localStorage.getItem("lk-mode") ?? "program";
    } catch {
      return "program";
    }
  });
  return (
    <>
      <h2>Views</h2>
      <div className="card">
        <h3>Presenter</h3>
        <p className="muted">
          Drag the edges of the side columns and the bars between sections to resize them; ▾ folds a section; the toolbar's ◧ Library and ◨ Live hide a whole
          side.
        </p>
        <button
          onClick={() => {
            try {
              localStorage.removeItem("presenter.layout.v3");
            } catch {
              /* fine */
            }
            window.dispatchEvent(new Event("presenter-layout-reset"));
            pushLog("info", "Presenter layout reset");
          }}
        >
          Reset Presenter layout
        </button>
      </div>
      <div className="card">
        <h3>Lighting</h3>
        <label className="inline">
          Open Lighting in
          <select
            value={mode}
            onChange={(e) => {
              setMode(e.target.value);
              try {
                localStorage.setItem("lk-mode", e.target.value);
              } catch {
                /* fine */
              }
            }}
          >
            <option value="setup">⚙ Setup</option>
            <option value="program">✎ Program</option>
            <option value="show">▶ Show</option>
          </select>
        </label>
        <small className="muted"> Lighting remembers the last mode you used; this sets it now.</small>
      </div>
    </>
  );
}

// ─────────────────────────────────────────────── Inputs

function Inputs({ show, openModule }: { show: Show; openModule: (m: ModuleId) => void }) {
  const [found, setFound] = useState<VideoInput[] | null>(null);
  const [audio, setAudio] = useState<AudioDevice[] | null>(null);
  useEffect(() => void api.audioDevices().then((d) => setAudio((d ?? []).filter((x) => x.input_channels > 0))).catch(() => setAudio([])), []);
  const inputs = show.media.filter((m) => m.kind === "input");
  return (
    <>
      <h2>Inputs</h2>
      <div className="card">
        <h3>Video inputs (cameras, capture cards, NDI Webcam)</h3>
        <ul className="list">
          {inputs.map((m) => (
            <li key={m.id}>
              <span className="grow">◉ {m.name}</span>
              <button
                className="icon"
                title="Remove"
                onClick={() => void confirmDialog(`Remove the video input “${m.name}”?`).then((y) => y && void updateShow((d) => void (d.media = d.media.filter((x) => x.id !== m.id))))}
              >
                ✕
              </button>
            </li>
          ))}
          {inputs.length === 0 && <li className="muted">None yet.</li>}
        </ul>
        <div className="row wrap">
          <button
            onClick={() =>
              void listVideoInputs()
                .then(setFound)
                .catch((e) => pushLog("warn", String((e as Error).message ?? e)))
            }
          >
            Find cameras / capture cards…
          </button>
          {found?.map((d) => (
            <button
              key={d.deviceId}
              disabled={show.media.some((m) => m.kind === "input" && m.path === d.label)}
              onClick={() => void updateShow((x) => void x.media.push({ id: Math.max(0, ...x.media.map((m) => m.id)) + 1, name: d.label, path: d.label, kind: "input" }))}
            >
              + {d.label}
            </button>
          ))}
          {found && found.length === 0 && <span className="muted">None found — plug it in and try again.</span>}
        </div>
        <small className="muted">NDI: install the free NDI Tools and run “NDI Webcam” — it appears here as a camera.</small>
      </div>
      <div className="card">
        <h3>MIDI</h3>
        <MidiInputs />
        <small className="muted">
          Map controls in Lighting › ▶ Show › Arrange (🎹 Learn) and Presenter › Tools › MIDI (MultiTracks Playback / Loop Prime).
        </small>
      </div>
      <div className="card">
        <h3>Audio inputs</h3>
        <ul className="list">
          {audio?.map((d) => (
            <li key={`${d.host}-${d.name}`}>
              <span className="grow">
                {d.name} <small className="muted">· {d.input_channels} in · {d.host}</small>
              </span>
              {d.matches_mixer && <span className="tag">{d.matches_mixer}</span>}
              {d.is_default_input && <span className="tag">default</span>}
            </li>
          ))}
          {audio?.length === 0 && <li className="muted">No audio inputs found.</li>}
          {!audio && <li className="muted">Looking…</li>}
        </ul>
        <div className="row">
          <small className="muted grow">Lyric Follow listens to one of these (pick the lead vocal channel of the desk's USB feed).</small>
          <button onClick={() => openModule("presenter")}>Open Presenter › Follow</button>
        </div>
      </div>
    </>
  );
}

// ─────────────────────────────────────────────── Audio

function Audio({ openModule }: { openModule: (m: ModuleId) => void }) {
  const [mixer, setMixer] = useState<MixerStatus | null>(null);
  const [devices, setDevices] = useState<AudioDevice[] | null>(null);
  useEffect(() => {
    void api.mixerStatus().then(setMixer).catch(() => {});
    void api.audioDevices().then((d) => setDevices((d ?? []).filter((x) => x.output_channels > 0))).catch(() => setDevices([]));
  }, []);
  return (
    <>
      <h2>Audio</h2>
      <div className="card">
        <h3>Mixing desk</h3>
        <p>
          {mixer?.connected && mixer.config ? (
            <>
              <span className="pill live">Connected</span> {mixer.kinds.find((k) => k[0] === mixer.config!.kind)?.[1] ?? mixer.config.kind} at {mixer.config.ip}
            </>
          ) : (
            <span className="muted">Not connected.</span>
          )}
        </p>
        <button onClick={() => openModule("audio")}>Open Audio to connect / mix</button>
      </div>
      <div className="card">
        <h3>Audio outputs on this computer</h3>
        <ul className="list">
          {devices?.map((d) => (
            <li key={`${d.host}-${d.name}`}>
              <span className="grow">
                {d.name} <small className="muted">· {d.output_channels} out · {d.host}</small>
              </span>
              {d.is_default_output && <span className="tag">default</span>}
            </li>
          ))}
          {devices?.length === 0 && <li className="muted">No audio outputs found.</li>}
          {!devices && <li className="muted">Looking…</li>}
        </ul>
        <small className="muted">Audio cues from the media bin play through this computer's default output.</small>
      </div>
    </>
  );
}

// ─────────────────────────────────────────────── Accounts & licences

function Accounts({ show }: { show: Show }) {
  const [ai, setAi] = useState<AiStatus | null>(null);
  const [key, setKey] = useState("");
  const [pco, setPco] = useState<PcoStatus | null>(null);
  useEffect(() => {
    void api.aiStatus().then(setAi).catch(() => {});
    void api.pcoStatus().then(setPco).catch(() => {});
  }, []);
  const setCcli = (patch: Partial<Show["ccli"]>) => updateShow((d) => void (d.ccli = { ...d.ccli, ...patch }));
  return (
    <>
      <h2>Accounts & licences</h2>
      <div className="card">
        <h3>CCLI</h3>
        <div className="row wrap">
          <label className="inline">
            Licence #
            <input value={show.ccli.license} placeholder="e.g. 1234567" onChange={(e) => void setCcli({ license: e.target.value })} />
          </label>
          <label className="inline">
            Song notice
            <select value={show.ccli.footer} onChange={(e) => void setCcli({ footer: e.target.value as CcliFooter })}>
              <option value="first">on the first slide</option>
              <option value="last">on the last slide</option>
              <option value="all">on every slide</option>
              <option value="off">nowhere</option>
            </select>
          </label>
        </div>
        <small className="muted">The usage report is in Presenter › © CCLI.</small>
      </div>
      <div className="card">
        <h3>Planning Center</h3>
        <p>{pco?.signed_in ? <>Connected (Application ID {pco.app_id.slice(0, 6)}…)</> : <span className="muted">Not connected — connect from Presenter › Services › ⇣ PCO.</span>}</p>
        {pco?.signed_in && (
          <button
            onClick={() =>
              void api
                .pcoSignIn("", "")
                .then(() => api.pcoStatus())
                .then(setPco)
            }
          >
            Disconnect
          </button>
        )}
      </div>
      <div className="card">
        <h3>AI (Claude)</h3>
        <p className="muted">
          Optional: used by the Lighting scene builder's “Ask AI” and the Presenter's media search. Everything has an offline fallback.{" "}
          {ai?.has_api_key ? <b>Key saved.</b> : "No key yet."}
        </p>
        <div className="row">
          <input type="password" className="grow" placeholder={ai?.has_api_key ? "Saved — paste to replace" : "sk-ant-…"} value={key} onChange={(e) => setKey(e.target.value)} />
          <button
            className="primary"
            disabled={!key.trim()}
            onClick={async () => {
              await api.setApiKey(key).catch((e) => pushLog("warn", String(e)));
              setKey("");
              setAi(await api.aiStatus());
            }}
          >
            Save key
          </button>
        </div>
      </div>
    </>
  );
}

// ─────────────────────────────────────────────── About

function About() {
  const [version, setVersion] = useState("");
  useEffect(() => void api.appVersion().then(setVersion).catch(() => {}), []);
  return (
    <div className="settings-about">
      <img src="/brand/freeman-creative.png" alt="Freeman Creative" />
      <h2>Production Control {version && <small className="muted">v{version}</small>}</h2>
      <p className="muted about-tagline">created by Freeman Creative</p>
      <p className="muted">Presenter · Lighting · Audio · Visualizer — one engine.</p>
      <p className="muted">
        Fixture library from the Open Fixture Library (MIT) and QLC+ (Apache 2.0). Speech recognition by whisper.cpp (MIT).
      </p>
    </div>
  );
}
