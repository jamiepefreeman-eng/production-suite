// Pictures for video tiles in the media bin, so the bin never needs a video player per tile:
//  * `MediaItem.thumb` — one small still (data: URL in the show; also used by slide thumbnails);
//  * a moving preview "strip" — STRIP_FRAMES frames side by side in one JPEG, kept in the app's data
//    folder (src-tauri media_cache.rs) and animated by CSS (`.media-strip`), so tiles move without
//    hovering yet cost no more than a picture.
// Made one video at a time in the background while the bin is open, never while a video is playing on
// screen (on macOS several players reading the same file through the asset protocol made the bin stall).

import { useEffect, useSyncExternalStore } from "react";
import { api, mediaUrl } from "../../shared/bridge";
import { getEngine, updateShow } from "../../shared/store";
import type { Show } from "../../shared/types";

export const STRIP_FRAMES = 6;
const FW = 160;
const FH = 90;
const TW = 192;
const TH = 108;

// ── strips known on this computer (video path → strip file; "" = couldn't be made)
const strips = new Map<string, string>();
const listeners = new Set<() => void>();
let version = 0;
const changed = () => {
  version++;
  listeners.forEach((l) => l());
};
/** Re-render when strips arrive. */
export function useStripVersion() {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => version,
  );
}
export function stripFor(path: string): string | null {
  return strips.get(path) || null;
}

/** Frames of a video → strip JPEG bytes (and a larger still when `wantThumb`). */
function grab(path: string, wantThumb: boolean): Promise<{ strip: Uint8Array; thumb: string | null }> {
  return new Promise((resolve, reject) => {
    const v = document.createElement("video");
    v.crossOrigin = "anonymous"; // the asset protocol sends CORS headers; without this the canvas is "tainted"
    v.muted = true;
    v.preload = "auto";
    v.playsInline = true;
    // WebKit won't decode a video that isn't in the page.
    v.style.cssText = "position:fixed;left:0;top:0;width:2px;height:2px;opacity:0.01;pointer-events:none;";
    document.body.appendChild(v);
    const strip = document.createElement("canvas");
    strip.width = FW * STRIP_FRAMES;
    strip.height = FH;
    const sctx = strip.getContext("2d")!;
    let thumb: string | null = null;
    let times: number[] = [];
    let i = 0;
    const done = (fn: () => void) => {
      clearTimeout(timer);
      v.removeAttribute("src");
      v.load();
      v.remove();
      fn();
    };
    const timer = window.setTimeout(() => done(() => reject(new Error("timed out"))), 20000);
    const cover = (ctx: CanvasRenderingContext2D, x: number, w: number, h: number) => {
      const k = Math.max(w / v.videoWidth, h / v.videoHeight);
      ctx.drawImage(v, x + (w - v.videoWidth * k) / 2, (h - v.videoHeight * k) / 2, v.videoWidth * k, v.videoHeight * k);
    };
    v.addEventListener("loadedmetadata", () => {
      const d = Number.isFinite(v.duration) && v.duration > 0 ? v.duration : 1;
      times = Array.from({ length: STRIP_FRAMES }, (_, k) => (d * (k + 0.5)) / STRIP_FRAMES);
      v.currentTime = times[0];
    });
    v.addEventListener("seeked", () => {
      try {
        sctx.save();
        sctx.beginPath();
        sctx.rect(i * FW, 0, FW, FH);
        sctx.clip();
        cover(sctx, i * FW, FW, FH);
        sctx.restore();
        if (wantThumb && i === 0) {
          const c = document.createElement("canvas");
          c.width = TW;
          c.height = TH;
          cover(c.getContext("2d")!, 0, TW, TH);
          thumb = c.toDataURL("image/jpeg", 0.72);
        }
        i++;
        if (i < times.length) {
          v.currentTime = times[i];
          return;
        }
        strip.toBlob(
          (b) => {
            if (!b) return done(() => reject(new Error("no picture")));
            void b.arrayBuffer().then((buf) => done(() => resolve({ strip: new Uint8Array(buf), thumb })));
          },
          "image/jpeg",
          0.68,
        );
      } catch (e) {
        done(() => reject(e));
      }
    });
    v.addEventListener("error", () => done(() => reject(new Error("can't read the video"))));
    v.src = mediaUrl(path);
  });
}

/** While the bin is open: find the strips already made, then make the missing ones (and stills) one at a time. */
export function useVideoThumbs(show: Show) {
  const videos = [...new Set(show.media.filter((m) => m.kind === "video").map((m) => m.path))].join("\n");
  useEffect(() => {
    if (!videos) return;
    let stop = false;
    const run = async () => {
      const paths = videos.split("\n");
      const unknown = paths.filter((p) => !strips.has(p));
      if (unknown.length) {
        const found = await api.mediaStrips(unknown).catch(() => ({}) as Record<string, string>);
        for (const [p, f] of Object.entries(found)) strips.set(p, f);
        changed();
      }
      for (const path of paths) {
        if (stop) return;
        const needThumb = () => getEngine().show?.media.some((m) => m.path === path && m.kind === "video" && m.thumb == null) ?? false;
        if (strips.has(path) && !needThumb()) continue;
        // Leave the bin a moment to open first, and wait while a video is on screen.
        await new Promise((r) => setTimeout(r, 800));
        while (!stop && isVideoOnScreen()) await new Promise((r) => setTimeout(r, 2000));
        if (stop) return;
        const wantThumb = needThumb();
        let made: { strip: Uint8Array; thumb: string | null } | null = null;
        try {
          made = await grab(path, wantThumb);
        } catch {
          made = null;
        }
        if (stop) return;
        if (made && !strips.get(path)) {
          const file = await api.saveMediaStrip(path, Array.from(made.strip)).catch(() => "");
          strips.set(path, file);
        } else if (!made) strips.set(path, strips.get(path) ?? "");
        changed();
        if (wantThumb) {
          const thumb = made?.thumb ?? ""; // "" = tried, no still
          await updateShow((d) => {
            for (const m of d.media) if (m.path === path && m.kind === "video" && m.thumb == null) m.thumb = thumb;
          });
        }
      }
    };
    void run();
    return () => {
      stop = true;
    };
  }, [videos]);
}

export function isVideoOnScreen() {
  const { show, layers } = getEngine();
  const m = show?.media.find((x) => x.id === layers.media);
  return m?.kind === "video";
}
