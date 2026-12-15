// Presenter's left column: Library (several libraries), Services (shows on this computer)
// and the open show's Service order. Laid out by layout.tsx PaneColumn.

import { useEffect, useMemo, useRef, useState } from "react";
import { api, confirmDialog, on, pickFolder, showFiles } from "../../shared/bridge";
import { startDrag, useDropTarget, wasDragging } from "../../shared/drag";
import { pushLog, updateShow } from "../../shared/store";
import type {
  Presentation,
  PresentationKind,
  RecentShow,
  SharedStatus,
  Show,
} from "../../shared/types";
import { newSlide } from "./render";

export const BUILT_IN_LIBRARIES = ["Default", "Songs", "Scripture"];
/** The ☁ Shared "library" (the shared folder), as an active-library value no real library can have. */
export const SHARED_LIB = "\u0001shared";

/** The library a presentation shows in (mirrors Presentation::library_name in Rust). */
export function libraryOf(p: Presentation): string {
  if (p.library) return p.library;
  return p.kind === "song"
    ? "Songs"
    : p.kind === "scripture"
      ? "Scripture"
      : "Default";
}

export function libraryNames(show: Show): string[] {
  const out = [...BUILT_IN_LIBRARIES];
  for (const l of [
    ...show.libraries,
    ...show.presentations.filter((p) => p.kind !== "header").map(libraryOf),
  ])
    if (!out.includes(l)) out.push(l);
  return out;
}

/** New blank presentation (announcement / scripture / header), filed in `library` when given. */
export function newPresentation(
  show: Show,
  kind: PresentationKind,
  library: string,
  addToService: boolean,
): Promise<number> {
  const id = Math.max(0, ...show.presentations.map((p) => p.id)) + 1;
  const title =
    kind === "scripture"
      ? "New scripture"
      : kind === "header"
        ? "New section"
        : "New announcement";
  const theme =
    kind === "scripture" && show.themes.some((t) => t.name === "Scripture")
      ? "Scripture"
      : (show.themes[0]?.name ?? "Default");
  return updateShow((d) => {
    d.presentations.push({
      id,
      title,
      kind,
      ccli: null,
      theme,
      groups: [],
      arrangements: [],
      arrangement: null,
      library: BUILT_IN_LIBRARIES.includes(library) ? "" : library,
      authors: "",
      copyright: "",
      bpm: null,
      key: null,
      chart: [],
      source: null,
      slides:
        kind === "header"
          ? []
          : [newSlide(1, kind === "scripture" ? "Reading" : "Welcome")],
    });
    if (addToService) d.playlist.push(id);
  }).then(() => id);
}

// ─────────────────────────────────────────────── Song import (SongSelect / ChordPro / Planning Center)

const sameSong = (a: Presentation, b: { title: string; ccli: string | null }) =>
  a.kind === "song" && ((!!a.ccli && !!b.ccli && a.ccli === b.ccli) || a.title.trim().toLowerCase() === b.title.trim().toLowerCase());

/** Add songs to the Library (skipping ones already there — same CCLI number or title). Returns the ids,
 *  existing ones included, in the same order. */
export async function addSongs(show: Show, songs: Presentation[], library: string): Promise<{ ids: number[]; added: number; skipped: string[] }> {
  const theme = show.themes.find((t) => t.name === "Worship")?.name ?? show.themes[0]?.name ?? "Default";
  let next = Math.max(0, ...show.presentations.map((p) => p.id));
  const ids: number[] = [];
  const fresh: Presentation[] = [];
  const skipped: string[] = [];
  for (const s of songs) {
    const existing = [...show.presentations, ...fresh].find((p) => sameSong(p, s));
    if (existing) {
      ids.push(existing.id);
      skipped.push(s.title);
      continue;
    }
    const p: Presentation = { ...s, id: ++next, theme, library: BUILT_IN_LIBRARIES.includes(library) ? "" : library };
    fresh.push(p);
    ids.push(p.id);
  }
  if (fresh.length) await updateShow((d) => void d.presentations.push(...fresh));
  return { ids, added: fresh.length, skipped };
}

// ─────────────────────────────────────────────── Library

export function LibraryActions({
  show,
  onImport,
  activeLib,
  onNew,
}: {
  show: Show;
  onImport: () => void;
  activeLib: string;
  onNew: (id: number) => void;
}) {
  return (
    <div className="seg small pp-lib-add">
      <button className="primary" onClick={onImport} title="Add songs: SongSelect / ChordPro / OpenLyrics / ProPresenter 6 files, a whole folder, or pasted words — or drop files anywhere on the window">
        + Add song
      </button>
      <button
        onClick={() =>
          void newPresentation(show, "announcement", activeLib, true).then(
            onNew,
          )
        }
        title={`Blank presentation (in ${activeLib})`}
      >
        + Slides
      </button>
      <button
        onClick={() =>
          void newPresentation(show, "scripture", activeLib, true).then(onNew)
        }
        title="Scripture reading"
      >
        + Scripture
      </button>
    </div>
  );
}

export function LibraryBody({
  show,
  selected,
  onSelect,
  activeLib,
  setActiveLib,
}: {
  show: Show;
  selected: number | null;
  onSelect: (id: number) => void;
  activeLib: string;
  setActiveLib: (l: string) => void;
}) {
  const [q, setQ] = useState("");
  const [naming, setNaming] = useState<{
    old: string | null;
    text: string;
  } | null>(null);
  const names = libraryNames(show);
  const hits = useMemo(() => searchLibrary(show, q), [show, q]);
  const items = show.presentations
    .filter((p) => p.kind !== "header" && (!q || hits.has(p.id)))
    .sort((a, b) => a.title.localeCompare(b.title));

  const saveName = () => {
    if (!naming) return;
    const name = naming.text.trim();
    setNaming(null);
    if (!name || (names.includes(name) && name !== naming.old)) return;
    void updateShow((d) => {
      if (naming.old == null) d.libraries.push(name);
      else {
        d.libraries = d.libraries.map((l) => (l === naming.old ? name : l));
        for (const p of d.presentations)
          if (p.library === naming.old) p.library = name;
      }
    });
    setActiveLib(name);
  };
  const removeLibrary = (name: string) =>
    void confirmDialog(
      `Remove the library “${name}”? Its presentations move back to Default / Songs / Scripture (nothing is deleted).`,
    ).then((yes) => {
      if (!yes) return;
      void updateShow((d) => {
        d.libraries = d.libraries.filter((l) => l !== name);
        for (const p of d.presentations) if (p.library === name) p.library = "";
      });
      if (activeLib === name) setActiveLib("Default");
    });

  return (
    <div className="pp-lib">
      <div className="row pp-lib-tools">
        <input
          className="search grow"
          placeholder="Search all libraries…"
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
        <button
          className="icon"
          title="New library (e.g. Christmas, Kids, Announcements)"
          onClick={() => setNaming({ old: null, text: "" })}
        >
          + Library
        </button>
      </div>
      {naming && (
        <input
          className="pp-lib-name"
          autoFocus
          placeholder="Library name"
          value={naming.text}
          onChange={(e) => setNaming({ ...naming, text: e.target.value })}
          onKeyDown={(e) =>
            e.key === "Enter"
              ? saveName()
              : e.key === "Escape" && setNaming(null)
          }
          onBlur={saveName}
        />
      )}
      <div className="pp-lib-heads">
        <div
          className={`pp-lib-head pp-lib-shared ${!q && activeLib === SHARED_LIB ? "active" : ""}`}
          onClick={() => {
            setQ("");
            setActiveLib(SHARED_LIB);
          }}
          title="Presentations made on other computers (shared folder in Dropbox / iCloud / OneDrive / Google Drive)"
        >
          <span className="pp-lib-icon">☁</span>
          <span className="grow ellipsis">Shared</span>
        </div>
        {names.map((name) => (
          <LibraryHead
            key={name}
            name={name}
            count={show.presentations.filter((p) => p.kind !== "header" && libraryOf(p) === name).length}
            active={!q && name === activeLib}
            custom={!BUILT_IN_LIBRARIES.includes(name)}
            onOpen={() => {
              setQ("");
              setActiveLib(name);
            }}
            onRename={() => setNaming({ old: name, text: name })}
            onRemove={() => removeLibrary(name)}
          />
        ))}
      </div>
      {!q && activeLib === SHARED_LIB ? (
        <SharedBody show={show} onSelect={onSelect} />
      ) : (
      <div className="pp-lib-open">
        <div className="pp-lib-open-title">
          {q ? (
            <>
              🔍 Results for “{q}” <small>{items.length}</small>
            </>
          ) : (
            <>
              {libIcon(activeLib)} {activeLib} <small>{items.filter((p) => libraryOf(p) === activeLib).length}</small>
            </>
          )}
        </div>
        <ul className="pp-list">
          {(q ? items : items.filter((p) => libraryOf(p) === activeLib)).map((p) => (
            <LibraryRow key={p.id} p={p} selected={p.id === selected} onSelect={onSelect} where={q ? libraryOf(p) : undefined} match={q ? hits.get(p.id) : undefined} />
          ))}
          {!q && items.every((p) => libraryOf(p) !== activeLib) && <li className="muted hint">Empty — drag presentations onto “{activeLib}” above</li>}
          {q && items.length === 0 && <li className="muted hint">Nothing matches “{q}”</li>}
        </ul>
      </div>
      )}
    </div>
  );
}

/** Ask for the shared folder (with a word on what to pick). Returns the new status, or null if cancelled. */
export async function chooseSharedFolder(): Promise<SharedStatus | null> {
  const dir = await pickFolder("Choose a folder in Dropbox, iCloud Drive, OneDrive or Google Drive — the same one on every computer");
  if (!dir) return null;
  try {
    return await api.sharedSetFolder(dir);
  } catch (e) {
    pushLog("warn", String(e));
    return null;
  }
}

/** ☁ Shared: the presentations in the shared folder. Add one to the service; from then on it stays in step. */
function SharedBody({ show, onSelect }: { show: Show; onSelect: (id: number) => void }) {
  const [st, setSt] = useState<SharedStatus | null>(null);
  const refresh = () =>
    void api
      .sharedStatus()
      .then(setSt)
      .catch(() => {});
  useEffect(() => {
    refresh();
    const t = window.setInterval(refresh, 4000);
    const off = on("shared-sync", refresh);
    return () => {
      window.clearInterval(t);
      off();
    };
  }, []);
  const linked = (file: string) => show.presentations.find((p) => p.shared?.file === file);
  const add = async (file: string, toService: boolean) => {
    try {
      const id = await api.sharedAdd(file);
      if (toService) await updateShow((d) => void (d.playlist.includes(id) || d.playlist.push(id)));
      onSelect(id);
      refresh();
    } catch (e) {
      pushLog("warn", String(e));
    }
  };
  if (!st) return <div className="pp-lib-open muted hint">Loading…</div>;
  if (!st.folder)
    return (
      <div className="pp-lib-open pp-shared-setup">
        <b>Make slides on another computer</b>
        <p className="muted">
          Pick a folder that Dropbox, iCloud Drive, OneDrive or Google Drive keeps on every computer (the same folder on each). Share
          announcements or sermon slides from any computer with ☁ in the library; they show up here, and once added to a service they stay
          up to date both ways.
        </p>
        <button className="primary" onClick={() => void chooseSharedFolder().then((s) => s && setSt(s))}>
          Choose shared folder…
        </button>
      </div>
    );
  const name = st.folder.split(/[\\/]/).filter(Boolean).pop();
  return (
    <div className="pp-lib-open">
      <div className="pp-lib-open-title row">
        <span className="grow ellipsis" title={st.folder}>
          ☁ {name} <small>{st.items.length}</small>
        </span>
        <button className="icon" title="Open the shared folder" onClick={() => void api.sharedOpenFolder().catch((e) => pushLog("warn", String(e)))}>
          ↗
        </button>
        <button className="icon" title="Use a different shared folder" onClick={() => void chooseSharedFolder().then((s) => s && setSt(s))}>
          ⚙
        </button>
      </div>
      {st.error && <div className="warn pp-shared-error">{st.error}</div>}
      <ul className="pp-list">
        {st.items.map((it) => {
          const here = linked(it.file);
          return (
            <li key={it.file} className={here ? "pp-shared-here" : ""} onClick={() => (here ? onSelect(here.id) : void add(it.file, false))} title={here ? "In this show — click to open" : "Click to add to this show's library"}>
              <span className={`kind-dot ${it.kind}`} />
              <span className="grow ellipsis">
                {it.title}
                <small className="pp-lib-match ellipsis">
                  {it.updated_by === st.computer ? "this computer" : it.updated_by} · {when(it.updated_ms)}
                  {here ? " · ✓ in this show" : ""}
                </small>
              </span>
              <small>{it.slides}</small>
              <button
                className="icon"
                title="Add to service"
                onClick={(e) => {
                  e.stopPropagation();
                  void add(it.file, true);
                }}
              >
                +
              </button>
            </li>
          );
        })}
        {st.items.length === 0 && <li className="muted hint">Nothing shared yet — press ☁ on a presentation in a library to share it.</li>}
      </ul>
    </div>
  );
}

/** Search title, writers, CCLI number and every lyric line. Returns id → what matched (shown under a
 *  lyric / writer hit; "" for a title match). */
export function searchLibrary(show: Show, q: string): Map<number, string> {
  const out = new Map<number, string>();
  const needle = q.trim().toLowerCase();
  if (!needle) return out;
  const digits = needle.replace(/\D/g, "");
  for (const p of show.presentations) {
    if (p.kind === "header") continue;
    if (p.title.toLowerCase().includes(needle)) out.set(p.id, "");
    else if (digits && digits.length >= 3 && p.ccli?.includes(digits)) out.set(p.id, `CCLI #${p.ccli}`);
    else if (p.authors.toLowerCase().includes(needle)) out.set(p.id, p.authors.split("|").map((a) => a.trim()).join(", "));
    else {
      const line = p.slides.flatMap((s) => s.text.split("\n")).find((l) => l.toLowerCase().includes(needle));
      if (line) out.set(p.id, `“${line.trim()}”`);
    }
  }
  return out;
}

const libIcon = (name: string) => (name === "Songs" ? "♫" : name === "Scripture" ? "✝" : name === "Default" ? "▤" : "▣");

/** A library's name: click to open it below; drop a presentation on it to file it there. */
function LibraryHead({
  name,
  count,
  active,
  custom,
  onOpen,
  onRename,
  onRemove,
}: {
  name: string;
  count: number;
  active: boolean;
  custom: boolean;
  onOpen: () => void;
  onRename: () => void;
  onRemove: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState(false);
  useDropTarget(ref, ["library-item"], {
    onOver: () => setOver(true),
    onLeave: () => setOver(false),
    onDrop: (_pt, p) => {
      setOver(false);
      void updateShow((d) => {
        const x = d.presentations.find((y) => y.id === p.data);
        if (x) x.library = BUILT_IN_LIBRARIES.includes(name) && libraryOf({ ...x, library: "" }) === name ? "" : name;
      });
    },
  });
  return (
    <div ref={ref} className={`pp-lib-head ${active ? "active" : ""} ${over ? "drop-over" : ""}`} onClick={onOpen} title="Open this library · drop a presentation here to file it">
      <span className="pp-lib-icon">{libIcon(name)}</span>
      <span className="grow ellipsis">{name}</span>
      <span className="pp-lib-count">{count}</span>
      {custom && (
        <>
          <button
            className="icon"
            title="Rename library"
            onClick={(e) => {
              e.stopPropagation();
              onRename();
            }}
          >
            ✎
          </button>
          <button
            className="icon"
            title="Remove library (keeps its presentations)"
            onClick={(e) => {
              e.stopPropagation();
              onRemove();
            }}
          >
            ✕
          </button>
        </>
      )}
    </div>
  );
}

async function toggleShare(p: Presentation) {
  try {
    if (p.shared) {
      if (await confirmDialog(`Stop keeping “${p.title}” in step with the shared folder? It stays here and in the folder; changes just won't travel any more.`))
        await api.sharedUnlink(p.id);
      return;
    }
    let st = await api.sharedStatus();
    if (!st.folder) {
      const chosen = await chooseSharedFolder();
      if (!chosen) return;
      st = chosen;
    }
    await api.sharedPublish(p.id);
    pushLog("info", `Shared “${p.title}” — it's in ☁ Shared on every computer using that folder`);
  } catch (e) {
    pushLog("warn", String(e));
  }
}

function LibraryRow({
  where,
  match,
  p,
  selected,
  onSelect,
}: {
  /** Search results: which library it's in. */
  where?: string;
  /** Search results: the lyric line / writers / CCLI # that matched ("" = the title). */
  match?: string;
  p: Presentation;
  selected: boolean;
  onSelect: (id: number) => void;
}) {
  return (
    <li
      className={selected ? "sel" : ""}
      onPointerDown={(e) => {
        if ((e.target as HTMLElement).closest("button")) return;
        startDrag(e, { kind: "library-item", data: p.id, label: p.title });
      }}
      onClick={() => !wasDragging() && onSelect(p.id)}
    >
      <span className={`kind-dot ${p.kind}`} />
      <span className="grow ellipsis">
        {p.title}
        {match && <small className="pp-lib-match ellipsis">{match}</small>}
      </span>
      {where && <small className="pp-lib-where">{where}</small>}
      <small>{p.slides.length}</small>
      <button
        className={`icon pp-share ${p.shared ? "on" : ""}`}
        title={p.shared ? "Shared — kept in step with the shared folder. Click to stop." : "Share to the shared folder (use it on another computer)"}
        onClick={(e) => {
          e.stopPropagation();
          void toggleShare(p);
        }}
      >
        ☁
      </button>
      <button
        className="icon"
        title="Add to service"
        onClick={(e) => {
          e.stopPropagation();
          void updateShow((d) => void d.playlist.push(p.id));
        }}
      >
        +
      </button>
      <button
        className="icon"
        title="Delete from library"
        onClick={(e) => {
          e.stopPropagation();
          void confirmDialog(`Delete “${p.title}” from the library?`).then(
            (yes) => {
              if (yes)
                void updateShow((d) => {
                  d.presentations = d.presentations.filter(
                    (x) => x.id !== p.id,
                  );
                  d.playlist = d.playlist.filter((x) => x !== p.id);
                });
            },
          );
        }}
      >
        🗑
      </button>
    </li>
  );
}

// ─────────────────────────────────────────────── Services (shows on this computer)

const stem = (path: string) =>
  path
    .split(/[\\/]/)
    .pop()
    ?.replace(/(\.show)?\.json$/i, "") ?? path;

function when(ms: number) {
  const d = new Date(ms);
  const days = Math.floor((Date.now() - ms) / 86_400_000);
  if (days < 1)
    return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (days < 7) return d.toLocaleDateString([], { weekday: "short" });
  return d.toLocaleDateString([], { month: "short", day: "numeric" });
}

export function useRecentShows(show: Show) {
  const [list, setList] = useState<RecentShow[]>([]);
  const refresh = () =>
    void api
      .recentShows()
      .then((l) => setList(l ?? []))
      .catch(() => {});
  useEffect(() => {
    refresh();
    // Saves from the top bar (Save / Open) land here within a few seconds.
    const t = setInterval(refresh, 4000);
    return () => clearInterval(t);
  }, [show.name]);
  return { list, refresh };
}

export function ServicesActions({ refresh, onPlanningCenter }: { refresh: () => void; onPlanningCenter: () => void }) {
  return (
    <>
      <button className="icon" title="Import a plan from Planning Center Services" onClick={onPlanningCenter}>
        ⇣ PCO
      </button>
      <button
        className="icon"
        title="Save the open show as a new service file"
        onClick={async () => {
          const path = await showFiles.save("Sunday service.json");
          if (!path) return;
          await api
            .saveShow(path)
            .then(() => pushLog("info", `Saved ${stem(path)}`))
            .catch((e) => pushLog("warn", String(e)));
          refresh();
        }}
      >
        + Save as
      </button>
      <button
        className="icon"
        title="Open a show file from disk"
        onClick={async () => {
          const path = await showFiles.open();
          if (!path) return;
          await api.openShow(path).catch((e) => pushLog("warn", String(e)));
          refresh();
        }}
      >
        Open…
      </button>
    </>
  );
}

export function ServicesBody({
  list,
  refresh,
}: {
  list: RecentShow[];
  refresh: () => void;
}) {
  const current = list.find((r) => r.current);
  const switchTo = async (r: RecentShow) => {
    if (r.current || wasDragging()) return;
    if (!r.exists)
      return pushLog(
        "warn",
        `“${stem(r.path)}” isn't at ${r.path} any more — was it moved or deleted?`,
      );
    if (current) {
      // Keep the open service's changes before switching (like ProPresenter, which saves as you go).
      try {
        await api.saveShow();
      } catch (e) {
        pushLog("warn", `Couldn't save “${stem(current.path)}” first: ${e}`);
        return;
      }
    } else if (
      !(await confirmDialog(
        `Open “${stem(r.path)}”?\n\nThe show that's open now has never been saved to a file, so any changes to it will be lost. Cancel, then use Save first to keep them.`,
      ))
    ) {
      return;
    }
    try {
      await api.openShow(r.path);
      pushLog("info", `Opened ${stem(r.path)}`);
    } catch (e) {
      pushLog("warn", String(e));
    }
    refresh();
  };
  return (
    <ul className="pp-list pp-services">
      {list.map((r) => (
        <li
          key={r.path}
          className={`${r.current ? "sel" : ""} ${r.exists ? "" : "missing"}`}
          onClick={() => void switchTo(r)}
          title={r.path}
        >
          <span className="pp-svc-icon">{r.current ? "●" : "▢"}</span>
          <span className="grow ellipsis">{stem(r.path)}</span>
          <small className="muted">
            {r.exists ? when(r.used_at) : "moved?"}
          </small>
          <button
            className="icon"
            title="Take off this list (the file stays on disk)"
            onClick={(e) => {
              e.stopPropagation();
              void api.forgetRecentShow(r.path).then(refresh);
            }}
          >
            ✕
          </button>
        </li>
      ))}
      {list.length === 0 && (
        <li className="muted hint">
          Shows you save or open appear here — click one to switch to it.
        </li>
      )}
    </ul>
  );
}

// ─────────────────────────────────────────────── Service (the open show's running order)

export function ServiceBody({
  show,
  playlist,
  current,
  liveId,
  libraryOnly,
  onSelect,
}: {
  show: Show;
  playlist: Presentation[];
  current?: number;
  liveId?: number;
  libraryOnly: number | null;
  onSelect: (id: number) => void;
}) {
  const [dragOver, setDragOver] = useState<number | null>(null);
  const listRef = useRef<HTMLOListElement>(null);
  void show;

  // Drag service items to reorder; drag library items in to add.
  useDropTarget(listRef, ["service-item", "library-item"], {
    onOver: (pt) => {
      const rows = [
        ...(listRef.current?.querySelectorAll("li[data-i]") ?? []),
      ] as HTMLElement[];
      const i = rows.findIndex(
        (r) => pt.y < r.getBoundingClientRect().top + r.offsetHeight / 2,
      );
      setDragOver(i < 0 ? rows.length : i);
    },
    onLeave: () => setDragOver(null),
    onDrop: (_pt, p) => {
      const to = dragOver ?? playlist.length;
      setDragOver(null);
      void updateShow((d) => {
        if (p.kind === "service-item") {
          const from = p.data as number;
          const [x] = d.playlist.splice(from, 1);
          d.playlist.splice(to > from ? to - 1 : to, 0, x);
        } else d.playlist.splice(to, 0, p.data as number);
      });
    },
  });

  return (
    <ol className="pp-list" ref={listRef}>
      {playlist.map((p, i) => (
        <li
          key={`${p.id}-${i}`}
          data-i={i}
          className={`${p.kind === "header" ? "pp-header-item" : ""} ${p.id === current && libraryOnly == null ? "sel" : ""} ${p.id === liveId ? "live" : ""} ${dragOver === i ? "drop-before" : ""}`}
          onPointerDown={(e) => {
            if ((e.target as HTMLElement).closest("button, input")) return;
            startDrag(e, { kind: "service-item", data: i, label: p.title });
          }}
          onClick={() =>
            !wasDragging() && p.kind !== "header" && onSelect(p.id)
          }
        >
          {p.kind === "header" ? (
            <input
              className="pp-header-input"
              value={p.title}
              onChange={(e) =>
                updateShow((d) => {
                  const x = d.presentations.find((y) => y.id === p.id);
                  if (x) x.title = e.target.value;
                })
              }
            />
          ) : (
            <>
              <span className={`kind-dot ${p.kind}`} />
              <span className="grow ellipsis">{p.title}</span>
              <small className="muted ellipsis pp-theme-hint">{p.theme}</small>
            </>
          )}
          <button
            className="icon"
            title="Remove from service (stays in the Library)"
            onClick={(e) => {
              e.stopPropagation();
              void updateShow((d) => {
                d.playlist.splice(i, 1);
                if (p.kind === "header")
                  d.presentations = d.presentations.filter(
                    (x) => x.id !== p.id,
                  );
              });
            }}
          >
            −
          </button>
        </li>
      ))}
      {dragOver === playlist.length && <li className="drop-before end" />}
      {playlist.length === 0 && (
        <li className="muted hint">
          Drag songs here from the Library, or press + on one
        </li>
      )}
    </ol>
  );
}

export { stem as serviceName };
