// One renderer for every place a slide appears — thumbnails, Live/Next
// previews and the real outputs — so what the operator sees is what the room sees.

import { useEffect, useRef, useState } from "react";
import { mediaUrl } from "../../shared/bridge";
import { useInputStream } from "../../shared/inputs";
import { sequence } from "./groups";
import { pushLog, send } from "../../shared/store";
import { mediaFilter, mediaFlip, mediaSettings, plainLook } from "../../shared/mediaLook";
import type { Countdown, MediaItem, MediaSettings, Prop, Show, Slide, SlideElement, TextAlign, TextStyle, Theme } from "../../shared/types";

export const DEFAULT_THEME: Theme = {
  name: "Default",
  font: "Inter",
  size: 1,
  color: "#ffffff",
  bold: true,
  uppercase: false,
  shadow: true,
  position: "center",
  background_color: "",
  background_media: null,
  dim: 0,
};

export const EMPTY_STYLE: TextStyle = { font: null, size: null, color: null, bold: null, italic: null, uppercase: null, shadow: null, position: null, align: null };

export function newSlide(id: number, label: string, text = ""): Slide {
  return { id, label, text, triggers: [], style: { ...EMPTY_STYLE }, elements: [] };
}

/** The theme with this slide's own formatting on top. */
export interface Look extends Theme {
  italic: boolean;
  align: TextAlign;
}
export function styledTheme(theme: Theme, style: TextStyle | null | undefined): Look {
  const s = style ?? EMPTY_STYLE;
  return {
    ...theme,
    font: s.font ?? theme.font,
    size: s.size ?? theme.size,
    color: s.color ?? theme.color,
    bold: s.bold ?? theme.bold,
    uppercase: s.uppercase ?? theme.uppercase,
    shadow: s.shadow ?? theme.shadow,
    position: s.position ?? theme.position,
    italic: s.italic ?? false,
    align: s.align ?? "center",
  };
}

/** A slide's elements with their media resolved, for SlideRender. */
export function slideElements(show: Show | null, slide: Slide | undefined | null) {
  return (slide?.elements ?? []).map((el) => ({ el, media: el.kind === "media" ? mediaById(show, el.media) : null }));
}
export type RenderElement = ReturnType<typeof slideElements>[number];

const fontStack = (f: string) => `"${f}", "Helvetica Neue", Arial, system-ui, sans-serif`;

/** One element on a slide (text box, picture, video, live feed, shape). */
export function ElementView({ el, media, play }: { el: SlideElement; media: MediaItem | null; play: boolean }) {
  return (
    <div
      className={`render-el kind-${el.kind} align-${el.align}`}
      style={{
        left: `${el.x * 100}%`,
        top: `${el.y * 100}%`,
        width: `${el.w * 100}%`,
        height: `${el.h * 100}%`,
        background: el.background || undefined,
        borderRadius: `${el.radius}%`,
        opacity: el.opacity,
        color: el.color,
        fontFamily: fontStack(el.font),
        fontWeight: el.bold ? 700 : 400,
        fontStyle: el.italic ? "italic" : "normal",
        ["--el-size" as string]: el.size,
      }}
    >
      {el.kind === "media" && media && <MediaFill item={media} play={play} />}
      {el.kind === "media" && !media && <div className="render-el-empty">Drop media here</div>}
      {el.kind !== "media" && (
        <div className="render-el-text">
          {el.text.split("\n").map((l, i) => (
            <div key={i}>{l || "\u00a0"}</div>
          ))}
        </div>
      )}
    </div>
  );
}

// Fonts present on both macOS and Windows (others fall back to Arial).
export const FONTS = ["Inter", "Helvetica Neue", "Arial", "Arial Black", "Avenir Next", "Georgia", "Times New Roman", "Verdana", "Trebuchet MS", "Impact", "Courier New", "Segoe UI"];

export function themeFor(show: Show | null, presentationId: number | undefined): Theme {
  if (!show) return DEFAULT_THEME;
  const p = show.presentations.find((x) => x.id === presentationId);
  return show.themes.find((t) => t.name === p?.theme) ?? show.themes[0] ?? DEFAULT_THEME;
}

export function mediaById(show: Show | null, id: number | null | undefined): MediaItem | null {
  if (!show || id == null) return null;
  return show.media.find((m) => m.id === id) ?? null;
}

/** Image or video filling the frame. Videos loop silently; thumbnails show a still frame. */
const reported = new Set<string>();
/** Say once per file when it can't be shown (moved/deleted file, unsupported video codec). */
function reportBroken(item: MediaItem, e: React.SyntheticEvent<HTMLImageElement | HTMLVideoElement>) {
  if (reported.has(item.path)) return;
  reported.add(item.path);
  const v = e.currentTarget as HTMLVideoElement;
  const why = v.error ? ` (media error ${v.error.code}${v.error.message ? `: ${v.error.message}` : ""})` : "";
  pushLog("warn", `Can't show “${item.name}” — is the file still at ${item.path}?${why}`);
}

/** Live capture card / camera / NDI-webcam picture. */
function InputFill({ item }: { item: MediaItem }) {
  const { stream, error } = useInputStream(item.path);
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    if (ref.current && stream) {
      ref.current.srcObject = stream;
      void ref.current.play().catch(() => {});
    }
  }, [stream]);
  if (error) return <div className="media-fill media-error">{error}</div>;
  return <video ref={ref} className="media-fill" autoPlay muted playsInline />;
}

/**
 * A playing video with the inspector's playback settings (it really autoplays everywhere: React never writes
 * the `muted` attribute and WKWebView won't autoplay a video it doesn't see as muted, so it's set here): start / end points, speed, what happens at the
 * end (loop, hold the last frame, clear, next slide) and fades. Only the main window (`main`) is heard
 * (volume) and acts on "clear" / "next slide" — the other windows just show it.
 */
function PlayVideo({ item, src, main, onError }: { item: MediaItem; src: string; main?: boolean; onError: React.ReactEventHandler<HTMLVideoElement> }) {
  const st = mediaSettings(item);
  const ref = useRef<HTMLVideoElement>(null);
  const loop = st.end === "loop";
  const audible = !!main && st.volume > 0;
  useEffect(() => {
    const v = ref.current;
    if (!v) return;
    v.muted = !audible;
    v.defaultMuted = !audible;
    if (audible) v.removeAttribute("muted");
    else v.setAttribute("muted", "");
    v.setAttribute("playsinline", "");
    v.volume = Math.min(1, Math.max(0, st.volume));
    v.playbackRate = st.rate > 0 ? st.rate : 1;
    let ended = false;
    let fadedIn = st.fade_in_ms <= 0;
    const endAt = () => {
      const d = Number.isFinite(v.duration) ? v.duration : Infinity;
      return st.end_s != null && st.end_s > st.start_s ? Math.min(st.end_s, d) : d;
    };
    const onMeta = () => {
      if (st.start_s > 0 && v.currentTime < st.start_s) v.currentTime = st.start_s;
      v.playbackRate = st.rate > 0 ? st.rate : 1;
    };
    const finish = () => {
      if (ended) return;
      ended = true;
      v.pause(); // "hold": stays on this frame
      if (main && st.end === "clear") void send({ type: "set_media", media: null });
      if (main && st.end === "next_slide") void send({ type: "next_slide" });
    };
    let raf = 0;
    const tick = () => {
      const t = v.currentTime;
      const end = endAt();
      if (loop) {
        if (end !== Infinity && st.end_s != null && t >= end - 0.04) v.currentTime = st.start_s;
      } else if (end !== Infinity && t >= end - 0.04) finish();
      let o = 1;
      if (!fadedIn) {
        o = Math.min(1, Math.max(0, ((t - st.start_s) * 1000) / st.fade_in_ms));
        if (o >= 1) fadedIn = true;
      }
      if (!loop && st.fade_out_ms > 0 && end !== Infinity) o = Math.min(o, Math.max(0, ((end - t) * 1000) / st.fade_out_ms));
      const op = String(Math.round(o * 1000) / 1000);
      if (v.style.opacity !== op) v.style.opacity = op;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    const go = () => {
      if (ended) return;
      void v.play().catch(() => {
        // Sound isn't allowed to start on its own here: play silently rather than not at all.
        if (!v.muted) {
          v.muted = true;
          void v.play().catch(() => {});
        }
      });
    };
    v.addEventListener("loadedmetadata", onMeta);
    v.addEventListener("canplay", go);
    v.addEventListener("ended", finish);
    if (v.readyState >= 1) onMeta();
    go();
    return () => {
      cancelAnimationFrame(raf);
      v.removeEventListener("loadedmetadata", onMeta);
      v.removeEventListener("canplay", go);
      v.removeEventListener("ended", finish);
    };
  }, [src, main, audible, loop, st.start_s, st.end_s, st.end, st.rate, st.volume, st.fade_in_ms, st.fade_out_ms]);
  return (
    <video
      ref={ref}
      className="media-fill"
      src={src}
      autoPlay
      loop={loop && st.end_s == null}
      muted={!audible}
      playsInline
      preload="auto"
      onError={onError}
    />
  );
}

/** The inspector's look: colour effects, tint, vignette, scaling and flips around a picture. */
export function MediaLook({ s, children }: { s: MediaSettings; children: React.ReactNode }) {
  if (plainLook(s)) return <>{children}</>;
  const filter = mediaFilter(s);
  return (
    <div className={`media-look scale-${s.scale}`} style={{ transform: mediaFlip(s) || undefined }}>
      <div className="media-look-pic" style={{ filter: filter || undefined }}>
        {children}
      </div>
      {s.tint && s.tint_amount > 0 && <div className="media-tint" style={{ background: s.tint, opacity: s.tint_amount }} />}
      {s.vignette > 0 && <div className="media-vignette" style={{ opacity: s.vignette }} />}
    </div>
  );
}

export function MediaFill({
  item,
  play,
  onDuration,
  main,
  plain,
}: {
  item: MediaItem;
  play: boolean;
  onDuration?: (seconds: number) => void;
  /** The main window's Live preview: the one that is heard and acts on "clear" / "next slide" at the end. */
  main?: boolean;
  /** Without the inspector's look (bin tiles). */
  plain?: boolean;
}) {
  const inner = (() => {
    if (item.kind === "input") return play ? <InputFill item={item} /> : <div className="media-fill media-input-thumb">● {item.name}</div>;
    const src = mediaUrl(item.path);
    if (item.kind === "image") return <img className="media-fill" src={src} alt="" draggable={false} onError={(e) => reportBroken(item, e)} />;
    if (item.kind === "video") {
      if (play) return <PlayVideo item={item} src={src} main={main} onError={(e) => reportBroken(item, e)} />;
      // A saved still (no video player at all), else a frame from just after the start.
      if (item.thumb && !onDuration) return <img className="media-fill" src={item.thumb} alt="" draggable={false} />;
      return (
        <video
          className="media-fill"
          src={`${src}#t=0.5`}
          preload="metadata"
          muted
          playsInline
          onLoadedMetadata={(e) => onDuration?.(e.currentTarget.duration)}
          onError={(e) => reportBroken(item, e)}
        />
      );
    }
    return null;
  })();
  if (plain || !inner) return inner;
  return <MediaLook s={mediaSettings(item)}>{inner}</MediaLook>;
}

interface MediaLayerEntry {
  key: number;
  item: MediaItem;
  /** "in" = coming on, "out" = going off, "still" = already there. */
  phase: "in" | "out" | "still";
  transition: MediaSettings["transition"];
  ms: number;
  /** Going off with nothing coming on (fades out itself). */
  alone?: boolean;
}

/** The background media with the inspector's transition when it changes (outputs and Live preview). */
function TransitionMedia({ item, main }: { item: MediaItem | null; main?: boolean }) {
  const next = useRef(1);
  const [layers, setLayers] = useState<MediaLayerEntry[]>(() => (item ? [{ key: 0, item, phase: "still", transition: "cut", ms: 0 }] : []));
  const shownId = useRef<number | null>(item?.id ?? null);
  useEffect(() => {
    const id = item?.id ?? null;
    if (id === shownId.current) {
      // Same media (its settings may have changed): just refresh it.
      if (item) setLayers((ls) => ls.map((l) => (l.phase !== "out" && l.item.id === id ? { ...l, item } : l)));
      return;
    }
    shownId.current = id;
    setLayers((ls) => {
      const outgoing = ls.find((l) => l.phase !== "out");
      const st = mediaSettings(item ?? outgoing?.item);
      const ms = st.transition === "cut" ? 0 : Math.max(0, st.transition_ms);
      const key = next.current++;
      const keep = ms > 0 ? ls.filter((l) => l.phase !== "out").map((l) => ({ ...l, phase: "out" as const, transition: st.transition, ms, alone: !item })) : [];
      const add: MediaLayerEntry[] = item ? [{ key, item, phase: ms > 0 ? "in" : "still", transition: st.transition, ms }] : [];
      if (ms > 0) window.setTimeout(() => setLayers((now) => now.filter((l) => !(l.phase === "out" && l.key < key))), ms + 80);
      return [...keep, ...add];
    });
  }, [item]);
  return (
    <>
      {layers.map((l) => (
        <div
          key={l.key}
          className={`media-layer tr-${l.transition} ${l.phase}${l.alone ? " alone" : ""}`}
          style={{ ["--ms" as string]: `${l.ms}ms` }}
        >
          <MediaFill item={l.item} play main={main && l.phase !== "out"} />
        </div>
      ))}
    </>
  );
}

export function SlideRender({
  text,
  theme = DEFAULT_THEME,
  background,
  kind = "audience",
  play = false,
  countdown,
  props,
  transparent = false,
  style,
  elements,
  footer,
  main,
}: {
  text: string;
  /** The main window's Live preview (media sound and end actions happen here only). */
  main?: boolean;
  theme?: Theme;
  /** This slide's own formatting (font, colour…) over the theme. */
  style?: TextStyle | null;
  /** Text boxes, pictures, videos and live feeds on this slide. */
  elements?: RenderElement[];
  /** Small notice along the bottom (the song's CCLI copyright line). */
  footer?: string;
  /** Media layer; overrides the theme's background media while set. */
  background?: MediaItem | null;
  kind?: "audience" | "stream";
  /** Play video backgrounds (outputs and Live preview); thumbnails stay still. */
  play?: boolean;
  countdown?: Countdown | null;
  /** Props showing on top (logo bug, lower third…). */
  props?: { prop: Prop; media: MediaItem | null }[];
  /** Thumbnails: no theme background — a slide shows only the media it brings itself
   *  (like ProPresenter); everything else is see-through (checkerboard). */
  transparent?: boolean;
}) {
  const stream = kind === "stream";
  const bg = background ?? null;
  const look = styledTheme(theme, style);
  const position = stream ? "lower_third" : look.position;
  return (
    <div
      className={`render pos-${position} align-${look.align} ${stream ? "render-stream" : ""} ${transparent && !bg ? "render-transparent" : ""}`}
      style={{ background: stream || (transparent && !bg) ? undefined : theme.background_color }}
    >
      {!stream && (play ? <TransitionMedia item={bg} main={main} /> : bg && <MediaFill item={bg} play={false} />)}
      {!stream && theme.dim > 0 && bg && <div className="render-dim" style={{ opacity: theme.dim }} />}
      {!stream && elements?.map(({ el, media }) => <ElementView key={el.id} el={el} media={media} play={play} />)}
      {text && (
        <div
          className={`render-text ${look.shadow ? "shadow" : ""}`}
          style={{
            fontFamily: fontStack(look.font),
            color: look.color,
            fontWeight: look.bold ? 700 : 400,
            fontStyle: look.italic ? "italic" : "normal",
            textTransform: look.uppercase ? "uppercase" : "none",
            ["--size" as string]: look.size,
          }}
        >
          {text.split("\n").map((l, i) => (
            <div key={i}>{l || " "}</div>
          ))}
        </div>
      )}
      {props?.map(({ prop, media }) => (
        <div
          key={prop.id}
          className="render-prop"
          style={{ left: `${prop.x * 100}%`, top: `${prop.y * 100}%`, width: `${prop.w * 100}%`, height: `${prop.h * 100}%`, background: prop.background, color: prop.color, ["--ph" as string]: prop.h }}
        >
          {media && <MediaFill item={media} play={play} />}
          {prop.text && <span>{prop.text}</span>}
        </div>
      ))}
      {footer && !stream && <div className="render-footer">{footer}</div>}
      {countdown && <CountdownBadge c={countdown} />}
    </div>
  );
}

/** Background for a slide: the media layer if one is set, else the theme's own media. */
export function slideBackground(show: Show | null, theme: Theme, mediaLayer: number | null): MediaItem | null {
  return mediaById(show, mediaLayer) ?? mediaById(show, theme.background_media);
}

/** The media a slide brings with it (dragged on from the bin), if any. */
export function slideMedia(show: Show | null, slide: Slide | undefined): MediaItem | null {
  const t = slide?.triggers.find((x) => x.type === "media");
  return t && t.type === "media" ? mediaById(show, t.media) : null;
}

/** Props currently on screen, resolved for rendering. */
export function liveProps(show: Show | null, ids: number[]) {
  if (!show) return [];
  return ids
    .map((id) => show.props.find((p) => p.id === id))
    .filter((p): p is Prop => !!p)
    .map((prop) => ({ prop, media: mediaById(show, prop.media) }));
}

export function useNow(intervalMs = 250) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), intervalMs);
    return () => clearInterval(t);
  }, [intervalMs]);
  return now;
}

export function formatRemaining(ms: number) {
  const s = Math.max(0, Math.ceil(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function CountdownText({ c }: { c: Countdown }) {
  const now = useNow();
  return <>{formatRemaining(c.ends_at_unix_ms - now)}</>;
}

function CountdownBadge({ c }: { c: Countdown }) {
  return (
    <div className="render-countdown">
      <small>{c.label}</small>
      <CountdownText c={c} />
    </div>
  );
}

/** The CCLI copyright notice for this slide, if the song shows one here (Show.ccli.footer). */
export function ccliFooter(show: Show | null, presentationId: number | undefined, slideId: number | undefined, output: "audience" | "stream" = "audience"): string {
  if (!show || presentationId == null || slideId == null) return "";
  const p = show.presentations.find((x) => x.id === presentationId);
  const where = (output === "stream" ? show.ccli?.stream_footer : show.ccli?.footer) ?? "off";
  if (!p || p.kind !== "song" || where === "off") return "";
  if (!p.ccli && !p.copyright && !p.authors) return "";
  // The stream shows the Streaming licence (when the church has one).
  const license = (output === "stream" ? show.ccli?.streaming_license?.trim() || show.ccli?.license : show.ccli?.license)?.trim() ?? "";
  const seq = sequence(p);
  const first = seq[0]?.slide.id;
  const last = seq[seq.length - 1]?.slide.id;
  if (!(where === "all" || (where === "first" && slideId === first) || (where === "last" && slideId === last))) return "";
  const parts = [`“${p.title}”${p.authors ? ` — ${p.authors.split("|").map((a) => a.trim()).join(", ")}` : ""}`];
  if (p.copyright) parts.push(p.copyright);
  const nums = [p.ccli ? `CCLI Song # ${p.ccli}` : "", license ? `${output === "stream" && show.ccli?.streaming_license?.trim() ? "CCLI Streaming License" : "CCLI License"} # ${license}` : ""].filter(Boolean).join(" · ");
  if (nums) parts.push(nums);
  return parts.join("  ·  ");
}
