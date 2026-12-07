// Main window: songs the Downloads watcher found (src-tauri song_watch.rs → `song-file-found`).
// New songs go straight into the Library's Inbox with a toast: Add to service / Edit / Undo.
// A song that's already there (same CCLI number) asks first: Update it / Keep both / Skip.

import { useEffect, useState } from "react";
import { on } from "./bridge";
import { getEngine, pushLog } from "./store";
import { INBOX, addToService, adoptLicense, fileSong, findDuplicate, removeSong, requestReview, type DupChoice } from "./songInbox";
import type { FoundSong } from "./types";

interface Toast {
  key: number;
  found: FoundSong;
  /** Filed as this song id (null while asking about a duplicate). */
  id: number | null;
  dup: { id: number; title: string } | null;
  inService?: boolean;
  done?: string;
  /** It updated a song that was already there — Undo would delete that song, so it isn't offered. */
  replaced?: boolean;
}

const HIDE_AFTER_MS = 20_000;
let nextKey = 1;
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export default function SongToasts({ onEdit }: { onEdit: () => void }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const patch = (key: number, t: Partial<Toast>) => setToasts((all) => all.map((x) => (x.key === key ? { ...x, ...t } : x)));
  const close = (key: number) => setToasts((all) => all.filter((x) => x.key !== key));
  const later = (key: number, ms = HIDE_AFTER_MS) => setTimeout(() => close(key), ms);

  useEffect(
    () =>
      on("ccli-download", (d) => {
        const name = fileName(d.file);
        if (d.outcome === "opened") pushLog("info", `Downloaded ${name} from SongSelect — opened it (it isn't a lyrics file)`);
        else if (d.outcome === "failed") pushLog("warn", `SongSelect download ${name ? `“${name}” ` : ""}failed: ${d.error ?? "unknown error"}`);
      }),
    [],
  );
  useEffect(
    () =>
      on("song-file-found", async (found) => {
        const show = getEngine().show;
        const p = found.file.presentation;
        if (!show || !p) return;
        const key = nextKey++;
        const dup = findDuplicate(show, p);
        if (dup) {
          setToasts((all) => [...all, { key, found, id: null, dup: { id: dup.id, title: dup.title } }]);
          return;
        }
        const id = await fileSong(p, { library: INBOX });
        await adoptLicense(getEngine().show, found.file.song);
        pushLog("info", `Imported “${p.title}” from ${fileName(found.file.path)} into ${INBOX}`);
        setToasts((all) => [...all, { key, found, id, dup: null }]);
        later(key);
      }),
    [],
  );

  const answer = async (t: Toast, choice: DupChoice) => {
    const p = t.found.file.presentation!;
    if (choice === "skip") {
      patch(t.key, { done: "Skipped" });
      later(t.key, 2500);
      return;
    }
    const id = await fileSong(p, { library: INBOX, replace: choice === "update" ? t.dup!.id : null });
    await adoptLicense(getEngine().show, t.found.file.song);
    patch(t.key, { id, dup: null, replaced: choice === "update", done: choice === "update" ? "Updated" : "Added a second copy" });
    later(t.key);
  };

  if (!toasts.length) return null;
  return (
    <div className="song-toasts" role="status">
      {toasts.map((t) => {
        const p = t.found.file.presentation!;
        return (
          <div key={t.key} className="song-toast">
            <div className="song-toast-head">
              <span className="song-toast-icon">♫</span>
              <div className="grow">
                <b>{p.title}</b>{" "}
                {t.dup ? (
                  <span className="muted">is already in your library{p.ccli ? ` (CCLI #${p.ccli})` : ""}</span>
                ) : (
                  <span className="muted">
                    {t.done ? `${t.done} · ` : "imported · "}
                    {INBOX}
                  </span>
                )}
                <small className="muted ellipsis">
                  {fileName(t.found.file.path)}
                  {t.found.moved_to ? " → Imported folder" : ""}
                </small>
              </div>
              <button className="icon" title="Close" onClick={() => close(t.key)}>
                ✕
              </button>
            </div>
            <div className="row song-toast-actions">
              {t.dup ? (
                <>
                  <button className="primary" title={`Replace the words of “${t.dup.title}” (its cues, theme and saved orders are kept)`} onClick={() => void answer(t, "update")}>
                    Update it
                  </button>
                  <button onClick={() => void answer(t, "keep")}>Keep both</button>
                  <button onClick={() => void answer(t, "skip")}>Skip</button>
                </>
              ) : t.done === "Skipped" ? null : (
                <>
                  <button
                    className="primary"
                    disabled={t.inService}
                    onClick={() => {
                      if (t.id == null) return;
                      void addToService(t.id);
                      patch(t.key, { inService: true });
                    }}
                  >
                    {t.inService ? "✓ In the service" : "Add to service"}
                  </button>
                  <button
                    onClick={() => {
                      if (!t.found.file.song) return;
                      requestReview({ song: t.found.file.song, file: fileName(t.found.file.path), replaceId: t.id });
                      onEdit();
                      close(t.key);
                    }}
                  >
                    Edit
                  </button>
                  {!t.replaced && (
                    <button
                      onClick={() => {
                        if (t.id != null) void removeSong(t.id);
                        close(t.key);
                      }}
                    >
                      Undo
                    </button>
                  )}
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
