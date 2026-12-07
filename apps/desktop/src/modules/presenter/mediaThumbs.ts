// Saved stills for video tiles in the media bin (MediaItem.thumb, a small JPEG data: URL), so the bin
// shows pictures instead of starting a video player per tile. Made one at a time in the background
// while the bin is open, never while a video is playing on screen (on macOS several players reading
// the same file through the asset protocol at once is what made the bin stall).

import { useEffect } from "react";
import { mediaUrl } from "../../shared/bridge";
import { getEngine, updateShow } from "../../shared/store";
import type { Show } from "../../shared/types";

const TW = 192;
const TH = 108;
/** Videos tried this run (a failure is remembered too, so it isn't retried every time). */
const tried = new Set<string>();

function grab(path: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const v = document.createElement("video");
    v.crossOrigin = "anonymous"; // the asset protocol sends CORS headers; without this the canvas is "tainted"
    v.muted = true;
    v.preload = "auto";
    v.playsInline = true;
    // WebKit won't decode a video that isn't in the page.
    v.style.cssText = "position:fixed;left:0;top:0;width:2px;height:2px;opacity:0.01;pointer-events:none;";
    document.body.appendChild(v);
    const done = (fn: () => void) => {
      clearTimeout(timer);
      v.removeAttribute("src");
      v.load();
      v.remove();
      fn();
    };
    const timer = window.setTimeout(() => done(() => reject(new Error("timed out"))), 8000);
    v.addEventListener("loadedmetadata", () => {
      v.currentTime = Number.isFinite(v.duration) ? Math.min(1, v.duration * 0.1) : 0.5;
    });
    v.addEventListener("seeked", () => {
      try {
        const c = document.createElement("canvas");
        c.width = TW;
        c.height = TH;
        const ctx = c.getContext("2d")!;
        const k = Math.max(TW / v.videoWidth, TH / v.videoHeight);
        ctx.drawImage(v, (TW - v.videoWidth * k) / 2, (TH - v.videoHeight * k) / 2, v.videoWidth * k, v.videoHeight * k);
        const url = c.toDataURL("image/jpeg", 0.72);
        done(() => resolve(url));
      } catch (e) {
        done(() => reject(e));
      }
    });
    v.addEventListener("error", () => done(() => reject(new Error("can't read the video"))));
    v.src = mediaUrl(path);
  });
}

/** While the bin is open: give each video without a still one, one at a time. */
export function useVideoThumbs(show: Show) {
  const missing = show.media.filter((m) => m.kind === "video" && m.thumb == null && !tried.has(m.path)).map((m) => m.path).join("\n");
  useEffect(() => {
    if (!missing) return;
    let stop = false;
    const run = async () => {
      for (const path of missing.split("\n")) {
        // Wait while a video is on screen, and leave the bin a moment to open first.
        await new Promise((r) => setTimeout(r, 1200));
        while (!stop && isVideoOnScreen()) await new Promise((r) => setTimeout(r, 2000));
        if (stop) return;
        tried.add(path);
        let thumb = "";
        try {
          thumb = await grab(path);
        } catch {
          thumb = ""; // "" = tried, no still (the tile falls back to the video's own first frame)
        }
        if (stop) return;
        await updateShow((d) => {
          for (const m of d.media) if (m.path === path && m.kind === "video" && m.thumb == null) m.thumb = thumb;
        });
      }
    };
    void run();
    return () => {
      stop = true;
    };
  }, [missing]);
}

function isVideoOnScreen() {
  const { show, layers } = getEngine();
  const m = show?.media.find((x) => x.id === layers.media);
  return m?.kind === "video";
}
