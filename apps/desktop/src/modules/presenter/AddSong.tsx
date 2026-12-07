// Adding songs: one "Add song" dialog (files, a whole folder, paste, Open SongSelect, watch Downloads),
// then a quick review (title / key / BPM / CCLI, section chips to set the order, lines per slide with a
// live preview) before "Add to service" or "Save to library". Several files at once skip the review and
// are filed together. Reading files happens in src-tauri songs.rs → suite_core song_import (tested).

import { useEffect, useMemo, useRef, useState } from "react";
import { api, pickFolder, pickSongFiles } from "../../shared/bridge";
import { startDrag, useDropTarget, wasDragging } from "../../shared/drag";
import { useEngine, pushLog } from "../../shared/store";
import { adoptLicense, fileSong, findDuplicate, type DupChoice } from "../../shared/songInbox";
import type { ImportedFile, ImportedSong, Presentation, Show, SongFormat, SongWatchStatus } from "../../shared/types";
import { groupColor, sequence } from "./groups";
import { DEFAULT_THEME, SlideRender } from "./render";

const SONGSELECT_URL = "https://songselect.ccli.com";
const LINES_KEY = "presenter.linesPerSlide";
const readLines = () => {
  try {
    const n = Number(localStorage.getItem(LINES_KEY));
    return n >= 1 && n <= 8 ? n : 4;
  } catch {
    return 4;
  }
};
const saveLines = (n: number) => {
  try {
    localStorage.setItem(LINES_KEY, String(n));
  } catch {
    /* private window */
  }
};
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export const FORMAT_LABEL: Record<SongFormat, string> = {
  song_select: "SongSelect",
  chord_pro: "ChordPro",
  open_lyrics: "OpenLyrics",
  pro_presenter6: "ProPresenter 6",
  planning_center: "Planning Center",
  plain: "Text",
};

// ─────────────────────────────────────────────── Add song dialog

type Step = { kind: "start" } | { kind: "reading" } | { kind: "review"; song: ImportedSong; file: string } | { kind: "bulk"; files: ImportedFile[] };

export function AddSongDialog({
  show,
  library,
  files,
  onClose,
  onAdded,
}: {
  show: Show;
  /** Library to file into (the one open in the Library pane). */
  library: string;
  /** Files / folders dropped or chosen before the dialog opened. */
  files: string[] | null;
  onClose: () => void;
  onAdded: (id: number) => void;
}) {
  const [step, setStep] = useState<Step>({ kind: "start" });
  const [text, setText] = useState("");
  const [title, setTitle] = useState("");

  const read = async (paths: string[]) => {
    if (!paths.length) return;
    setStep({ kind: "reading" });
    const res = await api.importSongFiles(paths, readLines()).catch((e) => {
      pushLog("warn", String(e));
      return [] as ImportedFile[];
    });
    const ok = res.filter((r) => r.song);
    if (res.length === 1 && ok.length === 1) setStep({ kind: "review", song: ok[0].song!, file: fileName(ok[0].path) });
    else if (res.length) setStep({ kind: "bulk", files: res });
    else {
      pushLog("warn", "No song files found there (SongSelect .txt, ChordPro, OpenLyrics .xml, ProPresenter 6 .pro6)");
      setStep({ kind: "start" });
    }
  };
  useEffect(() => {
    if (files?.length) void read(files);
  }, [files]);

  if (step.kind === "review")
    return (
      <div className="modal-back">
        <div className="modal song-review-modal" onClick={(e) => e.stopPropagation()}>
          <SongReview
            show={show}
            song={step.song}
            file={step.file}
            replaceId={null}
            library={library}
            onCancel={() => setStep({ kind: "start" })}
            onDone={(id) => {
              onAdded(id);
              onClose();
            }}
          />
        </div>
      </div>
    );

  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal add-song-modal" onClick={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">Add song</h3>
          <button className="icon" onClick={onClose} title="Close">
            ✕
          </button>
        </header>

        {step.kind === "bulk" ? (
          <BulkImport show={show} files={step.files} library={library} onBack={() => setStep({ kind: "start" })} onDone={onClose} onReview={(song, file) => setStep({ kind: "review", song, file })} />
        ) : (
          <>
            <div className={`add-song-drop ${step.kind === "reading" ? "busy" : ""}`}>
              <div className="add-song-drop-icon">♫</div>
              <b>{step.kind === "reading" ? "Reading…" : "Drop song files or a whole folder anywhere on this window"}</b>
              <small className="muted">SongSelect lyrics (.txt) · ChordPro (.cho, .chordpro, .pro) · OpenLyrics (.xml) · ProPresenter 6 (.pro6)</small>
              <div className="row">
                <button className="primary" onClick={async () => void read(await pickSongFiles())}>
                  Choose files…
                </button>
                <button
                  onClick={async () => {
                    const f = await pickFolder("Folder of songs to import");
                    if (f) void read([f]);
                  }}
                  title="Bring a whole song library over (sub-folders are searched)"
                >
                  Choose a folder…
                </button>
                <button
                  className="primary"
                  onClick={() =>
                    void api
                      .openCcliWindow(SONGSELECT_URL)
                      .then(onClose)
                      .catch((e) => pushLog("warn", String(e)))
                  }
                  title="Opens SongSelect in its own window inside the app. Sign in, find a song and press Download › Lyrics — it goes straight into your Library."
                >
                  Open SongSelect
                </button>
              </div>
              <small className="muted">
                SongSelect opens in its own window: sign in once, then <b>Download › Lyrics</b> on any song and it lands in your Library’s Inbox
                (chord charts open in your PDF viewer).{" "}
                <button className="link" onClick={() => void api.openCcliSite(SONGSELECT_URL).catch((e) => pushLog("warn", String(e)))}>
                  Use my web browser instead
                </button>
              </small>
            </div>

            <div className="add-song-paste">
              <div className="row">
                <b className="grow">…or paste the words</b>
                <input placeholder="Title (if the text has none)" value={title} onChange={(e) => setTitle(e.target.value)} />
              </div>
              <textarea
                rows={9}
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder={"Verse 1\nFirst line\nSecond line\n\nChorus\n…\n\n(SongSelect “Copy”, a ChordPro chart, or typed — section names become groups, a blank line starts a new slide)"}
              />
              <div className="row end">
                <button
                  className="primary"
                  disabled={!text.trim()}
                  onClick={async () => {
                    const song = await api.parseSongText(text, title);
                    if (title.trim()) song.title = title.trim();
                    setStep({ kind: "review", song, file: "" });
                  }}
                >
                  Next ›
                </button>
              </div>
            </div>

            <SongWatchBox />
          </>
        )}
      </div>
    </div>
  );
}

// ─────────────────────────────────────────────── Downloads watcher setting

export function SongWatchBox() {
  const [st, setSt] = useState<SongWatchStatus | null>(null);
  useEffect(() => void api.songWatchStatus().then(setSt).catch(() => {}), []);
  if (!st) return null;
  const set = (patch: Partial<SongWatchStatus["config"]>) =>
    void api
      .songWatchSet({ ...st.config, ...patch })
      .then(setSt)
      .catch((e) => pushLog("warn", String(e)));
  return (
    <div className="song-watch">
      <label className="inline">
        <input type="checkbox" checked={st.config.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        <b>Watch my {st.config.folder ? "folder" : "Downloads folder"} for SongSelect files</b>
      </label>
      <small className="muted">
        Download a song's <b>Lyrics</b> (or ChordPro) file from SongSelect and it appears in the Library's <b>Inbox</b> by itself, with Add to service / Edit / Undo. Other
        files in the folder are left alone.
      </small>
      {st.config.enabled && (
        <div className="row wrap">
          <span className={`dot ${st.active ? "ok" : "bad"}`} />
          <small className="ellipsis grow" title={st.folder}>
            {st.error ?? (st.active ? `Watching ${st.folder}` : "Not watching")}
          </small>
          <button
            className="small"
            onClick={async () => {
              const f = await pickFolder("Folder to watch for SongSelect files");
              if (f) set({ folder: f });
            }}
          >
            Change folder…
          </button>
          {st.config.folder && (
            <button className="small" onClick={() => set({ folder: null })}>
              Use Downloads
            </button>
          )}
          <label className="inline">
            <input type="checkbox" checked={st.config.move_imported} onChange={(e) => set({ move_imported: e.target.checked })} />
            Move imported files into an “Imported” folder
          </label>
        </div>
      )}
    </div>
  );
}

// ─────────────────────────────────────────────── Several files at once

function BulkImport({
  show,
  files,
  library,
  onBack,
  onDone,
  onReview,
}: {
  show: Show;
  files: ImportedFile[];
  library: string;
  onBack: () => void;
  onDone: () => void;
  onReview: (song: ImportedSong, file: string) => void;
}) {
  const ok = files.filter((f) => f.presentation);
  const bad = files.filter((f) => !f.presentation);
  const [choice, setChoice] = useState<Record<string, DupChoice>>({});
  const [toService, setToService] = useState(false);
  const [busy, setBusy] = useState(false);
  const dupOf = (f: ImportedFile) => findDuplicate(show, f.presentation!);
  const pick = (f: ImportedFile) => choice[f.path] ?? (dupOf(f) ? "skip" : "keep");

  const run = async () => {
    setBusy(true);
    let added = 0;
    let updated = 0;
    for (const f of ok) {
      const c = pick(f);
      if (c === "skip") continue;
      await fileSong(f.presentation!, { library, addToService: toService, replace: c === "update" ? (dupOf(f)?.id ?? null) : null });
      if (c === "update") updated++;
      else added++;
    }
    await adoptLicense(show, ok.find((f) => f.song?.license)?.song ?? null);
    pushLog("info", `Added ${added} song${added === 1 ? "" : "s"}${updated ? `, updated ${updated}` : ""} in ${library}`);
    onDone();
  };

  return (
    <div className="bulk-import">
      <p>
        <b>{ok.length}</b> song{ok.length === 1 ? "" : "s"} read{bad.length ? `, ${bad.length} couldn't be read` : ""}. They'll go into <b>{library}</b>.
      </p>
      <div className="bulk-table-wrap">
        <table className="bulk-table">
          <tbody>
            {ok.map((f) => {
              const p = f.presentation!;
              const dup = dupOf(f);
              return (
                <tr key={f.path}>
                  <td>✓</td>
                  <td>
                    <button className="link" title="Review this one on its own" onClick={() => onReview(f.song!, fileName(f.path))}>
                      <b>{p.title}</b>
                    </button>
                    <small className="muted">
                      {" "}
                      {FORMAT_LABEL[f.song!.format]} · {f.song!.sections.length} sections{p.ccli ? ` · CCLI #${p.ccli}` : ""}
                    </small>
                  </td>
                  <td>
                    {dup ? (
                      <select value={pick(f)} onChange={(e) => setChoice({ ...choice, [f.path]: e.target.value as DupChoice })} title={`Already in the library: “${dup.title}”`}>
                        <option value="skip">Already there — skip</option>
                        <option value="update">Already there — update it</option>
                        <option value="keep">Already there — keep both</option>
                      </select>
                    ) : (
                      <small className="muted">new</small>
                    )}
                  </td>
                </tr>
              );
            })}
            {bad.map((f) => (
              <tr key={f.path} className="bad">
                <td>✕</td>
                <td>{fileName(f.path)}</td>
                <td>
                  <small className="warn">{f.error}</small>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="row">
        <label className="inline grow">
          <input type="checkbox" checked={toService} onChange={(e) => setToService(e.target.checked)} /> Also add them to the service
        </label>
        <button onClick={onBack}>‹ Back</button>
        <button className="primary" disabled={busy || ok.every((f) => pick(f) === "skip")} onClick={() => void run()}>
          Import {ok.filter((f) => pick(f) !== "skip").length}
        </button>
      </div>
    </div>
  );
}

// ─────────────────────────────────────────────── Review screen

export function SongReview({
  show,
  song,
  file,
  replaceId,
  library,
  onCancel,
  onDone,
}: {
  show: Show;
  song: ImportedSong;
  file: string;
  /** Already filed (Inbox): saving updates that song. */
  replaceId: number | null;
  library: string;
  onCancel: () => void;
  onDone: (id: number) => void;
}) {
  const { show: live } = useEngine();
  const [title, setTitle] = useState(song.title);
  const [key, setKey] = useState(song.key ?? "");
  const [bpm, setBpm] = useState(song.bpm != null ? String(song.bpm) : "");
  const [ccli, setCcli] = useState(song.ccli ?? "");
  const [authors, setAuthors] = useState(song.authors.join(", "));
  const [lines, setLines] = useState(readLines);
  const written = song.sections.map((s) => s.label);
  const [order, setOrder] = useState<string[]>(song.arrangement.length ? song.arrangement : written);
  const [preview, setPreview] = useState<Presentation | null>(null);
  const [dupAsk, setDupAsk] = useState<{ id: number; title: string; service: boolean } | null>(null);
  const [busy, setBusy] = useState(false);

  const edited: ImportedSong = useMemo(
    () => ({
      ...song,
      title: title.trim() || song.title,
      key: key.trim() || null,
      bpm: Number(bpm) >= 20 && Number(bpm) <= 300 ? Number(bpm) : null,
      ccli: ccli.replace(/\D/g, "") || null,
      authors: authors
        .split(/[,|]/)
        .map((a) => a.trim())
        .filter(Boolean),
      arrangement: order,
    }),
    [song, title, key, bpm, ccli, authors, order],
  );
  // Live preview: the engine builds the slides (same code as the final import).
  useEffect(() => {
    const t = setTimeout(() => void api.buildSong(edited, lines, file).then(setPreview).catch((e) => pushLog("warn", String(e))), 120);
    return () => clearTimeout(t);
  }, [edited, lines, file]);

  const theme = (live ?? show).themes.find((t) => t.name === "Worship") ?? (live ?? show).themes[0] ?? DEFAULT_THEME;
  const slides = preview ? sequence(preview) : [];

  const save = async (service: boolean, choice?: DupChoice) => {
    if (!preview) return;
    const cur = live ?? show;
    const dup = replaceId == null ? findDuplicate(cur, preview) : undefined;
    if (dup && !choice) {
      setDupAsk({ id: dup.id, title: dup.title, service });
      return;
    }
    if (choice === "skip") return setDupAsk(null);
    setBusy(true);
    const id = await fileSong(preview, { library, addToService: service, replace: replaceId ?? (choice === "update" ? (dup?.id ?? null) : null) });
    await adoptLicense(cur, song);
    pushLog("info", `${service ? "Added to the service" : "Saved to the library"}: “${preview.title}”`);
    onDone(id);
  };

  // Chips: click a section to add it to the order; drag to reorder; × removes.
  const arrRef = useRef<HTMLDivElement>(null);
  const [insertAt, setInsertAt] = useState<number | null>(null);
  useDropTarget(arrRef, ["rv-section", "rv-order"], {
    onOver: (pt) => {
      const chips = [...(arrRef.current?.querySelectorAll(".pp-chip[data-i]") ?? [])] as HTMLElement[];
      const i = chips.findIndex((c) => {
        const r = c.getBoundingClientRect();
        return pt.y < r.bottom && pt.x < r.left + r.width / 2;
      });
      setInsertAt(i < 0 ? chips.length : i);
    },
    onLeave: () => setInsertAt(null),
    onDrop: (_pt, payload) => {
      const at = insertAt ?? order.length;
      setInsertAt(null);
      const next = [...order];
      if (payload.kind === "rv-section") next.splice(at, 0, payload.data as string);
      else {
        const from = payload.data as number;
        const [g] = next.splice(from, 1);
        next.splice(at > from ? at - 1 : at, 0, g);
      }
      setOrder(next);
    },
  });

  return (
    <div className="song-review">
      <header className="row">
        <h3 className="grow">
          {replaceId != null ? "Edit imported song" : "Review song"}{" "}
          <small className="muted">
            {FORMAT_LABEL[song.format]}
            {file ? ` · ${file}` : ""}
          </small>
        </h3>
      </header>

      <div className="song-review-fields">
        <label className="grow">
          Title
          <input value={title} onChange={(e) => setTitle(e.target.value)} />
        </label>
        <label>
          Key
          <input className="short" value={key} placeholder="—" onChange={(e) => setKey(e.target.value)} />
        </label>
        <label>
          BPM
          <input className="short" type="number" min={20} max={300} value={bpm} placeholder="—" onChange={(e) => setBpm(e.target.value)} title="Song tempo: the lighting effects follow it when the song goes live" />
        </label>
        <label>
          CCLI #
          <input className="mid" value={ccli} placeholder="—" onChange={(e) => setCcli(e.target.value)} />
        </label>
        <label className="grow">
          Writers
          <input value={authors} placeholder="Comma separated" onChange={(e) => setAuthors(e.target.value)} />
        </label>
      </div>
      {song.copyright && <small className="muted song-review-copy">{song.copyright}</small>}

      <div className="song-review-order">
        <div className="row">
          <span className="pp-row-label">Sections</span>
          {song.sections.map((s) => (
            <span
              key={s.label}
              className="pp-chip"
              style={{ background: groupColor(s.label) }}
              title="Click to add to the end of the order · drag into the order"
              onPointerDown={(e) => startDrag(e, { kind: "rv-section", data: s.label, label: s.label })}
              onClick={() => !wasDragging() && setOrder([...order, s.label])}
            >
              {s.label}
            </span>
          ))}
        </div>
        <div className="row">
          <span className="pp-row-label">Order</span>
          <div className="pp-arr grow" ref={arrRef}>
            {order.map((g, i) => (
              <span key={`${g}-${i}`} className={`pp-chip ${insertAt === i ? "insert-before" : ""}`} data-i={i} style={{ background: groupColor(g) }}>
                <span onPointerDown={(e) => startDrag(e, { kind: "rv-order", data: i, label: g })} title="Drag to reorder">
                  {g}
                </span>
                <button className="pp-chip-x" title="Remove" onClick={() => setOrder(order.filter((_, j) => j !== i))}>
                  ×
                </button>
              </span>
            ))}
            {insertAt === order.length && <span className="pp-chip-insert-end" />}
            {!order.length && <small className="muted">Click or drag sections here</small>}
          </div>
          <button className="small" disabled={order.join("\n") === (song.arrangement.length ? song.arrangement : written).join("\n")} onClick={() => setOrder(song.arrangement.length ? song.arrangement : written)} title="Back to the order in the file">
            ↺ File order
          </button>
        </div>
      </div>

      <div className="row">
        <label className="inline">
          Lines per slide
          <input
            type="range"
            min={1}
            max={8}
            value={lines}
            onChange={(e) => {
              const n = Number(e.target.value);
              setLines(n);
              saveLines(n);
            }}
          />
          <b>{lines}</b>
        </label>
        <small className="muted grow">
          {slides.length} slide{slides.length === 1 ? "" : "s"} in this order. Long sections are split evenly (9 lines at 4 → 3 + 3 + 3).
        </small>
      </div>

      <div className="song-review-slides">
        {slides.map((x) => (
          <div key={x.pos} className="song-review-slide">
            <div className="song-review-slide-pic">
              <SlideRender text={x.slide.text} theme={theme} kind="audience" />
            </div>
            <div className="song-review-slide-label" style={{ background: groupColor(x.slide.label) }}>
              {x.slide.label}
            </div>
          </div>
        ))}
      </div>

      {dupAsk ? (
        <div className="row song-review-dup">
          <span className="grow">
            <b>“{dupAsk.title}”</b> is already in the library{preview?.ccli ? ` (CCLI #${preview.ccli})` : ""}.
          </span>
          <button className="primary" disabled={busy} onClick={() => void save(dupAsk.service, "update")} title="Replace its words; its slide cues, theme and saved orders are kept">
            Update it
          </button>
          <button disabled={busy} onClick={() => void save(dupAsk.service, "keep")}>
            Keep both
          </button>
          <button onClick={() => setDupAsk(null)}>Cancel</button>
        </div>
      ) : (
        <div className="row end">
          <button onClick={onCancel}>{replaceId != null ? "Close" : "‹ Back"}</button>
          <button disabled={!preview || busy || !order.length} onClick={() => void save(false)}>
            {replaceId != null ? "Save" : "Save to library"}
          </button>
          <button className="primary" disabled={!preview || busy || !order.length} onClick={() => void save(true)}>
            Add to service
          </button>
        </div>
      )}
    </div>
  );
}
