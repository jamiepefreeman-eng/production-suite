// Audio views beyond the channel strip: sends on faders (per mix bus), DCAs + mute groups,
// and the FX rack. Everything works from `Capabilities` so a desk only shows what it really has;
// anything missing shows its one-line reason instead of a control that would do nothing.

import { useEffect, useState } from "react";
import type { Capabilities, FxParamInfo, MixParam, MixQuery } from "../../shared/types";
import { faderToDb } from "./dsp";
import { busOf, dcaOf, fmtFx, fxNorm, fxOf, fxValue, sendOf, untested, why, type DeskState } from "./desk";
import { LedMeter } from "./meters";

export interface DeskProps {
  caps: Capabilities;
  desk: DeskState;
  connected: boolean;
  /** Input channels shown. */
  count: number;
  chName: (n: number) => string;
  setMix: (p: MixParam) => void;
  query: (q: MixQuery) => void;
  meters: boolean;
}

const fmtDb = (db: number | null) => (db === null ? "-∞" : `${db > 0 ? "+" : ""}${db.toFixed(1)}`);
const range = (n: number) => Array.from({ length: n }, (_, i) => i + 1);

const remember = (key: string, fallback: number): number => {
  try {
    return Number(localStorage.getItem(key)) || fallback;
  } catch {
    return fallback;
  }
};
const store = (key: string, v: number) => {
  try {
    localStorage.setItem(key, String(v));
  } catch {
    /* private window */
  }
};

export function Untested({ caps, feature }: { caps: Capabilities; feature: string }) {
  if (!untested(caps, feature)) return null;
  return (
    <span className="pill au-untested" title="Built from the desk's published protocol, not yet checked on a real desk. Tell Claude what happens on yours.">
      untested
    </span>
  );
}

export function Unavailable({ reason, children }: { reason: string | null; children?: React.ReactNode }) {
  return (
    <div className="au-unavailable">
      <p>{reason ?? "This desk doesn't offer this over its remote protocol."}</p>
      {children}
    </div>
  );
}

function VFader({ value, disabled, onChange }: { value: number; disabled?: boolean; onChange: (v: number) => void }) {
  return (
    <div className="vfader-wrap">
      <input type="range" className="vfader" min={0} max={1} step={0.005} value={value} disabled={disabled} onChange={(e) => onChange(Number(e.target.value))} />
    </div>
  );
}

/** Text box that sends on blur / Enter (desk names are 12 characters max). */
function NameInput({ value, placeholder, disabled, onCommit }: { value: string; placeholder: string; disabled?: boolean; onCommit: (v: string) => void }) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <input
      className="au-name-input"
      value={v}
      maxLength={12}
      placeholder={placeholder}
      disabled={disabled}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => v !== value && onCommit(v)}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
}

/** Horizontal level slider (fader law) with dB readout. */
function Level({ label, value, disabled, onChange }: { label: string; value: number; disabled?: boolean; onChange: (v: number) => void }) {
  return (
    <label className="au-param compact">
      <span className="ellipsis">{label}</span>
      <input type="range" min={0} max={1} step={0.005} value={value} disabled={disabled} onChange={(e) => onChange(Number(e.target.value))} />
      <b>{fmtDb(faderToDb(value))}</b>
    </label>
  );
}

// ─────────────────────────────────────────────── Sends on faders

export function SendsView({ caps, desk, connected, count, chName, setMix, query, meters }: DeskProps) {
  const [bus, setBusRaw] = useState(() => Math.min(remember("audio.sends.bus", 1), Math.max(1, caps.aux_buses)));
  const setBus = (n: number) => {
    setBusRaw(n);
    store("audio.sends.bus", n);
  };
  useEffect(() => {
    if (connected && caps.aux_buses) query({ scope: "bus", bus });
  }, [bus, connected, caps.aux_buses]);
  if (!caps.aux_buses) return <Unavailable reason={why(caps, "sends")} />;
  const b = busOf(desk, bus);
  const feedsFx = Object.entries(desk.fx).find(([, f]) => caps.fx_send === "via_bus" && f.source === bus)?.[0];
  const sendOnWhy = why(caps, "send_on");

  return (
    <div className="au-sends">
      <div className="au-bus-tabs">
        {range(caps.aux_buses).map((n) => (
          <button key={n} className={n === bus ? "on" : ""} onClick={() => setBus(n)} title={`Mix bus ${n}`}>
            <small className="muted">{n}</small> {busOf(desk, n).name || `Bus ${n}`}
          </button>
        ))}
      </div>
      <div className="au-sends-head">
        <b>Sends on faders</b>
        <span className="muted">
          Each fader below is that channel's send to <b>{b.name || `Bus ${bus}`}</b>
          {feedsFx ? ` (this bus feeds FX ${feedsFx})` : ""}.
        </span>
        <Untested caps={caps} feature="sends" />
        <div className="grow" />
        {caps.bus_to_main && (
          <button
            className={`au-toggle ${b.toMain ? "on" : ""}`}
            disabled={!connected}
            title="Send this bus to the main LR as well — that makes it a subgroup (use post-fader sends)."
            onClick={() => setMix({ param: "bus_to_main", bus, on: !b.toMain })}
          >
            <span className="led" />
            To main LR (subgroup)
          </button>
        )}
      </div>
      {caps.groups === 0 && why(caps, "groups") && caps.bus_to_main && <small className="muted au-note">{why(caps, "groups")}</small>}
      {sendOnWhy && <small className="muted au-note">{sendOnWhy}</small>}
      <div className="au-strips">
        <div className="au-strip main first" title="The bus master (what the wedge / in-ear / FX receives)">
          <div className="au-strip-name">
            <NameInput value={b.name} placeholder={`Bus ${bus}`} disabled={!connected || !caps.names} onCommit={(name) => setMix({ param: "bus_name", bus, name })} />
          </div>
          <button className={`au-mute ${b.muted ? "on" : ""}`} disabled={!connected} onClick={() => setMix({ param: "bus_mute", bus, muted: !b.muted })}>
            MUTE
          </button>
          <div className="au-fader-area">
            <VFader value={b.fader} disabled={!connected} onChange={(level) => setMix({ param: "bus_fader", bus, level })} />
          </div>
          <div className="au-db">{fmtDb(faderToDb(b.fader))}</div>
        </div>
        {range(count).map((c) => {
          const s = sendOf(desk, c, bus);
          return (
            <div key={c} className={`au-strip ${caps.send_on_switch && !s.on ? "muted-ch" : ""}`}>
              <div className="au-strip-name">
                <span className="num">{c}</span>
                <span className="ellipsis">{chName(c)}</span>
              </div>
              {caps.send_on_switch && (
                <button className={`au-mute send ${s.on ? "on" : ""}`} disabled={!connected} onClick={() => setMix({ param: "send_on", channel: c, bus, on: !s.on })}>
                  {s.on ? "ON" : "OFF"}
                </button>
              )}
              <div className="au-fader-area">
                {meters && <LedMeter channel={c} />}
                <VFader value={s.level} disabled={!connected} onChange={(level) => setMix({ param: "send_level", channel: c, bus, level })} />
              </div>
              <div className="au-db">{fmtDb(faderToDb(s.level))}</div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

// ─────────────────────────────────────────────── DCAs, mute groups, groups

export function DcaView({ caps, desk, connected, count, chName, setMix, query }: DeskProps) {
  useEffect(() => {
    if (connected && (caps.dcas || caps.mute_groups)) query({ scope: "dcas" });
  }, [connected]);
  if (!caps.dcas && !caps.mute_groups) return <Unavailable reason={why(caps, "dca")} />;
  const assignWhy = why(caps, "dca_assign");
  const canAssign = !assignWhy && caps.dcas > 0;
  const toggleBit = (mask: number, bit: number) => mask ^ (1 << bit);

  return (
    <div className="au-dcas">
      {caps.dcas > 0 && (
        <section>
          <div className="au-sends-head">
            <b>DCAs</b>
            <span className="muted">A DCA fader moves every channel assigned to it, without changing their own faders.</span>
            <Untested caps={caps} feature="dca" />
          </div>
          <div className="au-strips dca">
            {range(caps.dcas).map((n) => {
              const d = dcaOf(desk, n);
              const members = range(count).filter((c) => ((desk.dcaMask[c] ?? 0) >> (n - 1)) & 1);
              return (
                <div key={n} className={`au-strip dca ${d.muted ? "muted-ch" : ""}`}>
                  <div className="au-strip-name">
                    <span className="num">DCA {n}</span>
                    <NameInput value={d.name} placeholder={`DCA ${n}`} disabled={!connected || !caps.names} onCommit={(name) => setMix({ param: "dca_name", dca: n, name })} />
                  </div>
                  <button className={`au-mute ${d.muted ? "on" : ""}`} disabled={!connected} onClick={() => setMix({ param: "dca_mute", dca: n, muted: !d.muted })}>
                    MUTE
                  </button>
                  <div className="au-fader-area">
                    <VFader value={d.fader} disabled={!connected} onChange={(level) => setMix({ param: "dca_fader", dca: n, level })} />
                  </div>
                  <div className="au-db">{fmtDb(faderToDb(d.fader))}</div>
                  {canAssign && (
                    <small className="muted au-members" title={members.map(chName).join(", ")}>
                      {members.length ? `${members.length} ch` : "empty"}
                    </small>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      )}

      {caps.dcas > 0 && (
        <section>
          <div className="au-sends-head">
            <b>Assign channels to DCAs</b>
            {canAssign ? <span className="muted">Tick a box to put the channel in that DCA (a channel can be in several).</span> : <span className="muted">{assignWhy}</span>}
          </div>
          {canAssign && (
            <AssignGrid
              rows={count}
              cols={caps.dcas}
              colLabel={(n) => dcaOf(desk, n).name || `DCA ${n}`}
              rowLabel={chName}
              mask={(c) => desk.dcaMask[c] ?? 0}
              disabled={!connected}
              onToggle={(c, n) => setMix({ param: "dca_assign", channel: c, mask: toggleBit(desk.dcaMask[c] ?? 0, n - 1) })}
            />
          )}
        </section>
      )}

      <section>
        <div className="au-sends-head">
          <b>Mute groups</b>
          {caps.mute_groups > 0 ? <span className="muted">Switch a group on to mute every channel in it (e.g. all band mics during the sermon).</span> : <span className="muted">{why(caps, "mute_groups")}</span>}
        </div>
        {caps.mute_groups > 0 && (
          <>
            <div className="au-mute-groups">
              {range(caps.mute_groups).map((g) => (
                <button key={g} className={`au-mute big ${desk.muteGroups[g] ? "on" : ""}`} disabled={!connected} onClick={() => setMix({ param: "mute_group", group: g, on: !desk.muteGroups[g] })}>
                  MUTE {g}
                </button>
              ))}
            </div>
            <AssignGrid
              rows={count}
              cols={caps.mute_groups}
              colLabel={(g) => `Mute ${g}`}
              rowLabel={chName}
              mask={(c) => desk.muteMask[c] ?? 0}
              disabled={!connected}
              onToggle={(c, g) => setMix({ param: "mute_group_assign", channel: c, mask: toggleBit(desk.muteMask[c] ?? 0, g - 1) })}
            />
          </>
        )}
      </section>

      {caps.groups > 0 ? null : (
        why(caps, "groups") &&
        caps.bus_to_main && (
          <section>
            <div className="au-sends-head">
              <b>Subgroups</b>
              <span className="muted">{why(caps, "groups")}</span>
            </div>
          </section>
        )
      )}
    </div>
  );
}

function AssignGrid({
  rows,
  cols,
  colLabel,
  rowLabel,
  mask,
  disabled,
  onToggle,
}: {
  rows: number;
  cols: number;
  colLabel: (n: number) => string;
  rowLabel: (n: number) => string;
  mask: (row: number) => number;
  disabled: boolean;
  onToggle: (row: number, col: number) => void;
}) {
  return (
    <div className="au-assign" style={{ gridTemplateColumns: `minmax(110px, 160px) repeat(${cols}, minmax(54px, 1fr))` }}>
      <span />
      {range(cols).map((n) => (
        <b key={n} className="ellipsis" title={colLabel(n)}>
          {colLabel(n)}
        </b>
      ))}
      {range(rows).map((r) => (
        <div key={r} className="au-assign-row" style={{ display: "contents" }}>
          <span className="ellipsis">
            <small className="muted">{r}</small> {rowLabel(r)}
          </span>
          {range(cols).map((n) => {
            const on = ((mask(r) >> (n - 1)) & 1) === 1;
            return (
              <button key={n} className={`au-cell ${on ? "on" : ""}`} disabled={disabled} onClick={() => onToggle(r, n)} title={`${rowLabel(r)} in ${colLabel(n)}`}>
                {on ? "●" : ""}
              </button>
            );
          })}
        </div>
      ))}
    </div>
  );
}

// ─────────────────────────────────────────────── FX rack

const FAMILIES: [string, string][] = [
  ["reverb", "Reverbs"],
  ["delay", "Delays"],
  ["modulation", "Chorus / modulation"],
  ["eq", "EQ"],
  ["dynamics", "Dynamics"],
  ["other", "Other"],
];

export function FxView({ caps, desk, connected, count, chName, setMix, query }: DeskProps) {
  const [unit, setUnitRaw] = useState(() => Math.min(remember("audio.fx.unit", 1), Math.max(1, caps.fx_units)));
  const setUnit = (n: number) => {
    setUnitRaw(n);
    store("audio.fx.unit", n);
  };
  // Read every unit once (for the type names on the tabs), then the open one again when switching.
  useEffect(() => {
    if (connected) for (let n = 1; n <= caps.fx_units; n++) query({ scope: "fx", fx: n });
  }, [connected, caps.fx_units]);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    if (seen && connected && caps.fx_units) query({ scope: "fx", fx: unit });
    setSeen(true);
  }, [unit]);
  // X32: the sends to an FX are the sends to the bus that feeds it — read that bus too.
  const f = fxOf(desk, unit);
  const viaBus = caps.fx_send === "via_bus" ? f.source ?? null : null;
  useEffect(() => {
    if (connected && viaBus) query({ scope: "bus", bus: viaBus });
  }, [viaBus, connected]);
  if (!caps.fx_units) return <Unavailable reason={why(caps, "fx")}>{why(caps, "fx_sends") && <p className="muted">{why(caps, "fx_sends")}</p>}</Unavailable>;

  const type = f.kind === null ? null : caps.fx_types.find((t) => t.index === f.kind) ?? null;
  const params: FxParamInfo[] =
    type && type.params.length
      ? type.params
      : range(12).map((i) => ({ index: i, name: `Parameter ${i}`, unit: "%", lo: 0, hi: 100, curve: "lin" as const, options: [] }));

  return (
    <div className="au-fx">
      <div className="au-bus-tabs">
        {range(caps.fx_units).map((n) => {
          const t = caps.fx_types.find((x) => x.index === fxOf(desk, n).kind);
          return (
            <button key={n} className={n === unit ? "on" : ""} onClick={() => setUnit(n)}>
              <small className="muted">FX {n}</small> {t ? t.name : "…"}
            </button>
          );
        })}
        <div className="grow" />
        <Untested caps={caps} feature="fx" />
      </div>
      {why(caps, "fx") && <small className="muted au-note">{why(caps, "fx")}</small>}

      <div className="au-fx-body">
        <section className="au-block">
          <div className="au-block-head">
            <b>FX {unit}</b>
            <select
              value={f.kind ?? ""}
              disabled={!connected}
              onChange={(e) => {
                setMix({ param: "fx_type", fx: unit, kind: Number(e.target.value) });
                // The desk loads that type's defaults: read them back.
                window.setTimeout(() => query({ scope: "fx", fx: unit }), 300);
              }}
            >
              {f.kind === null && <option value="">(reading…)</option>}
              {FAMILIES.map(([fam, label]) => (
                <optgroup key={fam} label={label}>
                  {caps.fx_types
                    .filter((t) => t.family === fam)
                    .map((t) => (
                      <option key={t.index} value={t.index}>
                        {t.name}
                      </option>
                    ))}
                </optgroup>
              ))}
            </select>
          </div>
          {!caps.fx_params_remote ? (
            <small className="muted">{why(caps, "fx_params")}</small>
          ) : (
            <>
              {type && !type.params.length && (
                <small className="muted">No named page for {type.name} yet — the numbered controls still change the desk's parameters 1–12.</small>
              )}
              <div className="au-fx-params">
                {params.map((p) => {
                  const norm = f.params[p.index] ?? 0.5;
                  const v = fxValue(p, norm);
                  return p.options.length ? (
                    <label key={p.index} className="au-param">
                      <span>{p.name}</span>
                      <select value={Math.round(v)} disabled={!connected} onChange={(e) => setMix({ param: "fx_param", fx: unit, index: p.index, value: fxNorm(p, Number(e.target.value)) })}>
                        {p.options.map((o, i) => (
                          <option key={i} value={i}>
                            {o}
                          </option>
                        ))}
                      </select>
                    </label>
                  ) : (
                    <label key={p.index} className="au-param">
                      <span>{p.name}</span>
                      <input
                        type="range"
                        min={0}
                        max={1}
                        step={0.001}
                        value={norm}
                        disabled={!connected}
                        onChange={(e) => setMix({ param: "fx_param", fx: unit, index: p.index, value: Number(e.target.value) })}
                      />
                      <b>{fmtFx(p, v)}</b>
                    </label>
                  );
                })}
              </div>
            </>
          )}
        </section>

        <section className="au-block">
          <div className="au-block-head">
            <b>Return</b>
            <button className={`au-mute ${f.rtnMuted ? "on" : ""}`} disabled={!connected} onClick={() => setMix({ param: "fx_return_mute", fx: unit, muted: !f.rtnMuted })}>
              MUTE
            </button>
          </div>
          <Level label="Return level" value={f.rtnFader} disabled={!connected} onChange={(level) => setMix({ param: "fx_return_fader", fx: unit, level })} />
          <small className="muted">How much of the effect goes back into the main mix.</small>

          <div className="au-block-head">
            <b>Sends</b>
          </div>
          {caps.fx_send === "direct" && (
            <div className="au-fx-sends">
              {range(count).map((c) => (
                <Level
                  key={c}
                  label={`${c} ${chName(c)}`}
                  value={desk.fxSends[`${c}/${unit}`] ?? 0}
                  disabled={!connected}
                  onChange={(level) => setMix({ param: "fx_send", channel: c, fx: unit, level })}
                />
              ))}
            </div>
          )}
          {caps.fx_send === "via_bus" &&
            (f.source === null ? (
              <small className="muted">Reading which bus feeds FX {unit}…</small>
            ) : f.source === 0 || f.source > caps.aux_buses ? (
              <small className="muted">FX {unit} is used as an insert (or fed from a main/matrix) — it has no channel sends. Change its source on the desk's Effects screen.</small>
            ) : (
              <>
                <small className="muted">
                  FX {unit} is fed by <b>{busOf(desk, f.source).name || `Bus ${f.source}`}</b> — these are the channel sends to that bus (also in Sends).
                </small>
                <div className="au-fx-sends">
                  {range(count).map((c) => (
                    <Level
                      key={c}
                      label={`${c} ${chName(c)}`}
                      value={sendOf(desk, c, f.source!).level}
                      disabled={!connected}
                      onChange={(level) => setMix({ param: "send_level", channel: c, bus: f.source!, level })}
                    />
                  ))}
                </div>
              </>
            ))}
          {caps.fx_send === "none" && <small className="muted">{why(caps, "fx_sends")}</small>}
        </section>
      </div>
    </div>
  );
}
