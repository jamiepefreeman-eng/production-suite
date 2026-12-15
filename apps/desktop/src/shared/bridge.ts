// The only file that talks to Tauri. Modules import `api` and `on` from here,
// never `@tauri-apps/api` directly — keeps them portable (e.g. a future web
// remote that speaks the same commands over WebSocket).

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getVersion } from "@tauri-apps/api/app";
import { ask, open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type * as T from "./types";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  if (!inTauri) return Promise.reject(new Error(`'${cmd}' needs the desktop app — run "npm run tauri dev"`));
  return invoke<R>(cmd, args);
}

// Tauri converts snake_case Rust argument names to camelCase on the JS side.
export const api = {
  effectPresets: () => call<T.EffectPreset[]>("effect_presets"),
  patchImportPreview: (path: string, library: T.Candidate[]) => call<T.ImportPreview>("patch_import_preview", { path, library }),
  getShow: () => call<T.Show>("get_show"),
  send: (command: T.Command) => call<T.EngineEvent[]>("engine_command", { command }),
  status: () => call<T.EngineStatus>("engine_status"),
  openShow: (path: string) => call<T.Show>("open_show", { path }),
  /** Files and/or folders → each song read (folders are searched). */
  importSongFiles: (paths: string[], maxLines?: number) => call<T.ImportedFile[]>("import_song_files", { paths, maxLines: maxLines ?? null }),
  parseSongText: (text: string, title: string) => call<T.ImportedSong>("parse_song_text", { text, title }),
  /** Slides for a reviewed song (live preview while changing lines per slide). */
  buildSong: (song: T.ImportedSong, maxLines: number, file?: string) => call<T.Presentation>("build_song", { song, maxLines, file: file ?? null }),
  /** Open SongSelect / CCLI in the system browser (only those sites). */
  /** SongSelect / CCLI in the system browser. */
  openCcliSite: (url: string) => call<void>("open_ccli_site", { url }),
  /** SongSelect / CCLI in a window inside the app; its downloads are imported straight away. */
  openCcliWindow: (url: string) => call<void>("open_ccli_window", { url }),
  /** Moving previews of bin videos (strips of frames in the app's data folder): video path → strip file. */
  mediaStrips: (paths: string[]) => call<Record<string, string>>("media_strips", { paths }),
  saveMediaStrip: (path: string, jpeg: number[]) => call<string>("save_media_strip", { path, jpeg }),
  /** Read an STL, convert units / Z-up, split into pieces saved next to the show (re-import: `old` boxes → matches). */
  importModel: (path: string, unit: string, zUp: boolean, split: boolean, showPath: string | null, old?: [[number, number, number], [number, number, number]][]) =>
    call<T.ModelImport>("import_model", { path, unit, zUp, split, showPath, old: old ?? null }),
  /** Write the printable report and open it in the browser. */
  openCcliReport: (html: string) => call<string>("open_ccli_report", { html }),
  songWatchStatus: () => call<T.SongWatchStatus>("song_watch_status"),
  songWatchSet: (config: T.SongWatch) => call<T.SongWatchStatus>("song_watch_set", { config }),
  importSongText: (text: string, title: string, maxLines?: number) => call<T.Presentation>("import_song_text", { text, title, maxLines: maxLines ?? null }),
  writeTextFile: (path: string, text: string) => call<void>("write_text_file", { path, text }),
  ccliUsage: () => call<T.UsageEntry[]>("ccli_usage"),
  ccliUsageClear: (beforeMs: number) => call<number>("ccli_usage_clear", { beforeMs }),
  pcoStatus: () => call<T.PcoStatus>("pco_status"),
  pcoSignIn: (appId: string, secret: string) => call<T.PcoServiceType[]>("pco_sign_in", { appId, secret }),
  pcoServiceTypes: () => call<T.PcoServiceType[]>("pco_service_types"),
  pcoPlans: (serviceType: string) => call<T.PcoPlan[]>("pco_plans", { serviceType }),
  pcoPlan: (serviceType: string, plan: string) => call<T.PcoPlanImport>("pco_plan", { serviceType, plan }),
  recentShows: () => call<T.RecentShow[]>("recent_shows"),
  forgetRecentShow: (path: string) => call<void>("forget_recent_show", { path }),
  saveShow: (path?: string) => call<string>("save_show", { path: path ?? null }),
  newDemoShow: () => call<T.Show>("new_demo_show"),
  parseLyrics: (title: string, text: string, maxLines = 4) =>
    call<T.Presentation>("parse_lyrics", { title, text, maxLines }),
  patchWarnings: () => call<string[]>("patch_warnings"),
  serialPorts: () => call<T.SerialPortInfo[]>("list_serial_ports"),
  dmxOutputStatus: () => call<T.DmxStatus>("dmx_output_status"),
  networkInterfaces: () => call<T.NetInterface[]>("network_interfaces"),
  artnetDiscover: (iface: string | null) => call<T.ArtNode[]>("artnet_discover", { interface: iface }),
  /** Test pattern on output `index` ("flash" ch 1, "chase" the lights); null stops it. */
  dmxOutputTest: (index: number, kind: "flash" | "chase" | null) => call<void>("dmx_output_test", { index, kind }),
  dmxSources: () => call<T.SourceInfo[]>("dmx_sources"),
  visualizerSource: () => call<T.VizSource>("visualizer_source"),
  audioDevices: () => call<T.AudioDevice[]>("list_audio_devices"),
  mixerConnect: (config: T.MixerConfig) => call<T.MixerStatus>("mixer_connect", { config }),
  mixerDisconnect: () => call<T.MixerStatus>("mixer_disconnect"),
  mixerStatus: () => call<T.MixerStatus>("mixer_status"),
  followStart: (input: T.FollowInput) => call<T.FollowStatus>("follow_start", { input }),
  followStop: () => call<T.FollowStatus>("follow_stop"),
  followStatus: () => call<T.FollowStatus>("follow_status"),
  followSetGate: (gateDb: number) => call<void>("follow_set_gate", { gateDb }),
  followTake: () => call<void>("follow_take"),
  sharedStatus: () => call<T.SharedStatus>("shared_status"),
  sharedSetFolder: (folder: string | null) => call<T.SharedStatus>("shared_set_folder", { folder }),
  /** Share a presentation (or write a shared one out now); returns its file name. */
  sharedPublish: (presentation: number) => call<string>("shared_publish", { presentation }),
  /** Add a shared presentation to the open show (or find the linked one); returns its id. */
  sharedAdd: (file: string) => call<number>("shared_add", { file }),
  sharedUnlink: (presentation: number) => call<void>("shared_unlink", { presentation }),
  sharedOpenFolder: () => call<void>("shared_open_folder"),
  /** Start / stop a rehearsal recording; stopping returns the folder it was saved in. */
  followRecord: (on: boolean) => call<string | null>("follow_record", { on }),
  followOpenRecordings: () => call<void>("follow_open_recordings"),
  followModels: () => call<T.SpeechModel[]>("follow_models"),
  followDownloadModel: (name: string) => call<string>("follow_download_model", { name }),
  midiStatus: () => call<T.MidiStatus>("midi_status"),
  /** null = listen to every MIDI input */
  midiConnect: (inputs: string[] | null) => call<T.MidiStatus>("midi_connect", { inputs }),
  aiBuildScene: (text: string, forceLlm = false) => call<T.SceneResult>("ai_build_scene", { text, forceLlm }),
  aiRankMedia: (prompt: string, songs: string[], media: T.MediaSummary[]) => call<T.MediaRanking>("ai_rank_media", { prompt, songs, media }),
  appVersion: () => (inTauri ? getVersion() : Promise.resolve("dev")),
  aiStatus: () => call<T.AiStatus>("ai_status"),
  setApiKey: (key: string, model?: string) => call<void>("set_api_key", { key, model: model ?? null }),
  setVisualizerSource: (source: T.VizSource) => call<void>("set_visualizer_source", { source }),
  monitors: () => call<T.MonitorInfo[]>("list_monitors"),
  openOutput: (kind: "audience" | "stage" | "stream", monitor?: number, screen?: number, name?: string) =>
    call<void>("open_output_window", { kind, monitor: monitor ?? null, screen: screen ?? null, name: name ?? null }),
  openOutputs: () => call<number[]>("open_outputs"),
  screenMonitors: () => call<Record<string, number>>("screen_monitors"),
  setScreenMonitor: (screen: number, monitor: number | null) => call<void>("set_screen_monitor", { screen, monitor }),
  openModule: (module: ModuleId) => call<void>("open_module_window", { module }),
};

/** Native yes/no dialog. window.confirm() is unreliable inside desktop webviews. */
export async function confirmDialog(message: string): Promise<boolean> {
  if (!inTauri) return window.confirm(message);
  return ask(message, { kind: "warning" });
}

/** URL a webview can load for a local media file (Tauri asset protocol). */
export function mediaUrl(path: string): string {
  return inTauri ? convertFileSrc(path) : path;
}

/** Pick media files for the bin. Returns absolute paths. */
export async function pickMediaFiles(): Promise<string[]> {
  const r = await openDialog({
    multiple: true,
    filters: [
      { name: "Media", extensions: ["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "mov", "m4v", "webm", "mp3", "wav", "m4a", "aac", "ogg", "flac"] },
    ],
  });
  if (!r) return [];
  return Array.isArray(r) ? r : [r];
}

/** Pick a patch export (Lightkey, spreadsheet). */
export async function pickPatchFile(): Promise<string | null> {
  const r = await openDialog({ multiple: false, filters: [{ name: "Patch (CSV, TSV, text)", extensions: ["csv", "tsv", "txt"] }] });
  return Array.isArray(r) ? (r[0] ?? null) : r;
}

/** Mirrors src-tauri songs.rs SONG_EXTENSIONS. */
export const SONG_FILE_EXTENSIONS = ["txt", "cho", "chordpro", "chopro", "crd", "pro", "xml", "pro6"];

/** Pick song files: SongSelect lyrics .txt, ChordPro, OpenLyrics .xml, ProPresenter 6 .pro6. */
export async function pickSongFiles(): Promise<string[]> {
  const r = await openDialog({ multiple: true, filters: [{ name: "Songs (SongSelect, ChordPro, OpenLyrics, ProPresenter 6)", extensions: SONG_FILE_EXTENSIONS }] });
  if (!r) return [];
  return Array.isArray(r) ? r : [r];
}

/** Pick a folder (a whole song library to bring over, or the folder to watch). */
export async function pickFolder(title?: string): Promise<string | null> {
  const r = await openDialog({ directory: true, multiple: false, title });
  return Array.isArray(r) ? (r[0] ?? null) : r;
}

/** Files dragged from Finder / Explorer and dropped on this window. Returns an unsubscribe function. */
export function onFileDrop(cb: (paths: string[]) => void): () => void {
  if (!inTauri) return () => {};
  let un: UnlistenFn | null = null;
  let gone = false;
  try {
    void getCurrentWebview()
      .onDragDropEvent((e) => {
        if (e.payload.type === "drop" && e.payload.paths.length) cb(e.payload.paths);
      })
      .then((u) => (gone ? u() : (un = u)))
      .catch((e) => console.warn("File drop unavailable:", e));
  } catch (e) {
    console.warn("File drop unavailable:", e); // never take the app down over drag and drop
  }
  return () => {
    gone = true;
    un?.();
  };
}

/** Pick a 3D model exported from SketchUp / Blender etc. Returns the absolute path or null. */
/** Several model files at once (each STL becomes its own scenery item). */
export async function pickModelFiles(): Promise<string[]> {
  const r = await openDialog({ multiple: true, filters: [{ name: "3D model", extensions: ["stl", "obj", "dae", "glb", "gltf"] }] });
  if (!r) return [];
  return Array.isArray(r) ? r : [r];
}

export async function pickModelFile(): Promise<string | null> {
  const r = await openDialog({ filters: [{ name: "3D model", extensions: ["stl", "obj", "dae", "glb", "gltf"] }] });
  return typeof r === "string" ? r : null;
}

/** Native open/save pickers for show files (".json"; macOS rejects dotted extensions like "show.json"). */
export const showFiles = {
  open: async () => {
    const p = await openDialog({ filters: [{ name: "Show", extensions: ["json"] }] });
    return typeof p === "string" ? p : null;
  },
  save: (defaultName: string) => saveDialog({ defaultPath: defaultName, filters: [{ name: "Show", extensions: ["json"] }] }),
  /** Save dialog for other files (reports). */
  saveAs: (defaultName: string, kind: string, extensions: string[]) => saveDialog({ defaultPath: defaultName, filters: [{ name: kind, extensions }] }),
};

export type ModuleId = "presenter" | "lighting" | "audio" | "visualizer";

type Events = {
  "engine-event": T.EngineEvent;
  "follow-status": T.FollowStatus;
  "shared-sync": T.SharedSyncNote;
  "follow-model-progress": T.ModelProgress;
  "visualizer-frame": T.VizFrame;
  "mixer-feedback": T.MixerFeedback[];
  "mixer-meters": T.MixerMeters;
  "mixer-error": string;
  "song-file-found": T.FoundSong;
  "ccli-download": T.CcliDownload;
};

export function on<K extends keyof Events>(name: K, cb: (payload: Events[K]) => void): () => void {
  if (!inTauri) return () => {};
  let un: UnlistenFn | null = null;
  let cancelled = false;
  listen<Events[K]>(name, (e) => cb(e.payload)).then((f) => {
    if (cancelled) f();
    else un = f;
  });
  return () => {
    cancelled = true;
    un?.();
  };
}
