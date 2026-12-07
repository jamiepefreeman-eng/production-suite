// CCLI: the church's licence number, where the song copyright notice appears, and the usage report
// (every song shown, logged per service by the app — see src-tauri/src/songs.rs).

import { useEffect, useMemo, useState } from "react";
import { api, confirmDialog, showFiles } from "../../shared/bridge";
import { pushLog, updateShow } from "../../shared/store";
import type { CcliFooter, Show, UsageEntry } from "../../shared/types";

const day = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
const fromDay = (s: string) => new Date(`${s}T00:00:00`).getTime();

export interface Row {
  title: string;
  ccli: string;
  authors: string;
  copyright: string;
  /** Days it was shown in the room (projection — Copyright licence). */
  dates: string[];
  /** Days it was on the stream (Streaming licence). */
  streamed: string[];
}

/** One row per song (CCLI number, else title): the days it was projected and the days it was streamed,
 *  each song counted once per day. */
export function summarise(entries: UsageEntry[]): Row[] {
  const rows = new Map<string, Row>();
  for (const e of entries) {
    const key = e.ccli || e.title.toLowerCase();
    const r = rows.get(key) ?? { title: e.title, ccli: e.ccli ?? "", authors: e.authors, copyright: e.copyright, dates: [], streamed: [] };
    const d = day(e.at);
    const list = e.stream ? r.streamed : r.dates;
    if (!list.includes(d)) list.push(d);
    rows.set(key, r);
  }
  return [...rows.values()].sort((a, b) => b.dates.length + b.streamed.length - (a.dates.length + a.streamed.length) || a.title.localeCompare(b.title));
}

const csvCell = (v: string) => (/[",\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);

export function toCsv(rows: Row[]): string {
  const lines = [["Song", "CCLI Song #", "Writers", "Copyright", "Projected", "Streamed", "Dates projected", "Dates streamed"].join(",")];
  for (const r of rows)
    lines.push([r.title, r.ccli, r.authors, r.copyright, String(r.dates.length), String(r.streamed.length), r.dates.join(" "), r.streamed.join(" ")].map(csvCell).join(","));
  return lines.join("\n") + "\n";
}

const esc = (v: string) => v.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** A printable page (opened in the browser: File › Print / Save as PDF). */
export function toHtml(rows: Row[], o: { from: string; to: string; church: string; license: string; streaming: string }): string {
  const body = rows
    .map(
      (r) =>
        `<tr><td><b>${esc(r.title)}</b><br><small>${esc(r.authors.split("|").join(", "))}</small></td><td>${esc(r.ccli || "—")}</td><td class="n">${r.dates.length}</td><td class="n">${r.streamed.length}</td><td><small>${esc(r.dates.join(", "))}${r.streamed.length ? `<br>Stream: ${esc(r.streamed.join(", "))}` : ""}</small></td></tr>`,
    )
    .join("");
  return `<!doctype html><html><head><meta charset="utf-8"><title>CCLI song report ${esc(o.from)} to ${esc(o.to)}</title>
<style>body{font:13px -apple-system,Segoe UI,sans-serif;margin:28px;color:#111}h1{font-size:20px;margin:0 0 4px}p{margin:2px 0;color:#444}
table{border-collapse:collapse;width:100%;margin-top:16px}th,td{border-bottom:1px solid #ddd;padding:6px 8px;text-align:left;vertical-align:top}
th{background:#f3f3f3}td.n{text-align:center;font-weight:600}small{color:#555}@media print{button{display:none}}</style></head><body>
<button onclick="print()" style="float:right;padding:6px 14px">Print</button>
<h1>CCLI song usage report</h1><p>${esc(o.church)} · ${esc(o.from)} to ${esc(o.to)}</p>
<p>CCLI Copyright Licence # ${esc(o.license || "—")}${o.streaming ? ` · CCLI Streaming Licence # ${esc(o.streaming)}` : ""}</p>
<table><thead><tr><th>Song</th><th>CCLI Song #</th><th>Projected</th><th>Streamed</th><th>Dates</th></tr></thead><tbody>${body}</tbody></table>
<p style="margin-top:14px"><small>Each song is counted once per day. Enter these in your CCLI account (reporting.ccli.com) — CCLI doesn't let apps send reports automatically.</small></p>
</body></html>`;
}

function FooterPick({ value, onChange }: { value: CcliFooter; onChange: (v: CcliFooter) => void }) {
  return (
    <select value={value} onChange={(e) => onChange(e.target.value as CcliFooter)}>
      <option value="off">Off</option>
      <option value="first">On the first slide</option>
      <option value="last">On the last slide</option>
      <option value="all">On every slide</option>
    </select>
  );
}

export default function CcliPanel({ show, onClose }: { show: Show; onClose: () => void }) {
  const [entries, setEntries] = useState<UsageEntry[]>([]);
  const today = day(Date.now());
  const [from, setFrom] = useState(day(Date.now() - 90 * 86_400_000));
  const [to, setTo] = useState(today);
  const load = () => void api.ccliUsage().then((e) => setEntries(e ?? [])).catch((e) => pushLog("warn", String(e)));
  useEffect(load, []);

  const inRange = useMemo(() => entries.filter((e) => e.at >= fromDay(from) && e.at < fromDay(to) + 86_400_000), [entries, from, to]);
  const rows = useMemo(() => summarise(inRange), [inRange]);
  const missing = rows.filter((r) => !r.ccli).length;
  const set = (patch: Partial<Show["ccli"]>) => updateShow((d) => void (d.ccli = { ...d.ccli, ...patch }));

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal ccli-modal" onClick={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">CCLI</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <div className="ccli-settings">
          <label>
            CCLI Copyright Licence #
            <input value={show.ccli.license} placeholder="e.g. 1234567" onChange={(e) => void set({ license: e.target.value })} />
          </label>
          <label>
            CCLI Streaming Licence #
            <input value={show.ccli.streaming_license} placeholder="if you stream" onChange={(e) => void set({ streaming_license: e.target.value })} />
          </label>
          <label>
            Song notice on the room's screens
            <FooterPick value={show.ccli.footer} onChange={(footer) => void set({ footer })} />
          </label>
          <label>
            Song notice on the stream
            <FooterPick value={show.ccli.stream_footer} onChange={(stream_footer) => void set({ stream_footer })} />
          </label>
        </div>
        <small className="muted">
          CCLI asks for the song's details to be shown whenever its words are projected or streamed. The notice — title, writers, © and the CCLI song and licence numbers —
          sits small along the bottom of song slides (the stream shows the Streaming licence #). Songs from SongSelect, ChordPro or Planning Center fill it in for you.
        </small>

        <h4>Song usage report</h4>
        <div className="row wrap">
          <label className="inline">
            From <input type="date" value={from} max={to} onChange={(e) => setFrom(e.target.value)} />
          </label>
          <label className="inline">
            to <input type="date" value={to} min={from} onChange={(e) => setTo(e.target.value)} />
          </label>
          <span className="grow" />
          <button
            disabled={!rows.length}
            onClick={() => {
              const text = rows.map((r) => `${r.title}\t${r.ccli}\t${r.dates.length}\t${r.streamed.length}`).join("\n");
              void navigator.clipboard.writeText(text).then(
                () => pushLog("info", "Copied — song, CCLI #, times projected, times streamed"),
                () => pushLog("warn", "Couldn't copy to the clipboard"),
              );
            }}
          >
            Copy
          </button>
          <button
            className="primary"
            disabled={!rows.length}
            onClick={async () => {
              const path = await showFiles.saveAs(`CCLI report ${from} to ${to}.csv`, "Spreadsheet (CSV)", ["csv"]);
              if (!path) return;
              await api.writeTextFile(path, toCsv(rows)).then(
                () => pushLog("info", `Saved ${path}`),
                (e) => pushLog("warn", String(e)),
              );
            }}
          >
            Export CSV…
          </button>
          <button
            disabled={!rows.length}
            title="Opens a printable page in your browser (Print, or Save as PDF)"
            onClick={() =>
              void api
                .openCcliReport(toHtml(rows, { from, to, church: show.name, license: show.ccli.license, streaming: show.ccli.streaming_license }))
                .catch((e) => pushLog("warn", String(e)))
            }
          >
            Print…
          </button>
        </div>
        <div className="ccli-table-wrap">
          <table className="ccli-table">
            <thead>
              <tr>
                <th>Song</th>
                <th>CCLI #</th>
                <th title="Days shown in the room (Copyright licence)">Projected</th>
                <th title="Days on the stream (Streaming licence)">Streamed</th>
                <th>Dates</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.ccli || r.title} className={r.ccli ? "" : "no-ccli"}>
                  <td>
                    <b>{r.title}</b>
                    {r.authors && <small className="muted"> — {r.authors.split("|").join(", ")}</small>}
                  </td>
                  <td>{r.ccli || <span className="warn">missing</span>}</td>
                  <td>{r.dates.length}</td>
                  <td>{r.streamed.length || ""}</td>
                  <td className="muted">
                    {r.dates.join(", ")}
                    {r.streamed.length > 0 && <div>Stream: {r.streamed.join(", ")}</div>}
                  </td>
                </tr>
              ))}
              {rows.length === 0 && (
                <tr>
                  <td colSpan={5} className="muted">
                    No songs shown between these dates. Every song you put on screen is logged here automatically (once per service).
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
        <small className="muted">
          {missing > 0 && <span className="warn">{missing} song(s) have no CCLI number — add it in Edit before reporting. </span>}
          Every song you put on screen is logged automatically, once per day — and once more for the stream when a Stream output is open. Enter the counts in your CCLI
          account online:{" "}
          <button className="link" onClick={() => void api.openCcliWindow("https://reporting.ccli.com").catch((e) => pushLog("warn", String(e)))}>
            reporting.ccli.com ↗
          </button>
          . Sending them automatically isn't possible — CCLI only allows that for its approved partners. Logged on this computer only.
        </small>
        <div className="row end">
          <button
            onClick={() =>
              void confirmDialog(`Clear the usage log before ${from}? Do this after you've reported those dates to CCLI.`).then(async (yes) => {
                if (!yes) return;
                const n = await api.ccliUsageClear(fromDay(from));
                pushLog("info", `Cleared ${n} logged use(s)`);
                load();
              })
            }
          >
            Clear before {from}…
          </button>
          <span className="grow" />
          <button className="primary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
