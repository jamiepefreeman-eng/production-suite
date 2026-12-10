// Media folders + media bin (bottom), and the right-hand tabs:
// Audio · Props · Timers · Macros · Slide actions.

import MidiTriggersTab from "./MidiTriggers";
import LyricFollowPanel from "./LyricFollow";
import MediaSearch from "./MediaSearch";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { confirmDialog, mediaUrl, pickMediaFiles } from "../../shared/bridge";
import { startDrag, useDropTarget, wasDragging } from "../../shared/drag";
import { listVideoInputs, type VideoInput } from "../../shared/inputs";
import { pushLog, send, updateShow, useEngine } from "../../shared/store";
import type { ClearLayer, Macro, MediaItem, MediaKind, Prop, Show, SlideTrigger } from "../../shared/types";
import { CountdownText, MediaFill, SlideRender, mediaById } from "./render";
import MediaInspector from "./MediaInspector";
import { STRIP_FRAMES, stripFor, useStripVersion, useVideoThumbs } from "./mediaThumbs";
import type { SlideRef } from "./PresenterApp";

export type Folder = { kind: "all" | "visual" | "audio" | "input" } | { kind: "playlist"; index: number };

export function triggerLabel(t: SlideTrigger, show?: Show | null): string {
  const m = (id: number | null) => (id == null ? "none" : (show?.media.find((x) => x.id === id)?.name ?? `#${id}`));
  switch (t.type) {
    case "lighting_cue":
      return `💡 Cue ${t.cue}`;
    case "lighting_text":
      return `💡 “${t.text}”`;
    case "blackout":
      return "💡 Blackout";
    case "mixer":
      return t.command.type === "recall_scene" ? `🎚 Scene ${t.command.scene}` : `🎚 ${t.command.type}`;
    case "media":
      return t.media == null ? "▣ Clear media" : `▣ ${m(t.media)}`;
    case "audio":
      return t.audio == null ? "♪ Stop audio" : `♪ ${m(t.audio)}`;
    case "prop":
      return `${t.on ? "◆" : "◇"} ${show?.props.find((p) => p.id === t.prop)?.name ?? `Prop ${t.prop}`}`;
    case "macro":
      return `⚡ ${show?.macros.find((x) => x.id === t.id)?.name ?? `Macro ${t.id}`}`;
    case "clear":
      return `✕ Clear ${t.layer}`;
    case "effect":
      return `💡 ${t.on ? "Start" : "Stop"} ${show?.effects.find((e) => e.id === t.effect)?.name ?? `effect ${t.effect}`}`;
    case "tempo":
      return `♩ Tempo ${Math.round(t.bpm * 10) / 10} BPM`;
    case "match_background": {
      const extra = [t.fade_ms != null ? `${t.fade_ms / 1000}s` : "", t.groups.length ? t.groups.join(", ") : ""].filter(Boolean).join(" · ");
      return `🎨 Match background ${t.on ? "on" : "off"}${extra ? ` (${extra})` : ""}`;
    }
  }
}

const kindOf = (path: string): MediaKind | null => {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp"].includes(ext)) return "image";
  if (["mp4", "mov", "m4v", "webm"].includes(ext)) return "video";
  if (["mp3", "wav", "m4a", "aac", "ogg", "flac"].includes(ext)) return "audio";
  return null;
};

async function importMedia(show: Show, intoPlaylist?: number) {
  const paths = await pickMediaFiles();
  if (!paths.length) return;
  await addMediaPaths(show, paths, intoPlaylist);
}

/** Add image / video / audio files to the media bin (skips ones already there and other file types). */
export async function addMediaPaths(show: Show, paths: string[], intoPlaylist?: number) {
  let id = Math.max(0, ...show.media.map((m) => m.id));
  const items: MediaItem[] = [];
  for (const path of paths) {
    const kind = kindOf(path);
    if (!kind || show.media.some((m) => m.path === path)) continue;
    items.push({ id: ++id, name: path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, ""), path, kind });
  }
  if (items.length)
    await updateShow((d) => {
      d.media.push(...items);
      if (intoPlaylist != null) d.media_playlists[intoPlaylist]?.items.push(...items.map((i) => i.id));
    });
  pushLog("info", `Added ${items.length} file(s) to the media bin`);
}

// ─────────────────────────────────────────────── Media folders (left bottom)

export function MediaFolders({
  show,
  folder,
  setFolder,
  bare = false,
  naming: namingProp,
  setNaming: setNamingProp,
}: {
  show: Show;
  folder: Folder;
  setFolder: (f: Folder) => void;
  /** Inside a resizable pane: no own title bar (the pane has one). */
  bare?: boolean;
  naming?: boolean;
  setNaming?: (v: boolean) => void;
}) {
  const [namingLocal, setNamingLocal] = useState(false);
  const naming = namingProp ?? namingLocal;
  const setNaming = setNamingProp ?? setNamingLocal;
  const fixed: [Folder["kind"], string, string][] = [
    ["all", "▦", "All media"],
    ["visual", "▣", "Images & video"],
    ["input", "◉", "Video inputs"],
    ["audio", "♪", "Audio"],
  ];
  const list = (
      <ul className="pp-list">
        {fixed.map(([k, icon, label]) => (
          <li key={k} className={folder.kind === k ? "sel" : ""} onClick={() => setFolder({ kind: k } as Folder)}>
            <span className="pp-folder-icon">{icon}</span>
            {label}
          </li>
        ))}
        {show.media_playlists.map((pl, i) => (
          <FolderRow key={i} index={i} name={pl.name} count={pl.items.length} selected={folder.kind === "playlist" && folder.index === i} onSelect={() => setFolder({ kind: "playlist", index: i })} />
        ))}
        {naming && (
          <li>
            <input
              autoFocus
              placeholder="Playlist name"
              onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
              onBlur={(e) => {
                setNaming(false);
                const name = e.target.value.trim();
                if (name) void updateShow((d) => void d.media_playlists.push({ name, items: [] }));
              }}
            />
          </li>
        )}
      </ul>
  );
  if (bare) return list;
  return (
    <div className="pp-section pp-folders">
      <header>
        <h3>Media</h3>
        <span className="grow" />
        <button className="icon" title="New media playlist" onClick={() => setNaming(true)}>
          +
        </button>
      </header>
      {list}
    </div>
  );
}

function FolderRow({ index, name, count, selected, onSelect }: { index: number; name: string; count: number; selected: boolean; onSelect: () => void }) {
  const ref = useRef<HTMLLIElement>(null);
  const [over, setOver] = useState(false);
  useDropTarget(ref, ["media"], {
    onOver: () => setOver(true),
    onLeave: () => setOver(false),
    onDrop: (_pt, p) => {
      setOver(false);
      void updateShow((d) => {
        const pl = d.media_playlists[index];
        if (pl && !pl.items.includes(p.data as number)) pl.items.push(p.data as number);
      });
    },
  });
  return (
    <li ref={ref} className={`${selected ? "sel" : ""} ${over ? "drop-over" : ""}`} onClick={onSelect}>
      <span className="pp-folder-icon">▤</span>
      <span className="grow ellipsis">{name}</span>
      <small>{count}</small>
      <button
        className="icon"
        title="Delete playlist (media stays in the bin)"
        onClick={(e) => {
          e.stopPropagation();
          void updateShow((d) => void d.media_playlists.splice(index, 1));
        }}
      >
        ✕
      </button>
    </li>
  );
}

// ─────────────────────────────────────────────── Media bin (one overlay: folders · grid · preview · import)

const BIN_PREF = "presenter.mediabin.v1";
interface BinPrefs {
  folder: Folder;
  /** Scroll position per folder ("all", "visual", "playlist:2"…). */
  scroll: Record<string, number>;
}
const folderKey = (f: Folder) => (f.kind === "playlist" ? `playlist:${f.index}` : f.kind);
function readBinPrefs(): BinPrefs {
  try {
    const v = JSON.parse(localStorage.getItem(BIN_PREF) ?? "null") as BinPrefs | null;
    if (v && v.folder && v.scroll) return v;
  } catch {
    /* private window / bad JSON */
  }
  return { folder: { kind: "all" }, scroll: {} };
}
function writeBinPrefs(p: BinPrefs) {
  try {
    localStorage.setItem(BIN_PREF, JSON.stringify(p));
  } catch {
    /* private window */
  }
}

/**
 * The media bin: hidden until the toolbar's Media button opens it; it then lies OVER the bottom of the
 * left and centre columns (nothing underneath moves). Media button again or Esc closes it. Remembers the
 * last folder and each folder's scroll position (localStorage) across closing and restarting.
 */
export function MediaBin({ show, height, onResize, onClose }: { show: Show; height: number; onResize: (h: number) => void; onClose: () => void }) {
  const { layers } = useEngine();
  const prefs = useRef<BinPrefs>(readBinPrefs());
  const [folder, setFolderRaw] = useState<Folder>(() => {
    const f = prefs.current.folder;
    return f.kind === "playlist" && !show.media_playlists[f.index] ? { kind: "all" } : f;
  });
  const [q, setQ] = useState("");
  const [inputs, setInputs] = useState<VideoInput[] | null>(null);
  const [size, setSize] = useState(140);
  const [finding, setFinding] = useState(false);
  const [lightsFor, setLightsFor] = useState<number | null>(null);
  const [naming, setNaming] = useState(false);
  const [preview, setPreview] = useState<number | null>(null);
  /** The pointer is over the previewed tile or the preview itself: only then does a video preview play. */
  const [hovering, setHovering] = useState(false);
  const [inspect, setInspect] = useState<number | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  useVideoThumbs(show);
  useStripVersion(); // re-render as moving previews arrive

  const setFolder = (f: Folder) => {
    flushScroll();
    setFolderRaw(f);
    prefs.current = { ...prefs.current, folder: f };
    writeBinPrefs(prefs.current);
  };
  // Put each folder back where it was scrolled to.
  useLayoutEffect(() => {
    if (grid.current) grid.current.scrollTop = prefs.current.scroll[folderKey(folder)] ?? 0;
  }, [folder]);
  // Remember the scroll position (debounced, and once more when the bin closes).
  const saveScroll = useRef<number | null>(null);
  const lastTop = useRef<{ key: string; top: number } | null>(null);
  const flushScroll = () => {
    if (saveScroll.current != null) window.clearTimeout(saveScroll.current);
    saveScroll.current = null;
    const l = lastTop.current;
    if (!l) return;
    prefs.current = { ...prefs.current, scroll: { ...prefs.current.scroll, [l.key]: l.top } };
    writeBinPrefs(prefs.current);
  };
  const onScroll = () => {
    if (!grid.current) return;
    lastTop.current = { key: folderKey(folder), top: grid.current.scrollTop };
    if (saveScroll.current != null) window.clearTimeout(saveScroll.current);
    saveScroll.current = window.setTimeout(flushScroll, 150);
  };
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => flushScroll, []);

  // Esc closes the bin — but first closes its own pop-ups, and never cancels a drag in progress.
  const popup = finding || lightsFor != null || inputs != null || naming || inspect != null;
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.body.classList.contains("dragging")) return;
      if (document.querySelector(".modal-back")) return;
      // Claim the key so the app-wide "Esc clears the slide" shortcut leaves the live slide alone.
      e.preventDefault();
      if (popup) {
        setFinding(false);
        setLightsFor(null);
        setInputs(null);
        setInspect(null);
        return;
      }
      onClose();
    };
    // Capture phase: runs before the app's own (bubbling) window listener.
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [popup, onClose]);

  const items = show.media.filter((m) => {
    if (q && !m.name.toLowerCase().includes(q.toLowerCase())) return false;
    switch (folder.kind) {
      case "all":
        return true;
      case "visual":
        return m.kind === "image" || m.kind === "video";
      case "audio":
        return m.kind === "audio";
      case "input":
        return m.kind === "input";
      case "playlist":
        return show.media_playlists[folder.index]?.items.includes(m.id) ?? false;
    }
  });
  const title =
    folder.kind === "playlist" ? (show.media_playlists[folder.index]?.name ?? "Playlist") : { all: "All media", visual: "Images & video", audio: "Audio", input: "Video inputs" }[folder.kind];
  const shown = show.media.find((m) => m.id === preview) ?? show.media.find((m) => m.id === layers.media) ?? items[0] ?? null;
  const inspected = inspect != null ? (show.media.find((m) => m.id === inspect) ?? null) : null;
  const videoOnScreen = show.media.find((m) => m.id === layers.media)?.kind === "video";

  const startResize = (e: React.PointerEvent) => {
    const y0 = e.clientY;
    const h0 = height;
    const max = Math.max(200, window.innerHeight - 160);
    const move = (ev: PointerEvent) => onResize(Math.max(140, Math.min(max, h0 - (ev.clientY - y0))));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const addInput = async () => {
    try {
      setInputs(await listVideoInputs());
    } catch (e) {
      pushLog("warn", String((e as Error).message ?? e));
    }
  };

  const isLive = (m: MediaItem) => layers.media === m.id || layers.audio === m.id;
  const activate = (m: MediaItem) =>
    m.kind === "audio"
      ? send({ type: "play_audio", audio: layers.audio === m.id ? null : m.id, looped: false })
      : send({ type: "set_media", media: layers.media === m.id ? null : m.id });
  const remove = (m: MediaItem) => {
    if (folder.kind === "playlist")
      void updateShow((d) => {
        const pl = d.media_playlists[folder.index];
        if (pl) pl.items = pl.items.filter((x) => x !== m.id);
      });
    else
      void confirmDialog(`Remove “${m.name}” from the bin?`).then((yes) => {
        if (!yes) return;
        void updateShow((d) => {
          d.media = d.media.filter((x) => x.id !== m.id);
          for (const pl of d.media_playlists) pl.items = pl.items.filter((x) => x !== m.id);
          for (const t of d.themes) if (t.background_media === m.id) t.background_media = null;
          for (const pr of d.props) if (pr.media === m.id) pr.media = null;
        });
      });
  };

  return (
    <section className="pp-mediabin" style={{ ["--tile" as string]: `${size}px` }} aria-label="Media bin">
      <div className="pp-bin-resize" onPointerDown={startResize} title="Drag to resize" />
      <div className="pp-bin-head">
        <b className="pp-mb-title">▣ Media</b>
        <span className="muted">›</span>
        <b>{title}</b>
        <small className="muted">{items.length}</small>
        <span className="grow" />
        <input className="pp-bin-filter" placeholder="Filter" value={q} onChange={(e) => setQ(e.target.value)} />
        <button className={`small ${finding ? "on" : ""}`} onClick={() => setFinding(!finding)} title="Describe a background and let AI find it in the bin">
          ✦ Find
        </button>
        {folder.kind === "input" ? (
          <button className="small" onClick={addInput}>
            + Add video input…
          </button>
        ) : (
          <button className="small primary" onClick={() => importMedia(show, folder.kind === "playlist" ? folder.index : undefined)}>
            + Import files…
          </button>
        )}
        <input type="range" min={90} max={260} value={size} onChange={(e) => setSize(Number(e.target.value))} title="Thumbnail size" />
        <button className="icon" onClick={onClose} title="Close the media bin (Esc)">
          ✕
        </button>
      </div>
      {finding && <MediaSearch show={show} onClose={() => setFinding(false)} />}
      {lightsFor != null && show.media.some((m) => m.id === lightsFor) && (
        <MediaCuesEditor show={show} media={show.media.find((m) => m.id === lightsFor)!} onClose={() => setLightsFor(null)} />
      )}
      {inputs && (
        <div className="pp-inputs">
          <b>Connected video inputs</b>
          {inputs.length === 0 && <span className="muted">None found — plug in the capture card / camera and try again.</span>}
          {inputs.map((d) => (
            <button
              key={d.deviceId}
              disabled={show.media.some((m) => m.kind === "input" && m.path === d.label)}
              onClick={() => {
                void updateShow((x) => void x.media.push({ id: Math.max(0, ...x.media.map((m) => m.id)) + 1, name: d.label, path: d.label, kind: "input" }));
                setInputs(null);
              }}
            >
              ◉ {d.label}
            </button>
          ))}
          <small className="muted">NDI: install the free NDI Tools and run “NDI Webcam” — it appears here as a camera.</small>
          <button className="icon" onClick={() => setInputs(null)}>
            ✕
          </button>
        </div>
      )}
      <div className={`pp-mb-body ${inspected ? "inspecting" : ""}`}>
        <aside className="pp-mb-folders">
          <div className="pp-mb-folders-head">
            <small className="muted">FOLDERS</small>
            <span className="grow" />
            <button className="icon" title="New media playlist (drag media onto it)" onClick={() => setNaming(true)}>
              +
            </button>
          </div>
          <MediaFolders show={show} folder={folder} setFolder={setFolder} bare naming={naming} setNaming={setNaming} />
        </aside>
        <div className="pp-bin-grid" ref={grid} onScroll={onScroll}>
          {items.map((m) => (
            <div
              key={m.id}
              className={`pp-media ${isLive(m) ? "live" : ""} ${shown?.id === m.id ? "previewing" : ""} kind-${m.kind}`}
              onPointerDown={(e) => {
                if ((e.target as HTMLElement).closest("button")) return;
                startDrag(e, { kind: "media", data: m.id, label: `${m.kind === "audio" ? "♪" : "▣"} ${m.name}` });
              }}
              onMouseEnter={() => (setPreview(m.id), setHovering(true))}
              onMouseLeave={() => setHovering(false)}
              onClick={() => !wasDragging() && activate(m)}
              onContextMenu={(e) => {
                e.preventDefault();
                setInspect(m.id);
              }}
              title={`${m.name} — click to put on screen (or play), drag onto a slide or a playlist`}
            >
              <BinThumb m={m} quiet={videoOnScreen} />
              {!!m.triggers?.length && (
                <div className="pp-media-cues" title={m.triggers.map((t) => triggerLabel(t, show)).join(" · ")}>
                  {triggerLabel(m.triggers[0], show)}
                  {m.triggers.length > 1 && ` +${m.triggers.length - 1}`}
                </div>
              )}
              <div className="pp-media-name">
                <span className="ellipsis grow">{m.name}</span>
                {m.kind !== "audio" && (
                  <button
                    className={`icon pp-media-gear ${inspect === m.id ? "on" : ""}`}
                    title="Inspector: effects, transition, playback (or right-click the tile)"
                    onClick={(e) => {
                      e.stopPropagation();
                      setInspect(inspect === m.id ? null : m.id);
                    }}
                  >
                    ⚙
                  </button>
                )}
                {m.kind !== "audio" && (
                  <button
                    className={`icon pp-media-light ${m.triggers?.length ? "on" : ""}`}
                    title="Lighting (and other cues) that go with this background — they run whenever it goes on screen"
                    onClick={(e) => {
                      e.stopPropagation();
                      setLightsFor(m.id);
                    }}
                  >
                    💡
                  </button>
                )}
                <button
                  className="icon"
                  title={folder.kind === "playlist" ? "Remove from this playlist" : "Remove from bin (file isn't deleted)"}
                  onClick={(e) => {
                    e.stopPropagation();
                    remove(m);
                  }}
                >
                  ✕
                </button>
              </div>
            </div>
          ))}
          {items.length === 0 && (
            <div className="muted pp-bin-empty">
              {q
                ? `Nothing in ${title} matches “${q}”.`
                : folder.kind === "input"
                  ? "Add a capture card or camera with “+ Add video input…”. Use it like any background: click it, or drag it onto a slide."
                  : folder.kind === "playlist"
                    ? "Empty playlist — drag media from All media onto its name on the left, or import files straight into it."
                    : "Import images, video loops and audio with “+ Import files…” (or drop files onto the Presenter). Click to put on screen; drag onto a slide so it comes up with that slide."}
            </div>
          )}
        </div>
        <aside className={`pp-mb-preview ${inspected ? "inspecting" : ""}`}>
          {inspected ? (
            <MediaInspector item={inspected} isLive={isLive(inspected)} onClose={() => setInspect(null)} />
          ) : shown ? (
            <>
              <div
                className={`pp-mb-preview-pic ${isLive(shown) ? "live" : ""}`}
                onMouseEnter={() => setHovering(true)}
                onMouseLeave={() => setHovering(false)}
              >
                {shown.kind === "audio" ? (
                  <div className="media-fill pp-audio-thumb">♪</div>
                ) : (
                  // While a video is on screen, the preview shows the moving strip (a second player on the same
                  // file made the bin stall on macOS) and plays for real only while pointed at.
                  shown.kind === "video" && videoOnScreen && !hovering ? (
                    <VideoStill m={shown} moving />
                  ) : (
                    <MediaFill item={shown} play={shown.kind === "input" || shown.kind === "video"} />
                  )
                )}
              </div>
              <b className="ellipsis" title={shown.name}>
                {shown.name}
              </b>
              <small className="muted">
                {{ image: "Image", video: "Video loop", audio: "Audio", input: "Live video input" }[shown.kind]}
                {isLive(shown) && <span className="pp-mb-live"> · ON SCREEN</span>}
              </small>
              {shown.kind !== "input" && (
                <small className="muted ellipsis pp-mb-path" title={shown.path}>
                  {shown.path}
                </small>
              )}
              <div className="row">
                <button className={isLive(shown) ? "" : "primary"} onClick={() => activate(shown)}>
                  {isLive(shown) ? (shown.kind === "audio" ? "■ Stop" : "Take off") : shown.kind === "audio" ? "▶ Play" : "Show"}
                </button>
                {shown.kind !== "audio" && (
                  <button onClick={() => setLightsFor(shown.id)} title="Lighting that goes with this background">
                    💡 Cues
                  </button>
                )}
                {shown.kind !== "audio" && (
                  <button onClick={() => setInspect(shown.id)} title="Effects, transition and playback">
                    ⚙ Inspector
                  </button>
                )}
              </div>
            </>
          ) : (
            <small className="muted">Hover a tile to preview it here.</small>
          )}
        </aside>
      </div>
    </section>
  );
}

/** Bin thumbnail: still frame with its length; motion backgrounds play while you hover. */
/** A video without a player: its moving strip, else its still, else a ▶ placeholder. */
/** A video without a player: its still, or (`moving`) the strip of frames running. */
function VideoStill({ m, moving }: { m: MediaItem; moving?: boolean }) {
  const strip = stripFor(m.path);
  if (strip && (moving || !m.thumb))
    return (
      <div
        className={`media-fill media-strip ${moving ? "" : "paused"}`}
        style={{ backgroundImage: `url("${mediaUrl(strip)}")`, ["--frames" as string]: STRIP_FRAMES }}
      />
    );
  if (m.thumb) return <img className="media-fill" src={m.thumb} alt="" draggable={false} />;
  return <div className="media-fill pp-audio-thumb">▶</div>;
}

/** Bin tile: videos show a still; pointed at, they play (or, while a video is on screen, run their strip of frames —
 *  a second player on the same file made the bin stall on macOS). The preview column plays the one pointed at. */
function BinThumb({ m, quiet }: { m: MediaItem; quiet: boolean }) {
  const [hover, setHover] = useState(false);
  const [dur, setDur] = useState<number | null>(null);
  const fmt = (s: number) => `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`;
  const strip = m.kind === "video" ? stripFor(m.path) : null;
  return (
    <div className="pp-media-thumb" onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      {m.kind === "audio" ? (
        <div className="media-fill pp-audio-thumb">♪</div>
      ) : m.kind === "video" && (strip || m.thumb || quiet) && !(hover && !quiet) ? (
        <VideoStill m={m} moving={hover} />
      ) : (
        // Tiles stay plain (the inspector's look shows in the preview and on screen).
        <MediaFill item={m} plain play={m.kind === "input" || (m.kind === "video" && hover)} onDuration={m.thumb ? undefined : setDur} />
      )}
      {m.kind === "video" && (
        <span className="pp-media-dur">
          {dur && isFinite(dur) ? fmt(dur) : ""} <span title={m.settings?.end && m.settings.end !== "loop" ? "Plays once" : "Loops"}>{m.settings?.end && m.settings.end !== "loop" ? "→" : "⟲"}</span>
        </span>
      )}
    </div>
  );
}

// ─────────────────────────────────────────────── Right tabs

export function RightTabs({
  show,
  tab,
  setTab,
  selected,
  onCloseSlide,
}: {
  show: Show;
  tab: string;
  setTab: (t: string) => void;
  selected: SlideRef | null;
  onCloseSlide: () => void;
}) {
  const tabs: [string, string, string][] = [
    ["audio", "♪", "Audio"],
    ["props", "◆", "Props"],
    ["timers", "◷", "Timers"],
    ["macros", "⚡", "Macros"],
    ["slide", "⚙", "Slide"],
    ["follow", "◉", "Follow"],
    ["midi", "⇄", "MIDI"],
  ];
  return (
    <div className="pp-rtabs">
      <div className="pp-rtab-bar">
        {tabs.map(([k, icon, label]) => (
          <button key={k} className={tab === k ? "on" : ""} onClick={() => setTab(k)} title={label}>
            <span>{icon}</span>
            <small>{label}</small>
          </button>
        ))}
      </div>
      <div className="pp-rtab-body">
        {tab === "audio" && <AudioTab show={show} />}
        {tab === "props" && <PropsTab show={show} />}
        {tab === "timers" && <TimersTab />}
        {tab === "macros" && <MacrosTab show={show} />}
        {tab === "follow" && <LyricFollowPanel />}
        {tab === "midi" && <MidiTriggersTab show={show} />}
        {tab === "slide" && <SlideActions show={show} selected={selected} onClose={onCloseSlide} />}
      </div>
    </div>
  );
}

function AudioTab({ show }: { show: Show }) {
  const { layers } = useEngine();
  const [loop, setLoop] = useState(true);
  const items = show.media.filter((m) => m.kind === "audio");
  return (
    <div className="pp-audio-list">
      <label className="inline muted">
        <input type="checkbox" checked={loop} onChange={(e) => setLoop(e.target.checked)} /> Loop
      </label>
      {items.length === 0 && <div className="muted">Add walk-in music in the media bin (+ Add files…). It plays from this computer's sound output.</div>}
      {items.map((m) => {
        const on = layers.audio === m.id;
        return (
          <div key={m.id} className={`pp-audio ${on ? "live" : ""}`} onPointerDown={(e) => !(e.target as HTMLElement).closest("button") && startDrag(e, { kind: "media", data: m.id, label: `♪ ${m.name}` })}>
            <button className={on ? "danger on" : ""} onClick={() => send({ type: "play_audio", audio: on ? null : m.id, looped: loop })}>
              {on ? "■" : "▶"}
            </button>
            <span className="grow ellipsis">{m.name}</span>
            {on && layers.audio_loop && <small className="muted">loop</small>}
          </div>
        );
      })}
    </div>
  );
}

function TimersTab() {
  const { layers } = useEngine();
  const [label, setLabel] = useState("Service starts in");
  const [mins, setMins] = useState(5);
  const [audience, setAudience] = useState(true);
  const start = (m: number) => send({ type: "start_countdown", label, seconds: Math.round(m * 60), show_on_audience: audience });
  return (
    <div className="pp-timers">
      <input value={label} onChange={(e) => setLabel(e.target.value)} placeholder="Label" />
      <div className="row wrap">
        {[1, 2, 5, 10].map((m) => (
          <button key={m} onClick={() => start(m)}>
            {m} min
          </button>
        ))}
      </div>
      <div className="row">
        <input type="number" min={0.5} step={0.5} value={mins} onChange={(e) => setMins(Number(e.target.value))} />
        <span className="muted">min</span>
        <button className="primary" onClick={() => start(mins)}>
          Start
        </button>
      </div>
      <label className="inline muted">
        <input type="checkbox" checked={audience} onChange={(e) => setAudience(e.target.checked)} /> Show on audience screen
      </label>
      <div className="pp-timer-now">
        {layers.countdown ? (
          <>
            <span className="muted">{layers.countdown.label}</span>
            <b>
              <CountdownText c={layers.countdown} />
            </b>
            <button onClick={() => send({ type: "clear_countdown" })}>Clear</button>
          </>
        ) : (
          <span className="muted">No timer running. It always shows on the stage display.</span>
        )}
      </div>
    </div>
  );
}

// ── Props

function PropsTab({ show }: { show: Show }) {
  const { layers } = useEngine();
  const [editing, setEditing] = useState<number | null>(null);
  const prop = show.props.find((p) => p.id === editing);
  const add = () => {
    const id = Math.max(0, ...show.props.map((p) => p.id)) + 1;
    void updateShow(
      (d) =>
        void d.props.push({ id, name: `Prop ${id}`, media: null, text: "Text", x: 0.05, y: 0.8, w: 0.4, h: 0.1, color: "#ffffff", background: "#000000b3" }),
    );
    setEditing(id);
  };
  if (prop) return <PropEditor show={show} prop={prop} onClose={() => setEditing(null)} />;
  return (
    <div className="pp-props">
      <p className="muted">Click to show / hide over everything. Drag onto a slide to bring it up with that slide.</p>
      {show.props.map((p) => {
        const on = layers.props.includes(p.id);
        return (
          <div
            key={p.id}
            className={`pp-prop ${on ? "live" : ""}`}
            onPointerDown={(e) => !(e.target as HTMLElement).closest("button") && startDrag(e, { kind: "prop", data: p.id, label: `◆ ${p.name}` })}
            onClick={() => !wasDragging() && send({ type: "set_prop", prop: p.id, on: !on })}
          >
            <div className="pp-prop-thumb">
              <SlideRender text="" theme={{ name: "", font: "Inter", size: 1, color: "#fff", bold: true, uppercase: false, shadow: false, position: "center", background_color: "#16171b", background_media: null, dim: 0 }} props={[{ prop: p, media: mediaById(show, p.media) }]} />
            </div>
            <span className="grow ellipsis">{p.name}</span>
            <button
              className="icon"
              title="Edit"
              onClick={(e) => {
                e.stopPropagation();
                setEditing(p.id);
              }}
            >
              ✎
            </button>
          </div>
        );
      })}
      <button onClick={add}>+ New prop</button>
    </div>
  );
}

function PropEditor({ show, prop, onClose }: { show: Show; prop: Prop; onClose: () => void }) {
  const set = (patch: Partial<Prop>) =>
    updateShow((d) => {
      const x = d.props.find((y) => y.id === prop.id);
      if (x) Object.assign(x, patch);
    });
  const pct = (k: "x" | "y" | "w" | "h", label: string) => (
    <label className="inline muted">
      {label}
      <input type="number" min={0} max={100} value={Math.round(prop[k] * 100)} onChange={(e) => void set({ [k]: Math.max(0, Math.min(100, Number(e.target.value))) / 100 })} />%
    </label>
  );
  return (
    <div className="pp-prop-edit">
      <div className="row">
        <input className="grow" value={prop.name} onChange={(e) => void set({ name: e.target.value })} />
        <button onClick={onClose}>Done</button>
      </div>
      <div className="pp-preview">
        <SlideRender text="" theme={{ name: "", font: "Inter", size: 1, color: "#fff", bold: true, uppercase: false, shadow: false, position: "center", background_color: "#16171b", background_media: null, dim: 0 }} props={[{ prop, media: mediaById(show, prop.media) }]} />
      </div>
      <label>Text</label>
      <input value={prop.text} onChange={(e) => void set({ text: e.target.value })} />
      <label>Image / video</label>
      <select value={prop.media ?? ""} onChange={(e) => void set({ media: e.target.value ? Number(e.target.value) : null })}>
        <option value="">None</option>
        {show.media
          .filter((m) => m.kind !== "audio")
          .map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
      </select>
      <div className="row wrap">
        {pct("x", "Left")}
        {pct("y", "Top")}
        {pct("w", "Width")}
        {pct("h", "Height")}
      </div>
      <div className="row">
        <label className="inline muted">
          Text <input type="color" value={prop.color.slice(0, 7)} onChange={(e) => void set({ color: e.target.value })} />
        </label>
        <label className="inline muted">
          Box <input type="color" value={prop.background.slice(0, 7)} onChange={(e) => void set({ background: `${e.target.value}${prop.background.slice(7, 9) || "b3"}` })} />
        </label>
        <label className="inline muted">
          <input type="checkbox" checked={prop.background.slice(7, 9) !== "00"} onChange={(e) => void set({ background: `${prop.background.slice(0, 7)}${e.target.checked ? "b3" : "00"}` })} /> Box
        </label>
      </div>
      <button
        onClick={() =>
          void confirmDialog(`Delete prop “${prop.name}”?`).then((yes) => {
            if (!yes) return;
            onClose();
            void send({ type: "set_prop", prop: prop.id, on: false });
            void updateShow((d) => void (d.props = d.props.filter((x) => x.id !== prop.id)));
          })
        }
      >
        Delete prop
      </button>
    </div>
  );
}

// ── Macros

function MacrosTab({ show }: { show: Show }) {
  const [editing, setEditing] = useState<number | null>(null);
  const m = show.macros.find((x) => x.id === editing);
  if (m) return <MacroEditor show={show} m={m} onClose={() => setEditing(null)} />;
  return (
    <div className="pp-macros">
      <div className="pp-macro-grid">
        {show.macros.map((x) => (
          <div
            key={x.id}
            className="pp-macro"
            style={{ ["--mc" as string]: x.color }}
            onPointerDown={(e) => !(e.target as HTMLElement).closest("button") && startDrag(e, { kind: "macro", data: x.id, label: `⚡ ${x.name}` })}
            onClick={() => !wasDragging() && send({ type: "run_macro", id: x.id })}
            title={x.actions.map((a) => triggerLabel(a, show)).join(" · ")}
          >
            <b className="ellipsis">{x.name}</b>
            <small>{x.actions.length} actions</small>
            <button
              className="icon"
              title="Edit"
              onClick={(e) => {
                e.stopPropagation();
                setEditing(x.id);
              }}
            >
              ✎
            </button>
          </div>
        ))}
      </div>
      <button
        onClick={() => {
          const id = Math.max(0, ...show.macros.map((x) => x.id)) + 1;
          void updateShow((d) => void d.macros.push({ id, name: `Macro ${id}`, color: "#8b5cf6", actions: [] }));
          setEditing(id);
        }}
      >
        + New macro
      </button>
      <small className="muted">Click to run. Drag onto a slide to run it when the slide goes live.</small>
    </div>
  );
}

function MacroEditor({ show, m, onClose }: { show: Show; m: Macro; onClose: () => void }) {
  const set = (fn: (x: Macro) => void) =>
    updateShow((d) => {
      const x = d.macros.find((y) => y.id === m.id);
      if (x) fn(x);
    });
  return (
    <div className="pp-macro-edit">
      <div className="row">
        <input type="color" value={m.color.slice(0, 7)} onChange={(e) => void set((x) => void (x.color = e.target.value))} />
        <input className="grow" value={m.name} onChange={(e) => void set((x) => void (x.name = e.target.value))} />
        <button onClick={onClose}>Done</button>
      </div>
      <ActionList show={show} actions={m.actions} onChange={(actions) => set((x) => void (x.actions = actions))} excludeMacro={m.id} />
      <div className="row">
        <button onClick={() => send({ type: "run_macro", id: m.id })}>▶ Test</button>
        <span className="grow" />
        <button
          onClick={() =>
            void confirmDialog(`Delete macro “${m.name}”?`).then((yes) => {
              if (!yes) return;
              onClose();
              void updateShow((d) => void (d.macros = d.macros.filter((x) => x.id !== m.id)));
            })
          }
        >
          Delete
        </button>
      </div>
    </div>
  );
}

// ── Slide actions (and the action list shared with macros)

function SlideActions({ show, selected, onClose }: { show: Show; selected: SlideRef | null; onClose: () => void }) {
  const p = show.presentations.find((x) => x.id === selected?.p);
  const s = p?.slides.find((x) => x.id === selected?.s);
  if (!p || !s) return <p className="muted">Right-click a slide (or its ⚙) to choose what happens when it goes live: lights, mixer, media, props, macros.</p>;
  const setTriggers = (triggers: SlideTrigger[]) =>
    updateShow((d) => {
      const x = d.presentations.find((y) => y.id === p.id)?.slides.find((y) => y.id === s.id);
      if (x) x.triggers = triggers;
    });
  return (
    <div className="pp-slide-actions">
      <header className="row">
        <b className="grow ellipsis">
          {p.title} · {s.label}
        </b>
        <button className="icon" onClick={onClose}>
          ✕
        </button>
      </header>
      <ActionList show={show} actions={s.triggers} onChange={(t) => void setTriggers(t)} />
    </div>
  );
}

const CLEARS: ClearLayer[] = ["all", "slide", "media", "audio", "props", "timer", "lights"];

function ActionList({ show, actions, onChange, excludeMacro }: { show: Show; actions: SlideTrigger[]; onChange: (a: SlideTrigger[]) => void; excludeMacro?: number }) {
  const [text, setText] = useState("");
  const [scene, setScene] = useState(1);
  const [bpm, setBpm] = useState("120");
  const [matchFade, setMatchFade] = useState("");
  const [matchGroup, setMatchGroup] = useState("");
  const add = (t: SlideTrigger) => onChange([...actions, t]);
  const pick = (placeholder: string, options: [string, string][], make: (v: string) => SlideTrigger) => (
    <select value="" onChange={(e) => e.target.value && add(make(e.target.value))}>
      <option value="">{placeholder}</option>
      {options.map(([v, l]) => (
        <option key={v} value={v}>
          {l}
        </option>
      ))}
    </select>
  );
  useEffect(() => setText(""), [actions.length]);
  return (
    <div className="pp-action-list">
      <ul className="list compact">
        {actions.map((t, i) => (
          <li key={i}>
            <span className="grow">{triggerLabel(t, show)}</span>
            <button className="icon" disabled={i === 0} onClick={() => onChange(actions.map((x, j) => (j === i - 1 ? actions[i] : j === i ? actions[i - 1] : x)))}>
              ↑
            </button>
            <button className="icon" onClick={() => onChange(actions.filter((_, j) => j !== i))}>
              ✕
            </button>
          </li>
        ))}
        {actions.length === 0 && <li className="muted">Nothing yet</li>}
      </ul>
      <div className="pp-action-adders">
        {pick("+ Lighting cue…", show.cues.map((c): [string, string] => [String(c.id), `${c.id}. ${c.name}`]), (v) => ({ type: "lighting_cue", cue: Number(v) }))}
        {pick(
          "+ Lighting effect…",
          show.effects.flatMap((x) => [[`${x.id}:1`, `Start ${x.name}`], [`${x.id}:0`, `Stop ${x.name}`]] as [string, string][]),
          (v) => ({ type: "effect", effect: Number(v.split(":")[0]), on: v.endsWith(":1") }),
        )}
        {pick(
          "+ Media…",
          [...show.media.filter((m) => m.kind !== "audio").map((m): [string, string] => [String(m.id), m.name]), ["clear", "Clear media"]],
          (v) => ({ type: "media", media: v === "clear" ? null : Number(v) }),
        )}
        {pick("+ Audio…", [...show.media.filter((m) => m.kind === "audio").map((m) => [String(m.id), m.name] as [string, string]), ["stop", "Stop audio"]], (v) =>
          v === "stop" ? { type: "audio", audio: null, looped: false } : { type: "audio", audio: Number(v), looped: false },
        )}
        {pick("+ Prop…", show.props.flatMap((p) => [[`${p.id}:1`, `Show ${p.name}`], [`${p.id}:0`, `Hide ${p.name}`]] as [string, string][]), (v) => ({
          type: "prop",
          prop: Number(v.split(":")[0]),
          on: v.endsWith(":1"),
        }))}
        {pick("+ Macro…", show.macros.filter((x) => x.id !== excludeMacro).map((x): [string, string] => [String(x.id), x.name]), (v) => ({ type: "macro", id: Number(v) }))}
        {pick("+ Clear…", CLEARS.map((c): [string, string] => [c, `Clear ${c}`]), (v) => ({ type: "clear", layer: v as ClearLayer }))}
      </div>
      <div className="row">
        <input className="grow" value={text} placeholder="Lights by sentence: back wall blue at 40" onChange={(e) => setText(e.target.value)} />
        <button disabled={!text.trim()} onClick={() => add({ type: "lighting_text", text })}>
          Add
        </button>
      </div>
      <div className="row">
        <span className="muted">Mixer scene</span>
        <input type="number" min={1} value={scene} onChange={(e) => setScene(Number(e.target.value))} />
        <button onClick={() => add({ type: "mixer", command: { type: "recall_scene", scene } })}>Add</button>
        <button onClick={() => add({ type: "blackout" })}>+ Blackout</button>
      </div>
      <div className="row">
        <span className="muted">Tempo</span>
        <input type="number" min={20} max={300} value={bpm} onChange={(e) => setBpm(e.target.value)} />
        <span className="muted">BPM</span>
        <button disabled={!(Number(bpm) >= 20 && Number(bpm) <= 300)} onClick={() => add({ type: "tempo", bpm: Number(bpm) })} title="Sets the master tempo that lighting effects follow">
          Add
        </button>
      </div>
      <div className="row">
        <span className="muted">Match background</span>
        <select value={matchGroup} onChange={(e) => setMatchGroup(e.target.value)} title="Which lights follow the background">
          <option value="">Usual lights</option>
          {show.groups.map((g) => (
            <option key={g.name} value={g.name}>
              Only {g.name}
            </option>
          ))}
        </select>
        <input
          type="number"
          min={0}
          step={0.5}
          value={matchFade}
          placeholder={`${show.match_background.fade_ms / 1000}`}
          onChange={(e) => setMatchFade(e.target.value)}
          title="Fade time in seconds (empty = the show's setting)"
          style={{ width: 56 }}
        />
        <span className="muted">s</span>
        <button
          onClick={() =>
            add({
              type: "match_background",
              on: true,
              fade_ms: matchFade.trim() === "" ? null : Math.round(Number(matchFade) * 1000),
              groups: matchGroup ? [matchGroup] : [],
            })
          }
          title="Lights follow the colours of the background on screen"
        >
          + On
        </button>
        <button onClick={() => add({ type: "match_background", on: false, fade_ms: matchFade.trim() === "" ? null : Math.round(Number(matchFade) * 1000), groups: [] })}>
          + Off
        </button>
      </div>
    </div>
  );
}

/** 💡 on a media bin item: what runs when it goes on screen (from the bin or a slide's media cue). */
function MediaCuesEditor({ show, media, onClose }: { show: Show; media: MediaItem; onClose: () => void }) {
  const triggers = media.triggers ?? [];
  const set = (t: SlideTrigger[]) =>
    updateShow((d) => {
      const m = d.media.find((x) => x.id === media.id);
      if (m) m.triggers = t;
    });
  return (
    <div className="modal-back" onClick={onClose}>
      <div className="modal pp-media-cues-modal" onClick={(e) => e.stopPropagation()}>
        <header className="row">
          <h3 className="grow">💡 Lighting with “{media.name}”</h3>
          <button className="icon" onClick={onClose}>
            ✕
          </button>
        </header>
        <div className="pp-media-cues-preview">
          <MediaFill item={media} play />
        </div>
        <p className="muted">
          Whenever this background goes on screen — clicked in the bin or brought up by a slide — these run too. Pick a lighting cue, start an effect, or type
          a look (“back wall orange at 60”). Mixer scenes, props and macros work as well.
        </p>
        <ActionList show={show} actions={triggers} onChange={(t) => void set(t)} />
        {show.cues.length === 0 && show.effects.length === 0 && (
          <small className="muted">No lighting cues or effects yet — record some in Lighting › ✎ Program.</small>
        )}
        <div className="row end">
          {triggers.length > 0 && <button onClick={() => void set([])}>Remove all</button>}
          <span className="grow" />
          <button className="primary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
