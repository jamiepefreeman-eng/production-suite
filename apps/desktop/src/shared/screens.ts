// Presenter output screens (Show.screens): audience projector, lobby TV, stage display, stream…
// Each has its own theme; which display it opens on is remembered per computer.

import { useEffect, useState } from "react";
import { api } from "./bridge";
import type { ScreenOutput, Show } from "./types";

export const DEFAULT_SCREENS: ScreenOutput[] = [
  { id: 1, name: "Audience", kind: "audience", theme: "" },
  { id: 2, name: "Stage", kind: "stage", theme: "" },
  { id: 3, name: "Stream", kind: "stream", theme: "" },
];

/** The show's screens (older show files have none saved: the standard three). */
export const screensOf = (show: Show | null): ScreenOutput[] => (show?.screens?.length ? show.screens : DEFAULT_SCREENS);

/** Which screens are open, and each one's display on this computer. Polls (windows can be closed by hand). */
export function useScreenState() {
  const [open, setOpen] = useState<number[]>([]);
  const [monitorOf, setMonitorOf] = useState<Record<string, number>>({});
  const refresh = () => {
    void api.openOutputs().then((o) => setOpen(o ?? [])).catch(() => {});
    void api.screenMonitors().then((m) => setMonitorOf(m ?? {})).catch(() => {});
  };
  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 2000);
    return () => clearInterval(t);
  }, []);
  return { open, monitorOf, refresh };
}

/** Open (or close) a screen on its display; `fallbackMonitor` if it has none set ("window" = a window). */
export async function toggleScreen(s: ScreenOutput, monitorOf: Record<string, number>, fallbackMonitor?: number) {
  const m = monitorOf[String(s.id)] ?? fallbackMonitor;
  await api.openOutput(s.kind, m, s.id, s.name);
}
