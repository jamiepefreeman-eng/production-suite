// DMX outputs (sACN, Art-Net, Enttec USB): used by Lighting › Setup › Outputs and ⚙ Settings › Outputs.
//
// Each output has an Edit dialog (name, on/off, universes, network adapter, protocol settings,
// refresh rate, test) and live status: packets per second, errors, and OTHER senders heard on the
// same universe — two sources on one universe is what makes lights flicker. Duplicate outputs are
// refused (the same universe sent twice to the same place).

import { useEffect, useState } from "react";
import { api } from "../bridge";
import { updateShow } from "../store";
import type { ArtNode, DmxOutput, DmxOutputConfig, DmxStatus, NetInterface, OutputConflict, SerialPortInfo, Show, SourceInfo, WhenDark } from "../types";

const base = { name: "", enabled: true, interface: null, refresh_hz: 40, send_on_change: false, when_dark: "auto" as const };

/** Conflicts the given outputs would have (mirrors suite_core::dmx::output_conflicts). */
export function conflictsOf(outs: DmxOutput[]): OutputConflict[] {
  const key = (o: DmxOutput) =>
    o.type === "art_net" ? `artnet:${o.artnet_universe}:${o.ip.trim()}` : o.type === "sacn" ? `sacn:${o.sacn_universe}:${(o.unicast_ip ?? "").trim()}` : `usb:${o.port}`;
  const res: OutputConflict[] = [];
  outs.forEach((a, i) =>
    outs.forEach((b, j) => {
      if (j <= i || !a.enabled || !b.enabled) return;
      if (key(a) === key(b))
        res.push({ a: i, b: j, blocking: true, message: `Outputs ${i + 1} and ${j + 1} both send ${describe(a)}. Receivers would flicker between them.` });
      else if (a.universe === b.universe && new Set([a.type, b.type]).size === 2 && [a.type, b.type].every((t) => t === "sacn" || t === "art_net"))
        res.push({ a: i, b: j, blocking: false, message: `Outputs ${i + 1} and ${j + 1} send show universe ${a.universe} as both sACN and Art-Net — a node listening to both may flip between them.` });
    }),
  );
  return res;
}

export function describe(o: DmxOutputConfig) {
  switch (o.type) {
    case "sacn":
      return `sACN ${o.sacn_universe} ${o.unicast_ip ? `→ ${o.unicast_ip}` : "(multicast)"}`;
    case "art_net":
      return `Art-Net ${portAddr(o.artnet_universe)} → ${o.ip}`;
    case "enttec_pro":
      return `Enttec Pro ${o.port}`;
    case "open_dmx":
      return `Open DMX ${o.port} (best effort)`;
  }
}

/** "Net 0 · Sub 0 · Uni 1 (port address 1)". */
export function portAddr(p: number) {
  return `Net ${(p >> 8) & 0x7f} · Sub ${(p >> 4) & 0xf} · Uni ${p & 0xf} (port address ${p})`;
}

const sourceLine = (s: SourceInfo) =>
  `${s.name || "(no name)"} — ${s.protocol === "sacn" ? `sACN ${s.universe}, priority ${s.priority}, CID ${s.id.slice(0, 8)}…` : `Art-Net port address ${s.universe},`} ${s.ip} · ${Math.round(s.packets_per_sec)}/s`;

const whoHasControl = (others: SourceInfo[]) => others.map((s) => s.name || s.ip).filter((v, i, a) => a.indexOf(v) === i).join(", ") || "another console";

export default function Outputs({ show }: { show: Show }) {
  const [ports, setPorts] = useState<SerialPortInfo[]>([]);
  const [ifaces, setIfaces] = useState<NetInterface[]>([]);
  const [status, setStatus] = useState<DmxStatus | null>(null);
  const [editing, setEditing] = useState<{ index: number | null; out: DmxOutput } | null>(null);

  const refreshPorts = () => {
    api.serialPorts().then(setPorts).catch(() => {});
    api.networkInterfaces().then(setIfaces).catch(() => {});
  };
  useEffect(refreshPorts, []);
  // Live status: packets/s, errors, other senders. Twice a second.
  useEffect(() => {
    const t = () => void api.dmxOutputStatus().then(setStatus).catch(() => {});
    t();
    const id = window.setInterval(t, 500);
    return () => window.clearInterval(id);
  }, []);

  const lan = ifaces.find((i) => !i.loopback);
  const firstPort = ports.find((p) => p.likely_dmx)?.name ?? ports[0]?.name ?? "";
  const nextUniverse = Math.max(0, ...show.dmx_outputs.map((o) => o.universe)) + 1;
  const outs = show.dmx_outputs;
  const conflicts = status?.conflicts ?? conflictsOf(outs);

  const save = (index: number | null, out: DmxOutput) =>
    updateShow((d) => {
      if (index === null) d.dmx_outputs.push(out);
      else d.dmx_outputs[index] = out;
    });

  return (
    <div className="outputs">
      <div className="card">
        <h3>DMX outputs</h3>
        <ul className="list dmx-outs">
          {outs.map((o, i) => {
            const st = status?.outputs.find((s) => s.index === i);
            const mine = conflicts.filter((c) => c.a === i || c.b === i);
            const others = st?.other_sources ?? [];
            const bad = !!st?.error || mine.some((c) => c.blocking && c.b === i);
            const quiet = !!st?.quiet;
            const dot = !o.enabled ? "off" : bad ? "bad" : quiet ? "idle" : others.length ? "warn" : st?.running ? "ok" : "bad";
            return (
              <li key={i} className={`dmx-out ${o.enabled ? "" : "disabled"}`}>
                <div className="row">
                  <span className={`dmx-dot ${dot}`} title={dot === "ok" ? "Sending" : dot === "off" ? "Disabled" : dot === "idle" ? "Quiet: nothing lit here" : "See below"} />
                  <span className="tag">U{o.universe}</span>
                  <span className="grow ellipsis">
                    <b>{o.name || describe(o)}</b>
                    {o.name && <span className="muted"> · {describe(o)}</span>}
                  </span>
                  <span className="muted small">{!o.enabled ? "disabled" : quiet ? "quiet" : `${st?.packets_per_sec ?? 0}/s`}</span>
                  <button className="small" onClick={() => setEditing({ index: i, out: structuredClone(o) })}>
                    Edit
                  </button>
                  <button
                    className="icon"
                    title={o.enabled ? "Disable" : "Enable"}
                    onClick={() => void updateShow((d) => void (d.dmx_outputs[i].enabled = !o.enabled))}
                  >
                    {o.enabled ? "⏸" : "▶"}
                  </button>
                  <button className="icon" title="Remove" onClick={() => void updateShow((d) => void d.dmx_outputs.splice(i, 1))}>
                    ✕
                  </button>
                </div>
                {st?.error && <div className="warn small">⚠ {st.error}</div>}
                {st?.warning && <div className="warn small">⚠ {st.warning}</div>}
                {mine.map((c, k) => (
                  <div key={k} className="warn small">
                    ⚠ {c.message}
                  </div>
                ))}
                {quiet && (
                  <div className="muted small">
                    Nothing is lit here, so this output has gone quiet and {whoHasControl(others)} has control. It starts sending again as
                    soon as you light something.
                  </div>
                )}
                {others.length > 0 && !quiet && (
                  <div className="warn small">
                    ⚠ Another console is also sending this universe. While both light things the lights jump between them. This output
                    goes quiet by itself when nothing is lit here — or pause it (⏸) while the other console runs the lights:
                    <ul>
                      {others.map((s) => (
                        <li key={s.id}>{sourceLine(s)}</li>
                      ))}
                    </ul>
                  </div>
                )}
              </li>
            );
          })}
          {outs.length === 0 && <li className="muted">No outputs — the lights won't receive anything. Add one below.</li>}
        </ul>
        <div className="row wrap">
          <button
            onClick={() =>
              setEditing({
                index: null,
                out: { ...base, type: "sacn", universe: nextUniverse, sacn_universe: nextUniverse, priority: 100, unicast_ip: null, source_name: "", sync_universe: 0 },
              })
            }
          >
            + sACN
          </button>
          <button
            onClick={() =>
              setEditing({
                index: null,
                out: { ...base, type: "art_net", ip: lan?.broadcast ?? "255.255.255.255", universe: nextUniverse, artnet_universe: nextUniverse - 1, interface: lan?.ip ?? null },
              })
            }
          >
            + Art-Net
          </button>
          <button disabled={!firstPort} onClick={() => setEditing({ index: null, out: { ...base, type: "enttec_pro", port: firstPort, universe: nextUniverse } })}>
            + Enttec DMX USB Pro
          </button>
          <button disabled={!firstPort} onClick={() => setEditing({ index: null, out: { ...base, type: "open_dmx", port: firstPort, universe: nextUniverse } })}>
            + Enttec Open DMX
          </button>
          <button onClick={refreshPorts}>Refresh</button>
        </div>
        {status?.errors.map((e, i) => (
          <div key={i} className="warn">
            ⚠ {e}
          </div>
        ))}
        {status && <small className="muted">This computer's sACN ID (CID): {status.cid}</small>}
      </div>
      <div className="card">
        <h3>USB serial devices</h3>
        {ports.length === 0 && <p className="muted">None found. Plug in the Enttec and press Refresh.</p>}
        <ul className="list compact">
          {ports.map((p) => (
            <li key={p.name}>
              {p.likely_dmx ? "🎛" : "·"} {p.name}{" "}
              <small>
                {p.product ?? ""} {p.serial ?? ""}
              </small>
            </li>
          ))}
        </ul>
        <p className="muted">The DMX USB Pro has its own timing chip and is the reliable choice. Open DMX relies on the computer for timing and may flicker.</p>
      </div>
      {editing && (
        <OutputEditor
          show={show}
          index={editing.index}
          initial={editing.out}
          ifaces={ifaces}
          ports={ports}
          status={editing.index === null ? undefined : status?.outputs.find((s) => s.index === editing.index)}
          testing={status?.testing === editing.index && editing.index !== null}
          onClose={() => {
            if (editing.index !== null) void api.dmxOutputTest(editing.index, null);
            setEditing(null);
          }}
          onSave={(o) => {
            void save(editing.index, o);
            setEditing(null);
          }}
        />
      )}
    </div>
  );
}

function OutputEditor({
  show,
  index,
  initial,
  ifaces,
  ports,
  status,
  testing,
  onClose,
  onSave,
}: {
  show: Show;
  index: number | null;
  initial: DmxOutput;
  ifaces: NetInterface[];
  ports: SerialPortInfo[];
  status?: { packets_per_sec: number; error: string | null; other_sources: SourceInfo[]; warning: string | null; quiet: boolean };
  testing: boolean;
  onClose: () => void;
  onSave: (o: DmxOutput) => void;
}) {
  const [o, setO] = useState<DmxOutput>(initial);
  const [nodes, setNodes] = useState<ArtNode[] | null>(null);
  const [polling, setPolling] = useState(false);
  const [pollErr, setPollErr] = useState<string | null>(null);
  const set = (patch: Partial<DmxOutput>) => setO((x) => ({ ...x, ...patch }) as DmxOutput);
  const net = o.type === "sacn" || o.type === "art_net";
  const iface = ifaces.find((i) => i.ip === o.interface);

  // Would saving create a duplicate?
  const after = index === null ? [...show.dmx_outputs, o] : show.dmx_outputs.map((x, i) => (i === index ? o : x));
  const me = index === null ? after.length - 1 : index;
  const problems = conflictsOf(after).filter((c) => c.a === me || c.b === me);
  const blocked = problems.some((c) => c.blocking);

  const discover = async () => {
    setPolling(true);
    setPollErr(null);
    try {
      setNodes(await api.artnetDiscover(o.interface));
    } catch (e) {
      setPollErr(String(e));
    } finally {
      setPolling(false);
    }
  };

  const num = (v: string, lo: number, hi: number) => Math.max(lo, Math.min(hi, Math.round(Number(v) || 0)));

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal dmx-edit" onClick={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">{index === null ? "Add output" : `Output ${index + 1}`}</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <div className="dmx-grid">
          <label>Name</label>
          <input value={o.name} placeholder={describe(o)} onChange={(e) => set({ name: e.target.value })} />
          <label>Enabled</label>
          <label className="inline">
            <input type="checkbox" checked={o.enabled} onChange={(e) => set({ enabled: e.target.checked })} /> send this output
          </label>
          <label>Show universe</label>
          <input type="number" min={1} max={64} value={o.universe} onChange={(e) => set({ universe: num(e.target.value, 1, 64) })} />

          {o.type === "sacn" && (
            <>
              <label>sACN universe</label>
              <input type="number" min={1} max={63999} value={o.sacn_universe} onChange={(e) => set({ sacn_universe: num(e.target.value, 1, 63999) })} />
              <label>Send to</label>
              <div className="row wrap">
                <label className="inline">
                  <input type="radio" checked={!o.unicast_ip} onChange={() => set({ unicast_ip: null })} /> Multicast (every node on the network)
                </label>
                <label className="inline">
                  <input type="radio" checked={o.unicast_ip !== null} onChange={() => set({ unicast_ip: o.unicast_ip ?? "" })} /> One node (unicast)
                </label>
                {o.unicast_ip !== null && <input placeholder="Node IP, e.g. 192.168.1.50" value={o.unicast_ip} onChange={(e) => set({ unicast_ip: e.target.value })} />}
              </div>
              <label>Priority</label>
              <div className="row">
                <input type="number" min={0} max={200} value={o.priority} onChange={(e) => set({ priority: num(e.target.value, 0, 200) })} />
                <small className="muted">100 is normal. The highest priority source wins at the node.</small>
              </div>
              <label>Source name</label>
              <input value={o.source_name} placeholder="Production Control" maxLength={63} onChange={(e) => set({ source_name: e.target.value })} />
              <label>Sync universe</label>
              <div className="row">
                <input type="number" min={0} max={63999} value={o.sync_universe} onChange={(e) => set({ sync_universe: num(e.target.value, 0, 63999) })} />
                <small className="muted">0 = off. Only if your nodes support E1.31 sync.</small>
              </div>
            </>
          )}

          {o.type === "art_net" && (
            <>
              <label>Send to</label>
              <div className="col">
                <div className="row wrap">
                  <select
                    value={o.ip === "255.255.255.255" ? "limited" : ifaces.some((i) => i.broadcast === o.ip) ? `b:${o.ip}` : "node"}
                    onChange={(e) => {
                      const v = e.target.value;
                      if (v === "limited") set({ ip: "255.255.255.255" });
                      else if (v.startsWith("b:")) set({ ip: v.slice(2) });
                      else set({ ip: "" });
                    }}
                  >
                    <option value="node">One node (its IP)</option>
                    {ifaces
                      .filter((i) => !i.loopback)
                      .map((i) => (
                        <option key={i.ip} value={`b:${i.broadcast}`}>
                          Broadcast on {i.name} ({i.broadcast})
                        </option>
                      ))}
                    <option value="limited">Broadcast everywhere (255.255.255.255)</option>
                  </select>
                  <input value={o.ip} placeholder="Node IP, e.g. 192.168.1.50" onChange={(e) => set({ ip: e.target.value })} />
                </div>
                {o.ip.startsWith("2.") || o.ip.startsWith("10.255") ? (
                  <small className="warn">This address only reaches nodes on a {o.ip.split(".")[0]}.x.x.x network. Most church networks are 192.168.x.x.</small>
                ) : null}
              </div>
              <label>Art-Net universe</label>
              <div className="col">
                <div className="row wrap">
                  {(["Net", "Sub-Net", "Universe"] as const).map((k, n) => {
                    const p = o.artnet_universe;
                    const parts = [(p >> 8) & 0x7f, (p >> 4) & 0xf, p & 0xf];
                    const max = [127, 15, 15][n];
                    return (
                      <label key={k} className="inline">
                        {k}
                        <input
                          type="number"
                          min={0}
                          max={max}
                          value={parts[n]}
                          onChange={(e) => {
                            parts[n] = num(e.target.value, 0, max);
                            set({ artnet_universe: (parts[0] << 8) | (parts[1] << 4) | parts[2] });
                          }}
                        />
                      </label>
                    );
                  })}
                  <label className="inline">
                    = port address
                    <input type="number" min={0} max={32767} value={o.artnet_universe} onChange={(e) => set({ artnet_universe: num(e.target.value, 0, 32767) })} />
                  </label>
                </div>
                <small className="muted">
                  Port address 0 is the first universe. Lightkey and many nodes call that “Universe 1”; some call it “Universe 0”. If the lights answer one universe off, this is why.
                </small>
              </div>
              <label>Find nodes</label>
              <div className="col">
                <div className="row">
                  <button onClick={() => void discover()} disabled={polling}>
                    {polling ? "Looking…" : "🔍 Discover Art-Net nodes"}
                  </button>
                  {pollErr && <span className="warn small">{pollErr}</span>}
                </div>
                {nodes && nodes.length === 0 && <small className="muted">No node answered. Check it's powered, on the same network, and that the right adapter is chosen.</small>}
                {nodes && nodes.length > 0 && (
                  <ul className="list compact dmx-nodes">
                    {nodes.map((n) => (
                      <li key={`${n.ip}-${n.bind_index}`}>
                        <span className="grow">
                          <b>{n.short_name || n.long_name || "Node"}</b> <span className="muted">{n.ip}</span>
                          <br />
                          <small className="muted">
                            {n.long_name} · outputs: {n.outputs.length ? n.outputs.map((p) => `port address ${p}`).join(", ") : "none listed"}
                          </small>
                        </span>
                        <button className="small" onClick={() => set({ ip: n.ip, artnet_universe: n.outputs[0] ?? o.artnet_universe })}>
                          Use
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </>
          )}

          {(o.type === "enttec_pro" || o.type === "open_dmx") && (
            <>
              <label>USB port</label>
              <select value={o.port} onChange={(e) => set({ port: e.target.value })}>
                {!ports.some((p) => p.name === o.port) && <option value={o.port}>{o.port} (not plugged in)</option>}
                {ports.map((p) => (
                  <option key={p.name} value={p.name}>
                    {p.name} {p.product ?? ""}
                  </option>
                ))}
              </select>
            </>
          )}

          {net && (
            <>
              <label>Network adapter</label>
              <div className="col">
                <select value={o.interface ?? ""} onChange={(e) => set({ interface: e.target.value || null })}>
                  <option value="">Automatic (the computer chooses)</option>
                  {o.interface && !iface && <option value={o.interface}>{o.interface} (not connected now)</option>}
                  {ifaces.map((i) => (
                    <option key={i.ip} value={i.ip}>
                      {i.name} — {i.ip}
                      {i.loopback ? " (this computer only)" : ""}
                    </option>
                  ))}
                </select>
                <small className="muted">Use the wired adapter on the lighting network. Multicast over Wi-Fi is often slow or dropped.</small>
              </div>
            </>
          )}

          <label>Refresh</label>
          <div className="row wrap">
            <input type="number" min={1} max={40} value={o.refresh_hz} onChange={(e) => set({ refresh_hz: num(e.target.value, 1, 40) })} />
            <span className="muted">times a second</span>
            <label className="inline">
              <input type="checkbox" checked={o.send_on_change} onChange={(e) => set({ send_on_change: e.target.checked })} /> only send when something changes (plus a keep-alive every second)
            </label>
          </div>

          {(o.type === "sacn" || o.type === "art_net") && (
            <>
              <label>When nothing is lit</label>
              <div>
                <select value={o.when_dark ?? "auto"} onChange={(e) => set({ when_dark: e.target.value as WhenDark })}>
                  <option value="auto">Hand over to another console if one is sending (recommended)</option>
                  <option value="quiet">Always go quiet (another console this app can't hear)</option>
                  <option value="keep_sending">Keep sending black</option>
                </select>
                <small className="muted" style={{ display: "block" }}>
                  Two consoles on one universe make the lights jump between them. When this app has every light off for 1.5 s it can stop
                  sending, so Lightkey (or a desk) keeps control. It starts again as soon as you light something. Keep sending if this is the
                  only console and your fixtures do something odd when DMX stops.
                </small>
              </div>
            </>
          )}
        </div>

        {index !== null && (
          <div className="dmx-live">
            <div className="row wrap">
              <b>Live</b>
              <span className="muted">{!status ? "not running" : status.quiet ? "quiet — nothing lit, another console has control" : `${status.packets_per_sec} packets/s`}</span>
              <span className="grow" />
              <button className={`small ${testing ? "on" : ""}`} onClick={() => void api.dmxOutputTest(index, testing ? null : "flash")} title="Channel 1 on/off every half second">
                Flash channel 1
              </button>
              <button className="small" onClick={() => void api.dmxOutputTest(index, "chase")} title="Each light on this universe at full, one after another">
                Chase the lights
              </button>
              {testing && (
                <button className="small" onClick={() => void api.dmxOutputTest(index, null)}>
                  Stop test
                </button>
              )}
            </div>
            <small className="muted">Tests use the saved settings — save first if you changed something.</small>
            {status?.error && <div className="warn small">⚠ Last error: {status.error}</div>}
            {status?.warning && <div className="warn small">⚠ {status.warning}</div>}
            {status && status.other_sources.length > 0 ? (
              <div className="warn small">
                Other consoles a receiver of this universe also hears:
                <ul>
                  {status.other_sources.map((s) => (
                    <li key={s.id}>{sourceLine(s)}</li>
                  ))}
                </ul>
              </div>
            ) : (
              status && <small className="muted">No other source heard on this universe.</small>
            )}
          </div>
        )}

        {problems.map((c, k) => (
          <div key={k} className="warn">
            ⚠ {c.message}
          </div>
        ))}
        <div className="row end">
          <button onClick={onClose}>Cancel</button>
          <button className="primary" disabled={blocked || (o.type === "art_net" && !o.ip.trim()) || (o.type === "sacn" && o.unicast_ip !== null && !o.unicast_ip.trim())} onClick={() => onSave(o)} title={blocked ? "This would send the same universe twice" : ""}>
            {index === null ? "Add" : "Save"}
          </button>
        </div>
      </div>
    </div>
  );
}
