# CLAUDE.md — Production Control (repo: production-suite)

Church/event production app: Presenter (ProPresenter-style), Lighting (Lightkey-style, with an AI scene
builder), Audio (device discovery + mixer control) and a 3D Visualizer — four modules, one engine.
Targets **macOS and Windows** via Tauri 2. The owner does not write code; Claude does all of it,
so keep changes complete, tested and explained in plain language.

## Commands

```bash
cargo test -p suite-core                 # engine tests — run after any Rust change in crates/
cargo test -p production-suite           # regenerates src/shared/contract.generated.ts (Rust JSON samples)
cd apps/desktop && npm install
npm run tauri dev                        # run the app
npx tauri build --bundles deb            # release build check on Linux (Mac/Win installers come from CI)
npm run typecheck                        # TS check — also proves types.ts matches the Rust JSON
cargo clippy --workspace --all-targets   # lint (currently zero warnings — keep it that way)
```

Test the Audio module without a desk: `python3 tools/fake_x32.py` (pretend X32 on 127.0.0.1:10023 that
answers queries, stores sets and prints every SET), then connect the app to 127.0.0.1 as an X32.
`python3 tools/fake_x32.py --xair` = pretend XR18 on 10024 (connect as X Air). Both hold sources, routing, sends,
buses, DCAs, mute groups and the FX rack; send OSC to them from a script to act as "someone on the desk".

Linux (CI / cloud sessions) needs: `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev
librsvg2-dev libudev-dev libasound2-dev libssl-dev libxdo-dev`. Headless smoke test: `Xvfb :99 &` then
`DISPLAY=:99 npm run tauri dev`, drive with `xdotool`, screenshot with `import -window root`.

## Releases

`.github/workflows/build-installers.yml` builds a universal macOS `.pkg` (tauri builds only the `.app`
with `--bundles app`; a workflow step wraps it with pkgbuild/productbuild, `BundleIsRelocatable` false, and
uploads it with `gh release upload`) and Windows `.exe`/`.msi` on
GitHub's runners and publishes them as a Release named after the version in `tauri.conf.json`.
Runs on every push to `main` (not docs-only), or Actions → "Build installers" → Run workflow.
Pushing tags is blocked from cloud sessions, so don't rely on `v*` tags; same version = installers replaced. Bump the version in
`tauri.conf.json` (and `Cargo.toml` workspace version) for each new release. Installers are unsigned
(macOS ad-hoc `signingIdentity: "-"`; the .pkg replaced the .dmg in v0.14.1 because people ran the app from
the mounted disk image and it stopped opening after they ejected it); INSTALL.md tells users how to get past Gatekeeper/SmartScreen.
Signing needs the owner's Apple Developer account / Windows certificate as repo secrets.

## Architecture rules

1. **One engine, one entry point.** Every state change is a `suite_core::engine::Command` sent through
   `AppState::dispatch` (Rust) / `api.send` (TS). Engine returns `Event`s published on the bus;
   the `events` thread forwards them to all windows as `engine-event`.
2. **Modules are islands.** `apps/desktop/src/modules/<name>/` never imports from another module.
   Shared code lives in `src/shared/`. Only `shared/bridge.ts` imports `@tauri-apps/*`.
3. **suite-core stays dependency-free** (std only, serde behind the `serde` feature with
   `#[cfg_attr(feature = "serde", ...)]`). Protocol code goes here with unit tests; anything needing
   OS/hardware crates (serialport, cpal, reqwest, windows) goes in `src-tauri`.
4. **Types are mirrored by hand** in `src/shared/types.ts`. Serde uses `tag = "type"` +
   `rename_all = "snake_case"` (e.g. `XAir` → `"x_air"`, `ArtNet` → `"art_net"`). Update both sides together.
   Tauri converts Rust snake_case command args to camelCase in JS (`force_llm` → `forceLlm`).
   When you add or change a type that crosses the bridge, add a sample to
   `src-tauri/src/contract_tests.rs`, run `cargo test -p production-suite`, then `npm run typecheck`.
   Never hand-edit `contract.generated.ts`.
5. **The AI never writes DMX.** LLM output is `ParseOutput { intents, unknown }`, validated by
   `ai::resolve` against the patch. Keep the offline parser (`ai/parser.rs`) working for every phrase
   type the LLM prompt advertises — services must work with no internet.
6. **Real-time threads** (`dmx` 40 Hz, `mixer` 20 Hz, `dmx-in`) must never block on the UI. Hold the
   engine mutex briefly; never across I/O or `.await`.
7. Window-creating Tauri commands must be `async` (sync ones can deadlock on Windows). Sync commands run
   on the UI thread, so anything that can wait on the network or hardware (mixer connect, audio device
   scan) is `async` + `tauri::async_runtime::spawn_blocking`.
8. **Editing the show from the UI** goes through `updateShow` in `shared/store.ts`, which sends the whole
   show (`replace_show`). While the user types, the local copy wins: `show_changed` echoes inside
   `QUIET_MS` are ignored and the store re-syncs after a pause (re-reading mid-typing used to drop
   letters). Don't bypass this with direct `replace_show` sends. Fixture-id map keys arrive from JS as
   strings; `Look.fixtures` uses `u32_keys` to accept them (Tauri reads args from a borrowed Value).
   Never use `window.confirm/alert` (unreliable in desktop webviews): use `confirmDialog` from bridge.
   Number inputs that format their value must keep the typed text while focused (see `NumField` in
   VisualizerApp) — re-formatting on each keystroke swallows decimal points.
9. **Presenter rendering**: every slide (thumbnail, Live/Next preview, audience/stream output) goes through
   `modules/presenter/render.tsx` `SlideRender` with the presentation's `Theme` and the media layer, so the
   operator sees exactly what the room sees. Sizes use container units (`cqh`) of `.render` — never pad
   `.render` itself (cqh measures its content box). Layers (media, audio, countdown) live in the engine
   (`engine::Layers`, `LayersChanged`); audio plays only in the main window (`shared/AudioLayer.tsx`).
   Media files are referenced by absolute path and loaded via the Tauri asset protocol (`mediaUrl`).
10. **Drag and drop** uses `shared/drag.ts` (pointer events: `startDrag` + `useDropTarget`), never HTML5
   `draggable` — that is unreliable in Tauri webviews (Windows' file-drop handler swallows it) and can't be
   driven headlessly. xdotool mousedown/mousemove/mouseup exercises it in Xvfb.
11. **Fixture library**: `apps/desktop/public/fixture-library.json` is generated by
   `tools/build_fixture_library.py` from the Open Fixture Library (MIT) and QLC+ fixtures (Apache 2.0);
   keep `fixture-library-LICENSES.txt` next to it. Library modes become show profiles via
   `profileFromLibrary` (Lighting › PatchView) when patched; the engine never reads the library.
12. **Layout debugging without Tauri**: Playwright against the Vite dev server (`localhost:1420`) with a
   stub `window.__TAURI_INTERNALS__` (invoke → show JSON from contract.generated.ts, convertFileSrc) shows
   the real DOM/CSS — far quicker than guessing from Xvfb screenshots. Beware class-name clashes in the
   single global stylesheet (e.g. `.output` is the output-window class).
13. **Background video**: use `PlayVideo` via `MediaFill play` (presenter/render.tsx) — React never writes the `muted` attribute and
   WKWebView won't autoplay a video it doesn't see as muted (it freezes on the first frame). Videos drawn to a
   canvas (visualizer/screen.ts) must stay attached to the document or WebKit pauses them.
14. CSS must work in WKWebView on older macOS (Safari < 17.4): no vertical `writing-mode` range inputs
   (use the rotated `.vfader-wrap` pattern), check caniuse for newer features.

## Lyric Follow (Presenter › Follow tab)

* Built in a separate Claude session on top of the original upload, merged in v0.10.0.
* Core logic: `crates/suite-core/src/presenter/follow.rs` (tested). It only decides **when** to go to the
  next slide — never which. Context is [last 8 words of previous slide][live slide][next slide]; fuzzy
  Smith-Waterman alignment of the last 10 heard words; cursor only moves forward.
* "Next" = `Show::play_order()` (running order, each song in its chosen arrangement, repeats included —
  same as `presenter/groups.ts` `sequence`). A repeated chorus is located with `Show::locate(order, slide,
  after)`; `FollowRuntime.pos` remembers where we are so the second chorus goes to the bridge, not verse 2.
* Desktop: `src-tauri/src/lyric_follow.rs` (cpal capture of one channel → 16 kHz ring → every 0.9 s the last
  6 s through a voice gate → `transcribe.rs` (whisper-rs 0.14, Metal on mac) → follower). Auto advances
  dispatch `Command::GoSlide`, so slide triggers still fire. `pending_auto` tells an auto advance apart from
  a manual one in `on_slide_live`. `follow_start` is async + spawn_blocking (opening audio waits).
* UI: `modules/presenter/LyricFollow.tsx` (panel; `useFollowEnter` = Enter takes the suggestion in Assist);
  next tile gets `follow-next` / `follow-ready`. Word numbering must match `normalize_word`.
* Settings in `Show.lyric_follow`; input device/channel/model/gate per computer in `Settings.follow_input`.
  Models (ggml tiny/base/small .en) download from huggingface.co into the app data folder.
* Building needs CMake + a C/C++ compiler + libclang (whisper.cpp). Build without it:
  `--no-default-features --features usb-dmx,audio`.

## Integrations (v0.13.0)

* **SongSelect / ChordPro**: `suite_core::presenter::songselect::import_song` (tested) reads SongSelect lyric .txt
  (title, sections, footer: `CCLI Song #`, writers `A | B`, `©…`), ChordPro (`{title}`, `{ccli}`, `{soc}`, chords
  stripped) and plain lyrics; ALL-CAPS headings are title-cased. (v0.24.0 replaced this with `song_import` + "Add song", below.) Commands `import_song_files` / `import_song_text`
  (src-tauri `songs.rs`); Library "⇪ Import", drag files onto the Presenter (`bridge.onFileDrop`: song files →
  Library, media → bin), "+ Song" paste. `Presentation.authors/copyright`. Partner-only SongSelect API is NOT used.
* **CCLI**: `Show.ccli {license, footer: first|last|all|off}`; `render.tsx ccliFooter` puts the notice on song slides
  (audience + previews, not stream). Usage log `songs.rs` (SlideLive → `ccli-usage.json` in app data, one entry per
  song per 6 h); Presenter toolbar © CCLI = settings + report (copy / CSV via `write_text_file`).
* **MIDI triggers** (MultiTracks Playback / Loop Prime / controllers): `Show.midi_triggers` (`MidiTrigger {control,
  number_is_index, action: MidiAction}`), run in the engine (`Engine::midi_action`, tested): next / previous (play
  order), section by name in the live song, slide N, service item N (program change N+1 shown as "Program N"),
  any `SlideTrigger`. `MidiMessage::ProgramChange`. UI: Presenter › Tools › MIDI (`MidiTriggers.tsx`, learn).
* **Planning Center**: src-tauri `pco.rs` (Personal Access Token in `Settings.pco`, Basic auth; service types,
  plans, items with `include=song,arrangement`; mapping unit-tested on sample JSON). UI `PlanningCenter.tsx`:
  import a plan as a NEW service file (asks for the path first, saves the open service, reuses Library songs by
  CCLI/title and adds PCO's sequence as an arrangement via `mapSequence`).

* **Lighting on media** (v0.14.0): `MediaItem.triggers` (any `SlideTrigger`, incl. new `Effect {effect, on}`) run by
  `Engine::media_triggers` whenever the media layer CHANGES to that item (bin click `SetMedia` or a slide's
  `SlideTrigger::Media`; same item again doesn't re-fire; depth-limited like macros). UI: 💡 on bin tiles
  (`MediaCuesEditor` in panels.tsx reuses `ActionList`, which also gained "+ Lighting effect…").

## Audio meters + pre-amp (v0.16.0)

* `ChannelParam::Gain{db}` (-12..+60) / `Phantom{on}` go to the HEAD AMP (`/headamp/NNN/` X32 000-based 3 digits,
  X Air `/headamp/NN/` 1-based), assuming default routing ch N ← local input N; `Invert{on}` / `Trim{db}` (-18..18, X32
  only) are `/ch/NN/preamp/…`. `processing.rs` functions take an `OscDesk` (X32 / XAir) for these differences.
* Meters: `mixer/meters.rs` (tested) parses the `/meters/1` blob (X32: LE float32 ×96 = levels, gate gain, comp gain;
  X Air: LE int16 1/256 dB, first 16 = channels, no gain reduction). `MixerConnection` re-requests every 8 s, keeps the
  newest frame (`take_meters`); the `mixer` thread emits `mixer-meters` (not an engine event). UI `audio/meters.tsx`:
  ballistics store + rAF drawing straight to the DOM (no React re-render per frame), `LedMeter`, `GrLed`, `GrBar`.
  `tools/fake_x32.py` streams fake meters and stores head-amp state.

## DMX network (v0.17.0 — fixes sACN flicker / Art-Net not connecting)

* Cause of the flicker: the CID came from the process id with a sequence counter per sender (rebuilding outputs reset it),
  and the demo show's default sACN U1 output fights any other console (Lightkey) on U1 at priority 100.
* `suite_core::dmx::sacn` / `artnet` are pure packet build/parse (tested); `dmx::sources::SourceTable` (tested) tracks
  every OTHER source per universe (CID/name/IP/priority/packets/s), drops our own CID, late/duplicate sequences,
  preview and terminated packets, times out at 2.5 s, merges highest priority then HTP. Inputs never feed outputs.
* `DmxOutput { #[serde(flatten)] kind: DmxOutputConfig, name, enabled, interface, refresh_hz, send_on_change }` — old
  show files still load. `dmx::output_conflicts` blocks two enabled outputs with the same wire destination
  (`rebuild` skips the second) and warns when sACN and Art-Net send the same show universe.
* src-tauri `dmx_net.rs` `NetHub` (one per app, in `AppState.net`): one random CID per install (`Settings.sacn_cid`),
  one sACN sequence counter per universe and one Art-Net sequence per port address for the whole run; sACN send sockets
  per adapter (`multicast_if`), Art-Net sockets bound to `<adapter>:6454` with address reuse; one `dmx-in` thread
  reads everything (sACN 5568 multicast joins for output + Visualizer universes, ArtDmx, ArtPollReply → `nodes`).
  Art-Net has no CID: a packet is "ours" only if it comes from a local IP AND carries one of our last 16 sequence numbers
  for that port address (so Lightkey on the same Mac still shows up).
* `dmx_out.rs`: per-output refresh (≤ 40 Hz), send-on-change + 1 s keep-alive, Test (flash ch 1 / chase patched
  fixtures, 8 s), `dmx_output_status` = packets/s, last error, other sources, conflicts, CID.
* Sharing with Lightkey (v0.17.1, owner saw Lightkey's white flash back to this app's black): `DmxOutput.when_dark`
  (`WhenDark` auto | quiet | keep_sending, default auto). `lighting::universe_is_dark` (dimmers 0, or emitters 0 without a
  dimmer; pan/tilt/defaults ignored; unpatched channels 0) + `dmx::should_go_quiet` (dark ≥ `QUIET_AFTER_MS` 1.5 s and,
  in auto, another source heard on the same or matching universe — sACN N ↔ Art-Net port N−1, `dmx_out::others_for`).
  Going quiet sends 3 sACN stream-terminated packets (`NetHub::terminate`); also when an sACN output is removed/paused
  (`rebuild`) and on app exit (`RunEvent::Exit` → `dmx_out::stop_all`). Network outputs only. `OutputStatus.quiet`.
  Auto can't hear Art-Net unicast between other machines → offer "quiet".
* UI `shared/settings/DmxOutputs.tsx`: list with status dots + an Edit dialog (destination, Net/Sub-Net/Universe ↔ port
  address with the numbering note, Discover nodes → Use, adapter, refresh, live status, tests). Visualizer › external
  input picks protocol + adapter and lists who it hears.

## Branding

The app is **Production Control**, "created by Freeman Creative" (owner's ministry/brand) — renamed from "Production Suite"
in v0.28.0 (`productName`, window titles, Mac .pkg `Production-Control-<v>-mac.pkg` / "Production Control.app", sACN source
name, MIDI client name). The bundle `identifier` stays `app.productionsuite.desktop` ON PURPOSE: the app data folder (settings,
speech models, CCLI log, SongSelect downloads, media previews) follows it. The repo and crate names stay too.
Icons (owner's design, Dec 2026: orange rounded square, three black circles — video / sound wave / light): `src-tauri/icons/
icon.icns` and `icon.ico` are the owner's files as given; the PNGs come from `npx tauri icon` on the full-bleed SVG rendered at
1024 px. `public/brand/app-icon.png` (256 px) = top-bar badge, loading screen and favicon, with "Production Control / created by
Freeman Creative" beside / under it (App.tsx `.app-name`, `.splash-name`, Settings › About). `public/brand/mark.png` (CF mark)
and `freeman-creative.png` are no longer shown but kept.

## Hardware / protocol facts used

* Art-Net ArtDmx UDP 6454; sACN E1.31 UDP 5568, multicast 239.255.hi.lo.
* Enttec DMX USB Pro: `7E 06 lenLSB lenMSB 00 <512> E7`. Open DMX: FTDI, 250 kbaud 8N2, host does BREAK/MAB.
* X32/M32 OSC UDP 10023, X Air UDP 10024, `/xremote` renew < 10 s; `/ch/NN/mix/on` 1 = unmuted.
* A&H SQ and Avantis: MIDI over TCP 51325 (Avantis protocol requires firmware 2.0+). NRPN tables in
  `mixer/allen_heath.rs` are marked VERIFY. Their public MIDI protocols have **no EQ / gate / compressor**;
  `MixerCommand::basic()` reduces channel commands to fader/mute for them and the UI explains the limit.
* X32 / X Air channel processing (`mixer/processing.rs`): `/ch/NN/` + `preamp/hpon|hpf`, `eq/on`,
  `eq/B/type|f|g|q` (B=1..4), `gate/on|thr|range|attack|hold|release`, `dyn/on|thr|ratio|knee|mgain|attack|hold|release`,
  `mix/fader|on|pan`, `config/name`. Values are normalised 0..1 (lin or log over the documented range;
  EQ Q runs backwards 10→0.3) or int enums (EQ type 0..5, ratio index 0..11). Sending an address with no
  args queries it; replies come back through `MixerProfile::decode` as `MixerFeedback.update`.

## Tempo (v0.18.0)

* `suite_core::lighting::tempo::TempoClock` (tested): continuous beat count (`beat_at`, `phase`, `beat_phase`); `set_bpm` never
  makes effects jump; `tap` averages the last 8 intervals, resets after a 2 s gap, puts the beat on the tap; `midi_tick` (24 ppqn,
  2-beat window, reports changes ≥ 0.5 BPM) / `midi_start`. BPM clamped 20..300.
* Engine: `Command::TapTempo | SetBpm | ScaleBpm | MidiClock`, `Event::TempoChanged {bpm, beat_phase, source}`
  (`TempoSource` tap/manual/song/cue/action/midi_clock). Sources: `Presentation.bpm` when a DIFFERENT song goes live (skipped
  when `Show.tempo.tap_overrides_song` and the tempo was tapped / MIDI clock), `Cue.bpm`, `SlideTrigger::Tempo` (slides, macros,
  media cues, MIDI triggers), Show-page `TapTempo` item. MIDI clock only when `Show.tempo.follow_midi_clock`; `midi_link`
  sends 0xF8/0xFA as `MidiClock` (never `MidiReceived`). MIDI clock OUT is not implemented.
* Effects: `Effect.rate` Master (× `multiplier` 1/8..8, 1 cycle = 1 bar at ×1) | Fixed (`bpm`) | Free (`speed` s);
  `effects::cycles(e, clock, t)` → `apply(.., cycles, ..)`.
* UI `shared/Tempo.tsx`: top-bar `TempoChip` (beat light, BPM, TAP; click → `TempoPanel` with nudge, ×2/÷2, options, learnable
  tap key `Show.tempo.tap_key`, default "t"); `BeatLight` is rAF + classList (no re-render per beat). Store `tempo.beatAt`
  is a `performance.now()` time. Song BPM in Presenter edit header, cue ♩ on cue tiles, "Tempo" in `ActionList`.
* Visualizer remembers its External sACN / Art-Net source per computer (localStorage `visualizer.source.v1`).

## Effects engine (v0.19.0)

* `suite_core::lighting::effects` (tested): an `Effect` drives ONE `layer` — intensity (between `min`/`max`, `intensity_mode`
  multiply the look's level — unset level counts as full — or replace; optional `palette[0]` colour), colour (`palette` +
  `blend` snap/fade; lights with no level come on at `max`) or position (`shape` circle/figure8/pan_sweep/tilt_wave/fan/cross/
  ballyhoo around `centre` = current pan/tilt or a position preset, `width`×`height` degrees ÷ profile pan/tilt range, clamped
  0..1, 16-bit via render). Targets `groups` + `fixtures` (none = every light the layer can move), filtered by capability.
  Phase per light: `effect_fixtures` order (left→right by x, group, centre-out, odd/even, seeded random) → `slots` (blocks,
  wings mirror, centre-out pairs, odd/even = 2 slots) → `light_phase` (spread fraction 1 = 360°, reverse, bounce) →
  `wave_value` (sine/triangle/ramps/square duty/step = 1/N on/random/smooth random, hash-seeded, no rand crate).
  `apply(show, e, cycles, amount, look)`; amount = live size × fade, 0 / `enabled: false` = untouched.
* Old files: `kind`/`group`/`color`/`color2`/`level` are read, `Effect::upgrade` (via `Show::upgrade`, called by `Engine::new`
  and `ReplaceShow`) converts them and they are never written again. `presets()` / `find_preset` (names + aliases) = built-ins;
  `Show.effect_presets` = owner-saved. Tauri `effect_presets` command feeds the picker.
* Engine: `change_effects(start, stop)` is the one place effects start/stop (fade in from `effect_started`, fade out via
  `effect_stopping`), `SetEffectSize` → `effect_sizes`, `EffectsChanged {active, sizes}`. `Cue.effects` start with the cue and
  stop when another cue goes / release (`cue_effects`); `RecordCue` stores the running effects.
* Scene builder: `Action::Effect(EffectRequest {preset, multiplier, colours})` / `Action::StopEffects`; parser handles preset
  names/aliases, speed words (slow, half tempo, double time…), colour lists ("red and blue chase" isn't split at "and").
  `apply_intents` names AI effects "<Target> · <Preset>" (same name = replaced) and stops other running effects on the same
  lights + layer.
* UI `modules/lighting/Effects.tsx`: tiles (click start/stop, size slider while running, stop all), `PresetPicker`, floating
  `EffectEditor` (live: it starts the effect so the plan/Visualizer preview it), Save as preset, `CueEffects` ✦ on cue tiles.

## Match background (v0.20.0)

* The ENGINE owns on/off: `Command::MatchBackground {on, fade_ms, groups}` (`MatchAction`, also `SlideTrigger::MatchBackground`
  for slides / macros / media cues / MIDI triggers, `Cue.match_background`, the Show-page button, AI `Action::MatchBackground`
  "match background on back wall" / "stop matching") → `Engine::set_matching` → `matching: Option<MatchState {fixtures, fade_ms}>`,
  `Event::MatchBackgroundChanged`, `EngineStatus.match_background`. Off = matched lights leave the programmer with a fade.
* Which lights: `suite_core::lighting::matching` (tested). `Group.role: Option<GroupRole>` (stage, back_wall, side, house, front_wash,
  spot, effects; None = `GroupRole::guess(name)`); house / front wash / spot don't follow by default. `Show.match_background
  {fade_ms (default 1500), groups: [{group, follow}], fixtures: [{fixture, follow}]}` overrides; a light in several groups follows
  only if all do, unless it has its own choice. An action's `groups` = exactly those groups. UI `lighting/MatchSettings.tsx` (⚙ next
  to Match background; TS mirror of the follow rules — keep `guessRole` = `GroupRole::guess`).
* The MAIN window's `bgmatch.ts runMatchingFromEngine` runs the pixel sampler while the engine says on (phase `waiting` when no
  background), sends `match_frame {look, fade_ms}`; the first frame of each new background carries the fade (engine `start_fade`
  from the last output, later frames just move the target). The engine ignores frames while off and keeps only matched lights.

## Patch import (v0.21.0)

* `suite_core::lighting::patch_import` (tested): `decode_text` (UTF-8 ± BOM, UTF-16 LE/BE BOM = Excel "Unicode text", else
  Latin-1), `parse_patch` (delimiter tab/comma/semicolon chosen by the row with most heading aliases in the first 30 lines;
  `field_for` aliases; `parse_address` 1.001 / 1/1 / 2:17 / U3:100 / absolute 529 = 2.17; universe 0 in the file → +1 with a note;
  channels from a column or "13ch" in the mode), `match_row` (exact manufacturer family + model — show profiles before library —
  then mode by name, else by channel count; then fuzzy bigram Dice ≥ 0.62 with a usable mode; else `needs_profile`), `preview`
  (rows without an address get the first free gap; overlaps inside the file and with the current patch; past 512).
  `manufacturer_family` drops DJ/Professional/Lighting… and maps ADJ → American DJ.
* REAL Lightkey export (owner's Demo_Project.tsv, Dec 2026; test `real_lightkey_export`): tab-separated, columns Universe,
  Address (`001`), Count, Manufacturer, Model, Manufacturer & model, Mode (`Mode 1`), Channels, Short name (= name), External
  reference, Comments, Position X, Position Y. Count > 1 expands to N fixtures packed by footprint ("Name 1…N").
  `ImportRow.x/y` → `PatchImport.tsx fromPlan` places fixtures from Lightkey's plan (fit 12 × 8 m, centred, bigger Y = downstage —
  VERIFY orientation against Lightkey's stage view; height/aim from the fixture kind).
* The engine never reads the library: `lighting/library.ts` (`libraryCandidates`, key = "manufacturer␁fixture idx␁mode idx",
  `profileForKey`) sends a flat candidate list to the async Tauri command `patch_import_preview {path, library}`.
* UI: Patch › ⇪ Import… (`lighting/PatchImport.tsx`): preview table (✓ matched / ≈ check, untick to refuse / ⚠ needs profile,
  overlaps; existing-patch overlaps only when merging), Replace (confirm; removes old fixtures from groups/cues/positions/match
  list) or Merge, groups per fixture type or from the Group column, lay out each type on its own line. Unmatched rows get
  `FixtureProfile.needs_profile` placeholders (`needs-profile-<slug>-<n>ch`, generic `other` channels) — hatched orange in the grid,
  banner + `ProfileTools.tsx` `ProfileEditor` (channel list editor, clears the flag) / `FindProfile` (library search, highlights
  modes with the same footprint, swaps every fixture using the profile, drops the placeholder).

## Audio desk model (v0.22.0)

* `suite_core::mixer::params` (tested): `MixParam` (serde tag `param`) = input source / USB return / input routing (read only) /
  head-amp gain + 48 V **by head amp** / send level + on / bus fader, mute, name, to-main / DCA fader, mute, name / DCA + mute-group
  bitmasks / mute group on / FX type, param (desk 0..1), source (read only), return fader + mute / X Air FX send.
  `MixQuery` (tag `scope`) routing | headamp | bus | dcas | fx. `MixerCommand::Set {param}` / `Query {scope}`.
  `MixerFeedback.mix` carries decoded desk-wide values (`update` stays for channel-strip settings).
* `Capabilities` per profile (`MixerProfile::capabilities`, in `MixerStatus.capabilities` when connected): counts, flags
  (`input_source_select`, `usb_return_switch`, `preamp_remote`, `send_on_switch`, `bus_to_main`, `names`, `fx_send` none/direct/
  via_bus…), `sources` + X32 `routing` options (head amp = routing block's base + offset; `headamp_for`, mirrored in TS
  `desk.ts headampFor`), `fx_types` (`mixer/fx.rs` catalogue: 61 types, named pages for reverbs/delay/chorus/flanger — labels
  only, the desk's 0..1 value is what's sent), `unsupported` (feature → one-line reason the UI shows; "readback" for A&H) and
  `untested` (UI shows an "untested" pill).
* X32: `/ch/NN/config/source` (0 off, 1-32 In, 33-38 Aux In, 39-40 USB, 41-48 FX L/R, 49-64 buses), `/config/routing/IN/1-8…25-32`
  (0-3 local, 4-9 AES50-A, 10-15 AES50-B, 16-19 card → no head amp), sends `/ch/NN/mix/01-16/level|on`, `/bus/NN/mix/st`
  (= subgroup; the X32 has no separate groups), FX 1-4 only (5-8 are insert-only, different type list), FX return = `/fxrtn`
  pair 2n-1/2n (both set, odd decoded), FX fed by `/fx/N/source/l` bus → FX sends are that bus's sends.
  X Air: `/ch/NN/config/insrc` (0-15 In, 16/17 Aux) + `/ch/NN/preamp/rtnsw` (USB return), `/bus/1-6`, sends 07-10 = FX 1-4,
  `/rtn/1-4`, no send on/off, no subgroups. SQ: sends (input→aux NRPN base 0x40/0x44 + (in-1)*12 + (aux-1)), aux master
  level/mute, DCA level/mute (all VERIFY); no patching / pre-amp / FX / DCA assign over MIDI. Avantis: fader/mute/scene only.
* `processing::osc_decode` no longer decodes `/headamp` (it assumed default routing); `ChannelParam::Gain/Phantom` still encode
  that way for old callers, but the Audio UI sends `PreampGain/Phantom` to the head amp behind the channel's source.
* `MixerConnection` queues read requests (`Query`, `QueryChannel`) and sends 16 per 50 ms tick: a burst of ~300 UDP queries
  overflowed the fake desk's receive buffer (a real desk can drop them too).
* UI `modules/audio/`: `desk.ts` (DeskState + `applyMix` reducer, source labels, FX unit maths), `DeskViews.tsx` (`SendsView`
  sends-on-faders per bus with the bus master first, `DcaView` DCA strips + assign grid + mute groups, `FxView` type picker by
  family, parameter page, return, sends direct or via bus). AudioApp tabs Console | Sends | DCAs & mute groups | FX | Devices
  (`audio.tab` in localStorage); pre-amp block has the Input picker, gain/48V follow the source, "no remote pre-amp" for USB /
  FX / bus / card sources; strips show a non-default input under the name. Connect / ⟳ Read desk reads channels + routing +
  DCAs; buses and FX are read when their view opens.

## Media bin overlay (v0.23.0)

* `presenter/panels.tsx` `MediaBin`: ONE panel with folders (`MediaFolders bare` + new playlist), tile grid and a preview
  column (hover = preview, click = on screen / play, 💡 cues, ON SCREEN marker). Hidden until the toolbar Media button; Media
  again or Esc closes it. It is a grid item of `.pp` (`.pp-mediabin`: row 2, columns 1-2, `align-self: end`, z-index) lying
  OVER the left + centre columns — nothing underneath moves or resizes. Height = `presenter.bin3` (drag the top edge).
* Esc: the bin listens in the CAPTURE phase and `preventDefault`s; App.tsx's "Esc clears the slide" skips `defaultPrevented`
  keys. Ignored while dragging (`body.dragging`) or while a `.modal-back` is open; closes the bin's own pop-ups first.
* Remembers the folder and each folder's scroll position in localStorage `presenter.mediabin.v1` (debounced 150 ms, flushed
  on folder change and on close). `.pp-bin-grid` needs `grid-auto-rows: max-content` — tiles clip (overflow hidden), so
  otherwise a fixed-height grid squashes the rows instead of scrolling.
* Tiles drag with `startDrag` kind "media" onto slides (media cue) and onto playlist folders in the bin.

## Adding songs (v0.24.0)

* `suite_core::presenter::song_import` (tested): every format → one `ImportedSong {title, sections {label, lines, chords},
  arrangement, arrangements, ccli, authors, copyright, license, key, bpm, time, format}`; `parse_song(text, fallback)` sniffs
  SongSelect .txt / ChordPro / OpenLyrics XML / ProPresenter 6 `.pro6` (VERIFY, no real file) / plain; `to_presentation(song, id,
  max_lines)` → `Presentation` (+ `key`, `chart` = chord lines, `source {format, file, imported_at}`); an order that differs from the
  written one becomes the selected arrangement. `xmlish.rs` = tiny std-only XML / base64 / RTF→text for OpenLyrics + Pro6.
* SongSelect footer is read by LINE PATTERN, not position (`footer_kind`): newer layout = writers (comma list) → `CCLI Song #N` →
  `©` (publishers `;`) → "For use solely…" → `CCLI License #N`; older = `CCLI Song # N` → writers `A | B` → `©` → `(Admin…)`.
  Tests use three of the owner's real downloads with the LYRICS REPLACED by placeholders and a fake licence # (`tests/data/`;
  the repo is public — never commit real lyrics or the church's licence number). ChordPro: `{key}`, `{tempo}` → BPM, `{time}`,
  `{meta}`, `{chorus}` recall, chords kept in `chart`; a line of only `[A]` chords is chords, not a heading.
* Slides split evenly (`lyrics::split_balanced`: 9 lines at 4 → 3+3+3, never a lone line). Lines per slide is chosen in the review
  (localStorage `presenter.linesPerSlide`, default 4).
* src-tauri `songs.rs`: `import_song_files` (files or folders up to 3 deep → `ImportedFile {path, song, presentation, error}`),
  `parse_song_text`, `build_song` (review preview), `open_ccli_site` (allow-listed SongSelect / CCLI URLs), `open_ccli_report`
  (writes `ccli-report.html` to app data and opens it in the browser). ProPresenter 7 files are refused with "export as text".
* Downloads watcher `song_watch.rs`: `Settings.song_watch {enabled, folder (None = Downloads), move_imported}`, `notify` watcher +
  `Tracker` (tested: waits until size + mtime are unchanged 1.5 s, ignores files older than the watch start and dot/temp names);
  only files that pass `is_songselect_download` (SongSelect footer or ChordPro `{ccli}`) → `song-file-found {file, moved_to}`.
* UI: one entry point `presenter/AddSong.tsx` (Library "+ Add song", or drop files/folders on the Presenter): drop zone, Choose
  files / folder, paste box, Open SongSelect ↗, watcher settings; several files → `BulkImport` (duplicates default to skip); one →
  `SongReview` (title / key / BPM / CCLI / writers, section chips: click or drag (`rv-section` / `rv-order`) to build the order,
  lines-per-slide slider, live `SlideRender` preview, Save to library / Add to service, duplicate bar Update / Keep both / Skip).
  Main window `shared/SongToasts.tsx`: watcher finds land in the "Inbox" library (`shared/songInbox.ts` `INBOX`, `fileSong`,
  `findDuplicate` = same CCLI # or, with no numbers, same title); toast Add to service / Edit (`requestReview` → Presenter review)
  / Undo; duplicates ask first. "Update" keeps the song's id, theme, library, slide cues (`carryTriggers`) and valid arrangements.
  `adoptLicense` fills the show's CCLI licence # from a SongSelect file when it's empty.
* Library search (`Sidebar.tsx searchLibrary`) matches title, writers, CCLI # (3+ digits) and lyric lines (shows the line).
* CCLI: `CcliSettings {license, streaming_license, footer, stream_footer}`, both footers default OFF. `render.tsx ccliFooter(show,
  pid, sid, output)`: the stream uses `stream_footer` + "CCLI Streaming License #". Stage display shows the song key.
  Usage log `UsageEntry.stream`: one projection entry per song per day/service, plus a stream entry when a Stream output window is
  open. `Ccli.tsx` report: date range, Projected / Streamed columns, Copy, CSV, Print… (`toHtml`). The UI says automatic
  reporting isn't possible (CCLI partner API only) and links reporting.ccli.com.

## SongSelect window, adding slides, word-by-word Lyric Follow (v0.25.0)

* In-app SongSelect: src-tauri `ccli_window.rs` `open_ccli_window(url)` (async; allow-listed CCLI URLs via `songs::ccli_url_allowed`)
  opens window label `ccli` on the real site (the owner signs in there; no capability lists it, so it has no IPC). `on_download`:
  `Requested` → saved to app data "SongSelect downloads" (safe unique name; remembered per URL because macOS reports no path on
  `Finished`); `Finished` → song files go through `import_file` and are emitted as `song-file-found` (same Inbox toast as the
  watcher); other files (chord-chart PDFs) open with the system viewer. Event `ccli-download {file, outcome: song|opened|failed,
  error}` → main-window log. Add song › "Open SongSelect" uses it ("Use my web browser instead" keeps `open_ccli_site`); the CCLI
  panel's reporting link opens in it too.
  v0.26.1 (owner: Download did nothing): SongSelect starts downloads from page script, which `on_download` never sees. The window
  now gets `ccli_window.js` as `initialization_script`: it records blobs from `URL.createObjectURL`, catches `<a download>` /
  blob: / data: clicks (capture listener + `HTMLAnchorElement.prototype.click`), `window.open` of download-looking URLs, and a
  lyrics file shown as text/plain; song text (song extension or lyrics-like, not HTML/JSON, ≤ 300 KB) is handed over by navigating
  to `https://production-suite.invalid/import?name=…&text=…`, which `on_navigation` cancels and imports (`bridge_song`,
  `save_and_import` → `finished`). Other files (PDF charts) are shown in the window. `on_new_window` opens target=_blank links in the
  same window; the script adds a small "◀ Back" button. Tested in Chromium against a fake SongSelect page (all four styles).
* Adding slides: `presenter/groups.ts insertSlide(p, {after, entry, blank}, make)` — a normal slide joins the group of the slide
  before it; a blank slide gets its own group "Blank", "Blank 2"… and, if an arrangement is selected, is put into it after the
  clicked entry. Show mode: ＋ on each tile (New slide after / Blank slide after / Edit words…), "+ Slide / + Blank" tile at the end
  of each presentation — REMOVED in v0.26.1 (owner wants adding slides only in Edit / Reflow). Edit mode: ＋ / ▢ on each card,
  + Add slide / + Blank slide. Reflow: "+ Slide" (blank line at the cursor) and "+ Blank slide" (an empty `[Blank]` section at the
  END of the cursor's section — never splitting it). `parse_lyrics` turns an empty `[Blank…]` section into one empty slide (tested).
  Reflow Apply = `reflowBlocks`: a later block with the same name is a repeat only if its words match; otherwise it becomes
  "Name (2)" (it used to be dropped — lost lyrics).
* Lyric Follow timing (owner: it moved in 2–3 word jumps): `transcribe.rs` asks whisper for token timestamps and returns
  `Transcript {text, words: [(word, end ms)]}` (`words_from_tokens`, tested: joins sub-word tokens, drops [..]/(..) annotations);
  the follow thread transcribes every 0.4 s (was 0.9) and maps word ends onto the follower clock (`captured_ms` − chunk length);
  `LyricFollower::hear_timed` learns the singer's pace (ms/word, smoothed) and when the last heard word ended; a `follow-tick` thread
  calls `tick(now, voice)` every 50 ms, which runs at most ONE word (`MAX_LEAD`) past what was heard while the voice gate is open and
  the singer hasn't paused (> 4 words' time), never past the live slide's end. `FollowSettings.predict` (default on) = "Follow word by
  word". `apply_update` is shared by hearing and ticks (follow lock → engine lock order, dispatch outside the lock).
  Blank slides have no words, so Lyric Follow never advances off them by itself.
* Jumps (v0.26.0, owner: leader goes back to the bridge / out of order): `FollowSettings.jump` (default on). `set_song` gets every
  slide of the LIVE song (`lyric_follow.rs song_slides`: running order starting after the live slide, wrapping, then slides the
  arrangement leaves out — first wins ties, so of two identical choruses the one ahead is chosen). When the heard words are not
  explained by the live context (`align` conf < min or behind the cursor), `find_jump` aligns them against each other slide:
  ≥ 4 words matched, conf ≥ 0.75, score clearly above the local one, same slide on 2 hearings in a row → `FollowUpdate.jump`
  (replaces `advance`; manual hold still blocks). Auto: `take_jump` → `land_at(slide, word)` + `pending_jump` + GoSlide; the new
  slide starts following at that word with no manual pause. Assist: `FollowStatus.jump`, tile `follow-jump` (cyan), Enter /
  `follow_take` takes the jump. Only the live song is searched (other songs share too many words).

## Media inspector, bin stall, Lyric Follow blanks + calmer jumps (v0.27.0)

* Owner: the media bin wouldn't open while a VIDEO was on screen (Clear All fixed it; Mac). Could not reproduce in Chromium; the bin
  used to start one video player per video tile (`#t=0.5` stills) plus a playing copy of the on-screen video in its preview column —
  several players on the same file through the asset protocol at once. Now: `MediaItem.thumb` (192×108 JPEG data: URL) made by
  `presenter/mediaThumbs.ts useVideoThumbs` (one at a time, crossOrigin canvas grab, "" = tried and failed, NEVER while a video is
  on screen); tiles/slide thumbnails use it (`MediaFill` play=false → `<img>`); without a still and with a video on screen tiles show
  a ▶ placeholder; the preview column plays a video only while pointed at. VERIFY on the Mac that the bin now opens.
  v0.27.1 (owner: bin opened, but videos must be visible without hovering): moving previews = a STRIP of 6 frames (160×90 each, one
  JPEG) per video, kept in app data `media-previews/` (src-tauri `media_cache.rs`: `media_strips(paths)` → existing, `save_media_strip
  (path, jpeg bytes)`; name = hash of path + size + mtime, tested) — NOT in the show file (sent whole on every edit). `mediaThumbs.ts`
  makes strip + still in one pass (never while a video is on screen), `stripFor` / `useStripVersion`; tiles + preview show
  `VideoStill` (`.media-strip`: CSS `steps(6)` over a 600%-wide background, no JS, no player). The preview column plays the video
  itself whenever no video is on screen; while one is, it shows the strip and plays only while pointed at.
* `MediaItem.settings: MediaSettings` (suite-core, serde default; TS mirror + `shared/mediaLook.ts` DEFAULT / `mediaFilter` /
  `mediaFlip` / `plainLook`): brightness, contrast, saturation, hue, blur (% height), sepia, invert, tint + amount (mix-blend color),
  vignette, scale fill|fit|stretch, flips; transition cut|dissolve|dip|zoom + ms; end loop|hold|clear|next_slide, start_s/end_s,
  rate, volume, fade_in_ms/fade_out_ms. `render.tsx`: `MediaLook` wraps every MediaFill (bin tiles pass `plain`); `PlayVideo`
  (replaces LoopVideo) does trim, rate, rAF fades, end actions; only `main` (the main window's Live preview, `SlideRender main`) is
  heard and sends `set_media null` / `next_slide` at the end. `TransitionMedia` keeps the outgoing layer during the INCOMING item's
  transition (`.media-layer.in/.out/.alone` keyframes). Visualizer screens get `filter` + flips via canvas `ctx.filter` (not drawn
  on WebKit < 18). New engine `Command::NextSlide / PreviousSlide` (= MIDI next/previous, tested).
* UI `presenter/MediaInspector.tsx` in the bin's right column (⚙ on tiles, right-click, or "⚙ Inspector"; Esc closes): Effects
  (quick looks, sliders — double-click resets one), Transition, Playback (videos only); Reset all. Audio files point to the Audio panel.
* Lyric Follow: blank slide (no words) → `Advance` with `auto: false` straight away (Assist: Next ready) and `auto: true` once 2
  words of the next slide are heard (`BLANK_NEXT_WORDS`; `align(.., min_matched)`; confidence divides by min_matched+1). Jumps were
  too eager (owner: "jumps around a lot"): only words heard since the slide went live count, never back to the slide just left
  (`left`), not when the live context explains the words anywhere (a repeated line), ≥ 6 words, conf ≥ 0.8, +2 words better than
  the live context, 3 hearings in a row. Tests cover lingering words and shared lines.

## Stage display layouts + Lyric Follow tuning (v0.29.0)

* `suite_core::presenter::stage` (tested): `StageLayout {id, name, background, items}`, `StageItem {kind, x, y, w, h (0..1), size (%
  of screen height), color, align, bold, visible, caption, text (notes), fill}`, `StageItemKind` current_slide | next_slide | title |
  key | clock | countdown | message | section_map | song_timer | notes; `default_layout()` (TS mirror `DEFAULT_STAGE_LAYOUT` in
  presenter/StageView.tsx — keep in step). `Show.stage_layouts` (empty = built-in), `ScreenOutput.stage_layout` (Settings › Screens
  picks it per stage screen).
* Engine: `live_pos` = place in `Show::play_order` (next occurrence after the previous place; the same slide again keeps it), so
  `Event::SlideLive {.., next, index}` carries the REAL next slide (arrangement + repeats) and the place in the song's order;
  `EngineStatus.live_next / live_index`; MIDI / `NextSlide` follow it too (tested). `Layers.stage_message` + `Command::SetStageMessage`
  (Clear All keeps it, tested).
* UI: `presenter/StageView.tsx` draws a layout from live data (cqh sizing, `--fit` shrink-to-fit for slide / notes / message,
  section map = runs of the song's `sequence` lit by `live.index`, song timer from when the presentation went live); OutputView's stage
  screens use it. `presenter/StageEditor.tsx` (toolbar "▤ Stage layout"): layouts list (new / duplicate / rename / background / delete,
  copies the built-in on first edit), 16:9 live preview with drag-to-move + corner resize (pointer events, 1 % snap, local draft saved
  on release), box inspector, add box. `StageMessageBox` also sits under the Live preview.
* Lyric Follow tuning (owner: still changes too early, gets lost when slides share words): each hearing may move the cursor at most
  (new words since the last hearing + 2) unless the match is strong (≥ 6 words, conf ≥ 0.9); `align` marks places beyond that reach
  (0.35/word) and behind the cursor down, keeps only confident candidates when there are any, and a second try uses just the newest
  5 words (junk in the middle); "already singing the next slide" needs 2 of its words; look-ahead only after a ≥ 4-word match;
  default `words_early` 1 (old shows keep their own value — the owner's may be 3). Tests: repeated phrases on this/next slide,
  a stray hit of the slide's last words.

## SketchUp models in the Visualizer (v0.30.0)

* `suite_core::mesh` (tested): `parse_stl` (binary by exact size, ASCII, lenient fallback), `unit_scale`, `to_stage` (Z-up →
  stage Y-up: (x,y,z)→(x,z,−y)), `split_parts` (union-find over vertices welded at 0.5 mm, biggest first), `limit_parts` (≤ 150,
  the rest merged), `guess_name` (Wall / Floor / platform / Ceiling piece / Step / riser / Small piece / Block), `centre_on_floor`,
  `write_stl`, `match_parts(old, new, tol)` (greedy by bounds, for Replace file).
* src-tauri `models.rs` async `import_model {path, unit, zUp, split, showPath, old}` → `ModelImport {name, source, size, parts, merged,
  folder}`; pieces are written as binary STL (stage metres, centred, on the floor) to "<show stem> models/<file stem> <hash>/part-NNN.stl"
  next to the show (app data `models/` when unsaved). `relink_models` (open_show) re-finds them relative to the show folder.
* Show: `Scenery.visible/locked/material/roughness/parts: Vec<ModelPart {id, name, path, color, material, roughness, visible, locked,
  deleted, min, max, triangles}>`; `Material` presets (black_stage, painted_wall, wood, red_curtain, black_drape, metal_truss, carpet,
  led_screen, glass; TS `MATERIALS` in scene.ts). `SceneryKind::DefaultStage` = the old built-in floor / house / back wall, added ONCE by
  `Show::upgrade` (`visualizer.default_stage_added`), hidden on the first model import; `visualizer.grid` = grid toggle.
* scene.ts: `setViewMode` solid (+ 20° edges) | xray | wireframe | dollhouse (BackSide), `setSection` (clipping planes, lights not cut),
  key DirectionalLight; parts load per file (`userData.partId`, picking selects the piece). `shared/stage3d/ViewControls.tsx` is used by the
  Visualizer and Lighting › 3D (saved per view in localStorage `visualizer.view.v1` / `lighting.view.v1`).
* UI `visualizer/ModelTools.tsx`: `ImportModelDialog` (several files, units / Z-up / split remembered, size in metres + warnings),
  `PartsPanel` (multi-select, material / colour / hide / lock / delete with restore), `replaceModelFile` (keeps matched pieces' settings,
  new ones "(new)", logs missing). Lighting's 2D plan skips hidden items and the default stage, model footprint from part bounds.

## Lyric Follow reliability + rehearsal recorder (v0.31.0)

* Owner (M5 Mac, one singer + guitar, all three models tried): changes too early, changes again right after a change, hunts
  for the words on other slides. Causes found: (1) the Whisper `initial_prompt` was the UPCOMING 36 lyrics — on unclear audio
  Whisper writes out its hint, so it "heard" words before they were sung (early changes, false jumps); `prompt_text` now gives
  only words already sung (up to the cursor). (2) The newest word of each 6 s listen is a guess: `follow::WordAgreement` passes a
  word on only when two listens in a row agree (same word, end within `AGREE_MS` 700) — reset when the voice gate closes; costs
  one listen (~0.4 s). (3) Into the live/next slide only on `FRESH_MIN` 2 matched words sung after the slide went live (a long shared
  line ≥ 6 words counted as "strong" and skipped the reach rule — test `old_slides_last_line_does_not_move_the_new_slide_on`).
  (4) `min_time_ms`: a slide can't be left before half the time its words take at the learned pace (`MIN_TIME_SHARE`), from
  `start_word` (0 or a jump's landing word).
* Rehearsal recorder (Follow panel while listening: ● Record rehearsal / ■ Stop & save, Show recordings): `follow_record {on}`
  copies the capture into `Ring.rec` (16-bit, ≤ 40 min) and logs JSON lines in `FollowRuntime.rec` — `start` (version, model, gate,
  settings), `slide` (sync, prev/live/next text used), `heard` (text, all words + confirmed words with ms since start, prompt,
  latency, level, sung_word, confidence, advance, jump, went), `tick_advance`. Saved to app data "Lyric Follow recordings/
  Rehearsal <UTC stamp>/audio.wav + log.jsonl" (also on stop). Replay a log through `LyricFollower` to tune without a singer.

## Lighting programming, cues + fixture builder (v0.32.0)

* Owner asked: build fixtures with all options, Lightkey-like programming, aliases (only one could be typed), Shift-select
  highlighting text, edit recorded cues, drag cues into the cue list, group cues.
* `FixtureState.params: BTreeMap<String, f32>` (serde default, skipped when empty): any other channel 0..1 of its DMX range, keyed by
  `Attr::key()` ("zoom", "strobe", "white", "color_wheel"…) or "ch<N>" (0-based channel) for unnamed ones; `render_look` writes them
  LAST (they override the automatic RGB→W mix); fades work because the engine lerps DMX frames. `Attr::ALL` / `key` / `from_key`.
  `FixtureState::release(names)` ("intensity", "color", "gobo", "pan", "tilt", "position", a params key, "*").
* Engine commands: `LoadCue {cue}` (programmer = cue look), `UpdateCue {cue, mode: CueUpdate merge|replace}` (stores the programmer,
  clears it, refreshes playback if that cue is active; empty merge warns), `ReleaseFixtureParams {fixtures, params}`,
  `RecordCue {.., group}`, `RecordPosition {name, aliases}`. Tests: `edit_a_recorded_cue_merge_or_replace`,
  `release_takes_single_attributes_out_of_the_programmer`, render `extra_channels_by_attribute_or_number_override_the_mix`.
* `Cue.group: String` + `Show.cue_groups: Vec<CueGroup {name, color, collapsed}>` (UI only; `cueGroups()` adds names cues use).
* UI `lighting/Inspector.tsx`: sections Intensity / Colour (picker, swatches, white/amber/UV/lime/colour-temp sliders, colour-wheel slot
  buttons) / Position (XY pad, pan + tilt in degrees with ±0.1° fine, Centre, presets) / Beam (gobo buttons, shutter, strobe, zoom, focus,
  iris, frost, prism, gobo rotation, speed, effect, control) / Other channels (when all selected share a profile); ⟲ releases a section
  or one slider; selection tools ◀ ▶ (step through the selection one light at a time), Odd, Even, Invert; fixture list marks
  programmed lights (`.prog`). Colours helpers in `lighting/color.ts`.
* UI `lighting/Cues.tsx` (cue strip): groups as blocks (fold, double-click rename, colour, delete keeps cues), Record into a group,
  tiles drag (`startDrag` kind "cue") onto a tile (before it), a group (end), "+ Group" (new group) or the cue list; ✎ / double-click =
  `CueEditor` modal (name, fade, group, tempo, lights with remove ×, Edit lights → banner "Editing … ✓ Save cue (replace) / Cancel",
  Add programmer (merge), Duplicate, Delete). "☰ Cue list" docks `CueList` as a 4th column in Program (`lk-cuelist` in localStorage).
  `CueList.tsx`: steps are drop targets (`StepRow`/`useStepDrop`): a cue on a step's top 30 % = new step before it, elsewhere = add the
  scene to that step; steps drag (kind "cl-entry") to reorder; end zone = new step at the end.
* `shared/ListInput.tsx`: comma-list input that keeps the typed text while focused (re-joining swallowed the comma) — groups (Program +
  Patch) and positions; Store position takes other names too. `.lighting { user-select: none }` (inputs still select).
* Fixture builder = `ProfileTools.tsx ProfileEditor` without a profile (Patch › "＋ New fixture…"): templates (Dimmer, RGB, RGBW, RGBA,
  Dimmer+RGB+strobe, RGBWA+UV, moving head spot / wash) or copy a show fixture, manufacturer/model/mode/type/beam, pan/tilt range, channel
  list (attr, label, default, ↑ ↓ insert remove), colour-wheel slots (name, DMX, colour), gobo DMX values, "still to check" flag, warnings,
  Build & patch N at the next free address (`nextFreeAddress`). Editing an existing type adds "Save as new mode". Id
  `custom-<man>-<model>-<mode>`; a "14ch"-style mode follows the real channel count.

## Gobos in 3D, cue list from the Show page, bin stills, Lyric Follow matching (v0.33.0)

* Gobos: `shared/stage3d/gobos.ts` draws a pattern per slot (canvas, cached; slot N = pattern N — the real glass isn't known) —
  `goboTexture` for `SpotLight.map` (projected on walls / floor / people) and `beamTexture` (streaks around the haze cone, sampled
  from the pattern). Fixtures with > 1 gobo slot get `castShadow = true` (map needs it; nothing casts shadows) with the open texture
  from the start, so a gobo change only swaps textures (no shader recompiles); `renderer.shadowMap.enabled`. Gobo rotation isn't shown.
* Show page: cue buttons drag (kind "cue") into the cue list outside Arrange; `CueList` "✦ Scenes" drawer (`ScenePalette`, by cue
  group) — drag a scene onto / between steps, click = new step at the end. Works in Program's docked list too.
* Media bin: tiles show the still (`VideoStill` without `moving` = `thumb`, or the strip's first frame `.media-strip.paused`); pointed
  at they play (or run the strip while a video is on screen); the preview column plays the one pointed at.
* Lyric Follow (owner: still jumps, struggles even when slides don't share words): `canonical()` sound-alike spellings (your/you're,
  know/no, son/sun, reign/rain, holy/wholly, one/won/1, hallelujah/alleluia…) count as 0.95 similar; ad-libs heard (`is_filler`:
  oh/yeah/whoa…) cost 0.1 to skip, fillers / stage directions in the lyrics (`is_skippable_lyric`: "(x2)", "Repeat"…) 0.05;
  `trigger_word` ignores trailing stage directions; `WordAgreement` = end within 1200 ms (was 700) and similarity ≥ 0.75; jumps only
  after `LOST_MS` 2.5 s in which the live context explained nothing (`explained_ms`). Tests: `ad_libs_and_sound_alike_words_still_follow`,
  `a_short_burst_of_another_slides_words_does_not_jump`.
* Replay a rehearsal: `FOLLOW_LOG=/path/log.jsonl cargo test -p production-suite replay_rehearsal -- --ignored --nocapture` (src-tauri
  lyric_follow.rs) prints each listen with what Follow did then and would do now.
* Disk: `target/` grows past 50 GB in long sessions ("No space left on device") — delete `target/debug/incremental`.

## Shared folder: slides made on another computer (v0.34.0)

* Owner's prospective client (Worship Tools Presenter users) makes announcements and sermon slides at home and opens them on
  the main computer. Built WITHOUT our own cloud: the church picks a folder Dropbox / iCloud Drive / OneDrive / Google Drive keeps
  in step (`Settings.shared_folder`, per computer). Mixed Mac + Windows.
* `suite_core::presenter::shared` (tested): `SharedPresentation {format, presentation, media (paths relative to the folder), theme,
  updated_ms, updated_by}` in `Presentations/<title> <xxxx>.pcshare.json`; media copied to `Media/<fnv8>-<name>`. `media_used` (slide
  media cues, slide elements, theme background), `package`, `merge(show, pkg, base, file, replace)` (media reused by absolute path,
  ids renumbered, theme added only if the show has none of that name, replace keeps id + library), `absolute` (folder's own
  separator), `file_name`, `fnv64` (stable fingerprint). `Presentation.shared: Option<SharedLink {file}>`. Engine:
  `Command::AddSharedPresentation {package, base, file, replace}` (refuses a newer `format`), `SetSharedLink`.
* src-tauri `shared_sync.rs`: commands `shared_status` (folder, items with `in_show`, computer name), `shared_set_folder` (creates
  sub-folders), `shared_publish` (share / write now; links), `shared_add` (merge + returns id; existing link reused), `shared_unlink`,
  `shared_open_folder`. Thread `shared-sync` every 2 s per linked presentation: `decide()` (tested) — file changed only → pull (not
  while that presentation is live, not within 4 s of a UI `replace_show`, see `note_command` in `engine_command`); ours changed
  only → push after 3 s still; both → keep ours, add theirs as "<title> (from <computer>)" unlinked, push ours. Base fingerprints
  live in app data `shared-sync.json` keyed "<show path>|<file>", NOT in the show (the UI's whole-show sends while typing would put old
  bookkeeping back). Stale-echo guard: the UI's pre-pull copy returning within 15 s is pulled over, never pushed. Writes are tmp +
  rename. Event `shared-sync {title, direction in|out|conflict|error, by, message}` → `shared/SharedSyncLog.tsx` (main window log).
  Test `round_trip_between_two_computers` (temp folders, Dropbox copy simulated).
* UI `presenter/Sidebar.tsx`: "☁ Shared" head in the Library (`SHARED_LIB` sentinel; new items go to Default while it's open):
  setup text + Choose shared folder…, list (who / when, ✓ in this show, + adds to the service, click adds to the library / opens),
  ↗ open folder, ⚙ change folder; ☁ on every library row = Share (asks for the folder first) / Stop keeping in step.
* Not shared: props, macros, lighting cues a slide triggers (ids differ per show) — slides' own text, styles, elements, media cues
  and theme travel.

## Must verify on real gear (tell the owner before relying on it)

- [x] COB Cannon Wash 4ch (= R G B A, Open Fixture Library) and Intimidator Spot LED 250 Advanced 13ch (QLC+ library)
- [ ] MDAC Curtain / Sidewall / Backlight channel maps (hand-made; Backlight assumed = Curtain layout)
- [ ] Owner's Lightkey shows P15/P16 COB Cannons overlapping at 1 and 5 — owner believes the fixtures are in 4ch mode
      (Dec 2026, not yet checked on the units); the demo uses 4ch
- [ ] SQ NRPN numbers + level law; Avantis mute/fader/scene messages; Avantis main fader (not implemented)
- [x] Real patch addresses (from the owner's Lightkey patch screenshot; `demo.rs`, test `real_patch_has_no_overlaps`)
- [ ] DMX network (v0.17.0, tested on Linux loopback + fake sockets only): unicast to 6454 when Lightkey/another app
      also has 6454 open with address reuse (macOS/Windows may hand the packet to only one of them); Art-Net discovery
      with a real node; sACN `multicast_if` on the chosen adapter over Wi-Fi vs wired; E1.31 sync on real nodes;
      Art-Net "Universe 1" numbering on the owner's node (port address 0 vs 1); Windows firewall prompt on first send
- [ ] Hand-over to Lightkey (v0.17.1): tested against a fake Lightkey on Linux only. Owner runs on Wi-Fi — multicast sACN on
      Wi-Fi drops packets, so a node may still switch sources while BOTH consoles light things; prefer wired or unicast.
      Fixtures that do something on DMX loss (sound-active / auto mode) need `keep_sending`
      Owner's setup (Dec 2026): Lightkey runs on the SAME MacBook (can send sACN or Art-Net), lighting over Wi-Fi.
      Auto hears Lightkey's sACN multicast and Art-Net broadcast; Art-Net unicast from Lightkey goes straight out
      and is never heard → use sACN / broadcast in Lightkey, or `quiet`. NO network node (Dec 2026): the lights hang off ONE Enttec Open DMX USB on that Mac,
      so sACN / Art-Net from either program reaches no fixture — only the program holding the USB stick lights the rig,
      and only one program can hold it. Hand-over logic is network-only and does not apply to the stick.
      Owner confirmed: sACN hand-over works and Lightkey drives the Visualizer fully; the stick is used by ONE app at a
      time (Visualizer-from-Lightkey is for programming, not alongside real DMX out) — no USB pass-through wanted.
- [ ] Open DMX timing on macOS (FTDI VCP driver) and Windows
- [ ] X32 / X Air processing scalings on a real desk (tested against `tools/fake_x32.py` and the
      community OSC protocol document only); X Air HPF/EQ address map assumed identical to X32
- [ ] Meters: `/meters/1` byte order / value count / X32 gain-reduction meaning (1.0 = no reduction assumed) on a real
      X32 and X Air (only tested against fake_x32.py).
- [ ] Desk model (v0.22.0, tested against fake_x32.py X32 + `--xair` only). Owner's test desks (Dec 2026): an X32 with NO stage
      box and an XR18. Check: X32 source numbers (pick USB L / Aux In / FX on a channel and see the desk follow), routing values
      (In 1-32 should read "Local"), FX type numbers + parameter labels (Hall / Delay / Chorus pages vs the desk screen), FX 1-4
      fed from buses 13-16, fxrtn pairs, DCA / mute-group bitmasks, `/bus/NN/mix/st`. XR18: `insrc` numbers incl. Aux 17/18,
      USB return switch, sends 07-10 = FX sends, whether X Air sends really have no on/off. SQ / Avantis: everything (no desk)
- [ ] Gate acts as a gate only when the desk's gate mode is GATE (mode isn't set by the app)
- [ ] Video backgrounds (mp4/mov) via the asset protocol on macOS WKWebView and Windows WebView2 —
      Linux WebKitGTK can't stream video from the asset protocol (media error 4), so untested here.
      Images and audio-file playback paths are the same mechanism.
- [ ] Media paths are absolute: a show file moved to another computer needs the media at the same paths
- [ ] Video inputs (getUserMedia): macOS needs BOTH NSCameraUsageDescription (src-tauri/Info.plist) AND the
      `com.apple.security.device.camera` entitlement (src-tauri/Entitlements.plist) because the app is built with
      the hardened runtime — without the entitlement macOS denies silently and the app never appears in
      Privacy › Camera (owner hit this in v0.6.0). Windows: `on_permission_request` in lib.rs allows camera.
      Some capture drivers allow only one app/window at a time.
- [ ] Props / video inputs aren't drawn on Visualizer screens yet (text + background + countdown are)
- [ ] SketchUp model import (v0.30.0, tested with generated box STLs only): inches + Z-up defaults and the shown size in
      metres against a REAL SketchUp export (owner: send one whole-venue STL + one split into pieces, and the model's units);
      splitting a big venue (time, > 150 pieces merged into "Small details"), edges on dense meshes (skipped > 250k triangles),
      dollhouse with inconsistent winding, Replace file matching after real edits in SketchUp; Save As to another folder does
      NOT copy the "… models" folder (relink looks next to the show)
- [ ] AI media search with a real API key (only the offline ranking ran in tests); video analysis seeks frames
      through the asset protocol — check speed on a big bin on macOS/Windows
- [ ] Slide elements (text boxes, pictures, live feeds) aren't drawn on Visualizer screens (slide text formatting is)
- [ ] MIDI controllers on macOS (CoreMIDI) / Windows (WinMM) — only compiled + unit-tested on Linux (ALSA);
      Windows allows one app per MIDI input, so close other software (Lightkey, DAW) using the controller
- [ ] Lyric Follow end to end (mic → Whisper → advance): this cloud can't download models (huggingface.co
      blocked) and has no microphone — only compiled and unit-tested. Tune gate / confidence / words early
      with a real vocal channel at rehearsal; check latency on the Windows PCs
- [ ] Planning Center: field names (`arrangement.lyrics/sequence`, `song.ccli_number/author/copyright`,
      `item.item_type/key_name`) from the public API docs — this cloud can't reach api.planningcenteronline.com;
      test with the church's real account
- [ ] Position effects on the real Intimidator Spots: profile pan/tilt ranges (540/270 assumed when missing), direction of
      pan vs stage left/right (Fan / Cross use stage x), speed limits of the motors at ×4/×8
- [ ] Planning Center `arrangement.bpm` field name (assumed from the API docs) feeding the song BPM
- [ ] MIDI clock in from MultiTracks Playback / Loop Prime / a drum machine (only simulated ticks in tests; USB MIDI jitter)
- [ ] Adding songs (v0.24.0): ProPresenter 6 `.pro6` import was written from the format's description only (no real file); ChordPro /
      OpenLyrics only from hand-made samples. Downloads watcher on macOS (FSEvents) / Windows: browsers' temporary names
      (.crdownload / .download) and the move into "Imported"; opening URLs / the report with `open` / `explorer` on Windows.
      SongSelect .txt is checked against three of the owner's real downloads (newer footer layout).
- [ ] SongSelect window (v0.25.0/v0.26.1): which way SongSelect really downloads (the page script covers blob / download links /
      window.open / text shown in the window — tested only on a fake page); signing in to CCLI inside WKWebView / WebView2, downloads reaching `on_download` on macOS
      (needs macOS 11.3+) and Windows, the lyrics download's file name, chord-chart PDFs opening. Not testable in the cloud.
- [ ] Word-by-word Lyric Follow (v0.25.0): whisper token timestamps (`set_token_timestamps`) on the owner's Mac; 0.4 s passes on the
      Windows PCs (CPU only — check `latency_ms` stays under ~0.4 s with the tiny/base model); look-ahead feel with a real singer
      (turn "Follow word by word" off if it changes early on held notes). Jumps (v0.26.0): how quickly a jump is recognised with a
      real band (≈ 4 words + 2 listens) and that look-alike sections (Chorus vs Chorus 2 with small changes) don't jump wrongly.
- [ ] Media (v0.27.0): the bin opens with a video on screen on the Mac; video sound (`volume` > 0) autoplays unmuted in WKWebView
      (else it plays silently); transitions/fades look smooth on the outputs; Visualizer effects need WebKit 18 (macOS 15)
- [ ] Lighting v0.32.0 (Chromium + unit tests only): per-channel sliders on the real Intimidator Spots (shutter/strobe ranges differ per
      fixture — sliders send raw DMX, no named ranges yet); hand-built fixtures on real gear; cue-list drag in WKWebView / WebView2
- [ ] Shared folder (v0.34.0, temp-folder tests + Chromium only): real Dropbox / iCloud / OneDrive / Google Drive between a Mac and a
      Windows PC — files the cloud app hasn't downloaded yet (iCloud "optimise storage" placeholders, OneDrive Files On-Demand) read as
      missing until fetched; rename-over-existing on Windows in a synced folder; cloud "conflicted copy" files are ignored (not .pcshare.json)
- [ ] Gobos (v0.33.0): projection look / speed on the Mac (one shadow-casting spotlight per gobo fixture; fine in Chromium/SwiftShader)
- [ ] Lyric Follow v0.31.0 (unit tests only): does it still change early / double-change / hunt with one singer + guitar on the
      owner's M5? Ask for a rehearsal recording (zip of the "Rehearsal …" folder) and replay its log.jsonl
- [ ] Stage layouts (v0.29.0): text sizes / shrink-to-fit on the real stage monitor; Lyric Follow tuning with a real band (does it
      still change early? check the Advance timing slider — 0–1 word is now recommended)
- [ ] SongSelect file variants (lyrics .txt checked against the documented layout; chord-sheet .txt not handled)
- [ ] MultiTracks Playback / Loop Prime MIDI out → triggers (only simulated MIDI in tests)
- [ ] Match background fade on a background change looks smooth on real fixtures (1.5 s default) and the role guesses fit the
      owner's group names. Owner (Dec 2026): no house lights yet; front wash is its own group ("Front Wash" → guessed
      front_wash, stays out). The Intimidator Spots sit in "Movers" (role effects → they follow)
- [x] Patch import against a REAL Lightkey export (owner's Demo_Project.tsv, v0.21.1). Still to check: a patch with the
      owner's real fixtures (COB / MDAC / Intimidator names as Lightkey writes them) and the plan's Y direction
- [ ] "Match background" reads pixels through the asset protocol (needs its CORS header = app origin; works in
      Chromium tests) — confirm on macOS/Windows that a video background drives the lights

## Roadmap (suggested order)

1. **First real build on Mac + Windows** — *Compiles on Linux, macOS (universal) and Windows; CI installers
   published as Release v0.1.0. Waiting on the owner's hands-on check (FIRST-RUN.md §3) on real hardware.*
   Done: whole workspace compiles with zero warnings, `Cargo.lock` + `package-lock.json` committed,
   Rust↔TS contract test added, app launched and clicked through on Linux (all four modules, slide →
   cue → Visualizer, offline scene builder, mixer connect failure). Fixed: faders rendered flat,
   mixer connect / audio scan froze the window. Remaining: owner reports results from macOS and
   Windows (macOS-only / Windows-only code paths are not compiled on Linux: CoreAudio/WASAPI in cpal,
   serial port enumeration, window placement on second displays).
   *v0.2.0:* ProPresenter-style Presenter (library + service playlist, slide editor, group colours,
   live/next), Lightkey-style Lighting (stage plan with live colours, inspector, cue tiles), Audio
   console with X32/X Air HPF, 4-band EQ, gate and compressor incl. desk read-back.
   *v0.3.0:* Presenter: whole service in one view, themes (font/size/colour/position/background
   colour/image/video/dim), media bin + media layer, audio layer (main window, fades), countdown timers
   (audience + stage), layered clears (F1 all, F2 slide, F3 media, F5 audio), Reflow editor. Visualizer:
   scenery (walls/drapes/risers) with real spotlights per fixture, puck fixture kind, "Shown as" per
   profile; Lighting plan draws scenery.
2. **Fixture library** — *v0.4.0:* 2,279 fixtures / 6,921 modes bundled (OFL + QLC+), Lightkey-style
   patch grid (universes, drag to add/move, overlap warnings, fixture details, groups), real COR patch.
   *v0.21.0:* patch import (CSV/TSV, Lightkey first) with auto-matching + basic profile editor.
   Still to do: colour-wheel slots in the profile editor, pixel/matrix modes.
3. **Lighting engine** — *v0.7.0:* group editor (create/rename/aliases/add-remove selection), delete fixtures in
   Patch (button + Delete key), drag lights on the 2D plan (moves them in the Visualizer too), Plan/3D toggle
   (`lighting/Stage3D.tsx` reuses `shared/stage3d/scene.ts`), "match background" (`shared/bgmatch.ts`:
   samples the on-screen background ~10 Hz into a 48×27 canvas → `merge_programmer`; intercepted in the
   scene builder before the engine, so it works offline; movers follow the brightest area).
   *v0.9.0:* three modes (`LightingApp` Mode, remembered in localStorage): ⚙ Setup (Stage layout = plan/3D
   with moving + `SetupInspector`, Patch, Positions, Outputs, MIDI), ✎ Program (lights locked: `StagePlan
   locked`, `StageScene.setLocked`), ▶ Show (`lighting/ShowPage.tsx`: `Show.show_page` items in order,
   drag to arrange, rename/colour, MIDI learn). Effects engine (`lighting/effects.rs`: rainbow/chase/pulse/
   two-colour/strobe over a group, pure function of time, applied in `Engine::frame`), group masters,
   `TriggerShowItem` (buttons + faders share one path with MIDI), MIDI (`midi.rs` parser; `src-tauri/
   midi_link.rs` midir thread → `Command::MidiInput`; `ShowItem.midi` mapping in the engine; CC buttons fire
   on the upward crossing). Match-background "thinking wheel" (`shared/MatchWheel.tsx`).
   *v0.18–0.19:* master tempo + tap; effects engine (layers, waveforms, spread/blocks/wings, presets, fades, sizes, cue effects,
   scene-builder phrases). Still to do: HTP/LTP, 16-bit-aware pan/tilt fades, cue list follow/wait times, multiple playbacks.
4. **Presenter** — *v0.6.0:* ProPresenter layout (toolbar, Service with headers, media folders + bin,
   Live/layers, right tabs Audio/Props/Timers/Macros/Slide), groups + arrangements (saved versions; Reflow
   repeats become arrangement entries), props layer, macros (`SlideTrigger` lists, depth-limited), drag
   media/props/macros onto slides, video inputs (`shared/inputs.ts`, getUserMedia by device name) in
   Presenter and on Visualizer screens. *v0.8.0:* thumbnails/Next show only the slide's own media cue
   (checkerboard otherwise, `SlideRender transparent`); Reflow is split with live slide previews (debounced
   `parse_lyrics`); per-slide `Slide.style` (`TextStyle`, None = theme) and `Slide.elements` (`SlideElement`:
   text / shape / media incl. live inputs, x,y,w,h 0..1) edited in `presenter/SlideDesigner.tsx` (Edit › 🎨);
   AI media search (`presenter/mediaAnalysis.ts` measures colours/brightness/motion into `MediaItem.analysis`,
   `ai_rank_media` asks Claude with structured output, offline keyword ranking fallback; "Use for song" sets
   the first slide's media cue). *v0.12.0:* left column = Library (top; several libraries: `Presentation.library`,
   "" = by kind → Songs/Scripture/Default, `Show.libraries` for custom ones, drag onto a library to file),
   Services (`Settings.recent_shows`, `recent_shows`/`forget_recent_show`; clicking one saves the open show first
   if it has a file, else confirms, then `open_show`), Service (running order), Media folders. Both side columns
   are `presenter/layout.tsx` PaneColumns: width handles, drag bars between sections, ▾ fold, toolbar ◧/◨ hide;
   remembered in localStorage `presenter.layout.v3`. Still to do: scripture library, media transport (play/pause/scrub),
   stage display layouts, native NDI (now via NDI Tools "NDI Webcam"), CCLI report.
   Older notes: themes/backgrounds (images + video loops), media playback, scripture library
   (public-domain KJV/WEB bundled; others need licences), arrangements (V1 C V2 C B C), stage display
   layouts, NDI output, CCLI usage report export. SongSelect import needs a CCLI agreement.
5. **Audio**: *v0.16.0:* LED signal meters per strip (peak hold, clip, signal), gate/comp gain-reduction LEDs, pre-amp
   section (gain, 48V with confirm, Ø, trim, HPF) on X32/X Air. *v0.22.0:* desk model + capabilities, input source (gain follows
   it), sends on faders, DCAs + mute groups, FX rack. Still to do: playback engine (cpal) for walk-in music / tracks / click;
   main/bus meters; A&H MIDI feedback parsing; matrices; FX 5-8 inserts on X32; scene name lists.
6. **Visualizer** — *v0.5.0:* screens showing the live audience output (`visualizer/screen.ts` paints a
   canvas texture; mirrors presenter/render.tsx), haze + ambient (saved in `Show.visualizer`), stage items
   (deck, truss, people, drums, keys, guitarist, mic, speaker, wedge; built at a nominal size and scaled
   to `Scenery.size`). *v0.7.0:* the 3D stage lives in `shared/stage3d/` (used by Visualizer and Lighting);
   multi-select (Shift/⌘/Ctrl-click) moves/rotates through a pivot and a multi-edit inspector (mixed fields,
   spread evenly); model import (`SceneryKind::Model`: .stl/.obj/.dae/.glb/.gltf via three loaders, units +
   Z-up, sits on the floor; `size` = scale). *v0.9.0:* screen size box (`visualizer/screenSize.ts`: 90" diagonal
   + aspect, 7'x13', 7'6" x 13', 2.1m x 3.7m; bigger number = width). Still to do: gobo projection, snap fixtures to truss.
7. **Remote**: phone/tablet remote over WebSocket speaking the same `Command`/`Event` JSON.
8. **Safety**: autosave + crash recovery of the show file, API key in OS keychain, undo.
