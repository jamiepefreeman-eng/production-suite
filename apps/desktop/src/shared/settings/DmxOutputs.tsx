// DMX outputs (sACN, Art-Net, Enttec USB): used by Lighting › Setup › Outputs and ⚙ Settings › Outputs.
import { useEffect, useState } from "react";
import { api } from "../bridge";
import { updateShow } from "../store";
import type { DmxOutputConfig, SerialPortInfo, Show } from "../types";

export default function Outputs({ show }: { show: Show }) {
  const [ports, setPorts] = useState<SerialPortInfo[]>([]);
  const [status, setStatus] = useState<
    [{ name: string; show_universe: number; error: string | null }[], string[]]
  >([[], []]);

  const refresh = () => {
    api
      .serialPorts()
      .then(setPorts)
      .catch(() => {});
    api
      .dmxOutputStatus()
      .then(setStatus)
      .catch(() => {});
  };
  useEffect(refresh, [show.dmx_outputs]);

  const add = (o: DmxOutputConfig) =>
    updateShow((d) => void d.dmx_outputs.push(o));
  const remove = (i: number) =>
    updateShow((d) => void d.dmx_outputs.splice(i, 1));
  const firstPort =
    ports.find((p) => p.likely_dmx)?.name ?? ports[0]?.name ?? "";

  return (
    <div className="outputs">
      <div className="card">
        <h3>DMX outputs</h3>
        <ul className="list">
          {show.dmx_outputs.map((o, i) => (
            <li key={i}>
              <span className="tag">{o.type}</span>
              <span className="grow">{describe(o)}</span>
              <button className="icon" onClick={() => remove(i)}>
                ✕
              </button>
            </li>
          ))}
        </ul>
        <div className="row wrap">
          <button
            onClick={() =>
              add({
                type: "sacn",
                universe: 1,
                sacn_universe: 1,
                priority: 100,
                unicast_ip: null,
              })
            }
          >
            + sACN
          </button>
          <button
            onClick={() =>
              add({
                type: "art_net",
                ip: "2.255.255.255",
                universe: 1,
                artnet_universe: 0,
              })
            }
          >
            + Art-Net
          </button>
          <button
            disabled={!firstPort}
            onClick={() =>
              add({ type: "enttec_pro", port: firstPort, universe: 1 })
            }
          >
            + Enttec DMX USB Pro
          </button>
          <button
            disabled={!firstPort}
            onClick={() =>
              add({ type: "open_dmx", port: firstPort, universe: 1 })
            }
          >
            + Enttec Open DMX
          </button>
          <button onClick={refresh}>Refresh</button>
        </div>
        {status[0].map((s, i) => (
          <div key={i} className={s.error ? "warn" : "ok"}>
            {s.error ? "⚠" : "●"} {s.name} {s.error ?? ""}
          </div>
        ))}
        {status[1].map((e, i) => (
          <div key={i} className="warn">
            ⚠ {e}
          </div>
        ))}
      </div>
      <div className="card">
        <h3>USB serial devices</h3>
        {ports.length === 0 && (
          <p className="muted">
            None found. Plug in the Enttec and press Refresh.
          </p>
        )}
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
        <p className="muted">
          The DMX USB Pro has its own timing chip and is the reliable choice.
          Open DMX relies on the computer for timing and may flicker.
        </p>
      </div>
    </div>
  );
}

function describe(o: DmxOutputConfig) {
  switch (o.type) {
    case "sacn":
      return `Show universe ${o.universe} → sACN ${o.sacn_universe} ${o.unicast_ip ? `to ${o.unicast_ip}` : "(multicast)"} prio ${o.priority}`;
    case "art_net":
      return `Show universe ${o.universe} → Art-Net ${o.artnet_universe} @ ${o.ip}`;
    case "enttec_pro":
      return `Show universe ${o.universe} → ${o.port}`;
    case "open_dmx":
      return `Show universe ${o.universe} → ${o.port} (best effort)`;
  }
}
