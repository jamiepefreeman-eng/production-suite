//! Lyric Follow runtime.
//!
//! ```text
//!  [capture thread]  audio device, one channel -> 16 kHz -> ring buffer
//!  [follow thread]   every ~0.4 s (or as fast as the computer transcribes): last 6 s -> voice gate
//!                    -> Whisper (with word end times, hinted with the words already sung)
//!                    -> WordAgreement (a word counts once two listens agree) -> LyricFollower.hear_timed()
//!                                               -> Assist: highlight Next
//!                                                  Auto:   engine GoSlide(next)
//!  [follow-tick]     every 50 ms: LyricFollower.tick() moves on word by word at the singer's pace
//!                    between transcriptions (at most one word past what was heard)
//!  [events thread]   SlideLive -> LyricFollower.set_slides(prev, live, next)
//! ```
//! Going through the engine means a slide advanced by Lyric Follow fires its
//! lighting and mixer triggers exactly like a manual change.

use crate::state::AppState;
use crate::transcribe;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use suite_core::engine::Command;
use suite_core::presenter::follow::{normalize_word, FollowMode, FollowUpdate, HeardWord, LyricFollower, SlideRef, SongSlide, SyncKind, WordAgreement};
use tauri::{AppHandle, Emitter, Manager, State};

pub const SAMPLE_RATE: u32 = 16_000;
const WINDOW_SECS: usize = 6;
const GATE_SECS: f32 = 1.2;
/// How often to transcribe (a slower computer just takes longer per pass). Was 0.9 s, which handed the
/// follower 2-3 words at a time.
const STEP: Duration = Duration::from_millis(400);
/// Between transcriptions, how often the follower moves on word by word.
const TICK: Duration = Duration::from_millis(50);
/// The voice gate for word-by-word ticks looks at this much recent audio.
const TICK_GATE_SECS: f32 = 0.35;
const PENDING_TIMEOUT_MS: u64 = 2500;
/// A rehearsal recording keeps at most this much audio (16 kHz mono 16-bit ≈ 1.9 MB a minute).
const RECORD_MAX_SECS: usize = 40 * 60;

fn now_ms() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Which input to listen to. Saved per computer (not in the show file).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FollowInput {
    pub device: String,
    /// 0-based channel of the device (pick the lead vocal on a mixer's USB feed).
    pub channel: u16,
    pub model: PathBuf,
    /// Voice gate: below this level (dBFS) nothing is transcribed. Stops the
    /// speech engine imagining lyrics during instrumentals.
    pub gate_db: f32,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct FollowStatus {
    pub running: bool,
    pub mode: Option<FollowMode>,
    pub input: Option<FollowInput>,
    pub error: Option<String>,
    pub level_db: f32,
    pub voice: bool,
    pub heard: String,
    pub confidence: f32,
    pub live: Option<(u32, u32)>,
    pub next: Option<(u32, u32)>,
    pub sung_word: Option<usize>,
    pub trigger_word: Option<usize>,
    pub in_previous: bool,
    /// Assist mode: the follower would advance now.
    pub ready: bool,
    pub blocked: Option<String>,
    pub reason: Option<String>,
    pub latency_ms: u64,
    /// The singer went somewhere else in the song: this slide (Assist: Enter takes it).
    pub jump: Option<(u32, u32)>,
    /// A rehearsal recording (audio + what was heard and decided) is running.
    pub recording: bool,
}

#[derive(Default)]
pub struct FollowRuntime {
    follower: Option<LyricFollower>,
    /// Slide Lyric Follow / "Take" asked for, its place in the play order, and when.
    pending_auto: Option<((u32, u32), usize, u64)>,
    /// A slide Lyric Follow jumped to (singer went back to the bridge…), and when.
    pending_jump: Option<((u32, u32), u64)>,
    /// Where the jump would land (word), for Assist's "Take".
    jump_word: usize,
    /// Where the live slide is in `Show::play_order` (a repeated chorus appears more than once).
    pos: Option<usize>,
    stop: Option<Arc<AtomicBool>>,
    input: Option<FollowInput>,
    status: FollowStatus,
    /// The running capture's ring (the recorder copies the audio from it).
    ring: Option<Arc<Mutex<Ring>>>,
    /// Rehearsal recording: when it started (follower clock) and the event log (JSON lines).
    rec: Option<(u64, Vec<serde_json::Value>)>,
}

impl FollowRuntime {
    /// Add one line to the rehearsal log (`t` = ms since the recording started).
    fn log(&mut self, mut v: serde_json::Value) {
        if let Some((t0, lines)) = self.rec.as_mut() {
            v["t"] = serde_json::json!(now_ms().saturating_sub(*t0));
            lines.push(v);
        }
    }
    fn rec_ms(&self, at: u64) -> i64 {
        self.rec.as_ref().map_or(at as i64, |(t0, _)| at as i64 - *t0 as i64)
    }
}

struct Ring {
    buf: VecDeque<f32>,
    cap: usize,
    /// Rehearsal recording: every sample since it started (16-bit).
    rec: Option<Vec<i16>>,
}

impl Ring {
    fn push(&mut self, s: &[f32]) {
        if let Some(r) = self.rec.as_mut() {
            if r.len() < SAMPLE_RATE as usize * RECORD_MAX_SECS {
                r.extend(s.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16));
            }
        }
        self.buf.extend(s);
        let extra = self.buf.len().saturating_sub(self.cap);
        self.buf.drain(..extra);
    }
    fn last(&self, n: usize) -> Vec<f32> {
        self.buf.iter().skip(self.buf.len().saturating_sub(n)).copied().collect()
    }
}

fn emit(app: &AppHandle, rt: &FollowRuntime) {
    let _ = app.emit("follow-status", &rt.status);
}

// ───────────────────────────────────────────── slide changes (events thread)

/// Called for every SlideLive event.
pub fn on_slide_live(state: &AppState, app: &AppHandle, presentation: u32, slide: u32) {
    let show = state.show();
    let mut rt = state.follow.lock().unwrap();
    let order = show.play_order();
    let pending = rt.pending_auto.take();
    let auto_pos = match pending {
        Some((t, pos, _)) if t == (presentation, slide) => Some(pos),
        _ => None,
    };
    let jumped = match rt.pending_jump.take() {
        Some((t, since)) => t == (presentation, slide) && now_ms() < since + PENDING_TIMEOUT_MS,
        None => false,
    };
    let auto = auto_pos.is_some() || jumped;
    let kind = if auto { SyncKind::Auto } else { SyncKind::Manual };
    // Place in the play order: the one we advanced to, else the next occurrence after where we were.
    let pos = auto_pos.or_else(|| suite_core::show::Show::locate(&order, (presentation, slide), rt.pos));
    let was = rt.pos;
    rt.pos = pos;
    let at = |i: Option<usize>| i.and_then(|i| order.get(i).copied());
    let slide_ref = |ps: Option<(u32, u32)>| ps.and_then(|(p, s)| show.slide_text(p, s).map(|t| SlideRef { presentation: p, slide: s, text: t }));
    let settings = show.lyric_follow.clone();
    let live_text = show.slide_text(presentation, slide).unwrap_or("");
    let prev = slide_ref(at(pos.and_then(|i| i.checked_sub(1))));
    let next = slide_ref(at(pos.map(|i| i + 1)));
    let song = song_slides(&show, presentation, slide);
    let f = rt.follower.get_or_insert_with(|| LyricFollower::new(settings.clone()));
    f.set_settings(settings);
    f.set_song(song);
    // Only keep listening through the old slide's tail if we really came from it.
    let came_from_prev = auto && f.live().is_some() && pos.is_some() && was.map(|w| w + 1) == pos;
    f.set_slides(
        if came_from_prev { prev.clone() } else { None },
        SlideRef { presentation, slide, text: live_text },
        next.clone(),
        now_ms(),
        if came_from_prev || jumped { kind } else { SyncKind::Manual },
    );
    let (live, nxt, trig) = (f.live(), f.next(), f.trigger_word());
    if rt.rec.is_some() {
        let used_prev = if came_from_prev { prev.as_ref().map(|p| p.text.to_string()) } else { None };
        let line = serde_json::json!({
            "kind": "slide", "presentation": presentation, "slide": slide,
            "sync": if came_from_prev || jumped { if kind == SyncKind::Auto { "auto" } else { "manual" } } else { "manual" },
            "jumped": jumped, "prev": used_prev, "live": live_text,
            "next": next.as_ref().map(|n| n.text.to_string()), "next_id": nxt,
        });
        rt.log(line);
    }
    rt.status.live = live;
    rt.status.next = nxt;
    rt.status.trigger_word = trig;
    rt.status.sung_word = None;
    rt.status.ready = false;
    rt.status.reason = None;
    rt.status.jump = None;
    rt.status.blocked = if kind == SyncKind::Manual && rt.status.running && settings_mode(&show) == FollowMode::Auto {
        Some("paused after a manual slide change".into())
    } else {
        None
    };
    emit(app, &rt);
}

/// Every slide of the live song the singer could jump to: in running order starting after the live
/// slide (so with two identical choruses the one ahead wins), then any slide the arrangement leaves out.
fn song_slides(show: &suite_core::show::Show, presentation: u32, live: u32) -> Vec<SongSlide> {
    let Some(p) = show.presentation(presentation) else { return vec![] };
    let seq = show.sequence_of(presentation);
    let start = seq.iter().position(|&s| s == live).map(|i| i + 1).unwrap_or(0);
    let mut ids: Vec<u32> = vec![];
    for &s in seq[start..].iter().chain(seq[..start].iter()).chain(p.slides.iter().map(|s| &s.id)) {
        if s != live && !ids.contains(&s) {
            ids.push(s);
        }
    }
    ids.into_iter()
        .filter_map(|id| p.slide(id))
        .map(|s| SongSlide { presentation, slide: s.id, label: s.label.clone(), text: s.text.clone() })
        .collect()
}

pub fn on_slide_cleared(state: &AppState, app: &AppHandle) {
    let mut rt = state.follow.lock().unwrap();
    if let Some(f) = rt.follower.as_mut() {
        f.clear();
    }
    rt.status.live = None;
    rt.status.next = None;
    rt.status.ready = false;
    rt.pos = None;
    emit(app, &rt);
}

/// Settings may have changed (words early, mode…): apply them right away.
pub fn on_show_changed(state: &AppState, app: &AppHandle) {
    let show = state.show();
    {
        let mut rt = state.follow.lock().unwrap();
        rt.status.mode = Some(show.lyric_follow.mode);
        if let Some(f) = rt.follower.as_mut() {
            f.set_settings(show.lyric_follow.clone());
            let t = f.trigger_word();
            rt.status.trigger_word = t;
        }
        emit(app, &rt);
    }
    // Switching the mode to Off stops listening.
    if show.lyric_follow.mode == FollowMode::Off && state.follow.lock().unwrap().stop.is_some() {
        stop(state, app);
    }
}

fn settings_mode(show: &suite_core::show::Show) -> FollowMode {
    show.lyric_follow.mode
}

// ───────────────────────────────────────────── audio capture

#[cfg(feature = "audio")]
fn spawn_capture(input: &FollowInput, ring: Arc<Mutex<Ring>>, stop: Arc<AtomicBool>, state: Arc<AppState>) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use suite_core::audio::Resampler;

    fn find(name: &str) -> Option<cpal::Device> {
        cpal::available_hosts().into_iter().filter_map(|h| cpal::host_from_id(h).ok()).find_map(|host| {
            host.input_devices().ok()?.find(|d| d.name().map(|n| n == name).unwrap_or(false))
        })
    }

    fn build<T>(
        device: &cpal::Device,
        cfg: &cpal::StreamConfig,
        channel: usize,
        ring: Arc<Mutex<Ring>>,
        state: Arc<AppState>,
    ) -> Result<cpal::Stream, cpal::BuildStreamError>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = cfg.channels as usize;
        let mut rs = Resampler::new(cfg.sample_rate.0, SAMPLE_RATE);
        let mut mono: Vec<f32> = Vec::with_capacity(4096);
        let mut out: Vec<f32> = Vec::with_capacity(2048);
        device.build_input_stream(
            cfg,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                mono.clear();
                out.clear();
                mono.extend(data.chunks(channels).map(|f| f[channel.min(f.len() - 1)].to_sample::<f32>()));
                rs.process(&mono, &mut out);
                if let Ok(mut r) = ring.lock() {
                    r.push(&out);
                }
            },
            move |e| {
                if let Ok(mut rt) = state.follow.lock() {
                    rt.status.error = Some(format!("Audio input error: {e}"));
                }
            },
            None,
        )
    }

    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let input = input.clone();
    std::thread::Builder::new()
        .name("follow-capture".into())
        .spawn(move || {
            let run = || -> Result<cpal::Stream, String> {
                let device = find(&input.device).ok_or_else(|| format!("Audio input '{}' not found", input.device))?;
                let sc = device.default_input_config().map_err(|e| e.to_string())?;
                let cfg: cpal::StreamConfig = sc.config();
                let ch = input.channel as usize;
                if ch >= cfg.channels as usize {
                    return Err(format!("'{}' only has {} input channel(s)", input.device, cfg.channels));
                }
                let stream = match sc.sample_format() {
                    SampleFormat::F32 => build::<f32>(&device, &cfg, ch, ring, state),
                    SampleFormat::I16 => build::<i16>(&device, &cfg, ch, ring, state),
                    SampleFormat::U16 => build::<u16>(&device, &cfg, ch, ring, state),
                    SampleFormat::I32 => build::<i32>(&device, &cfg, ch, ring, state),
                    f => return Err(format!("Unsupported sample format {f:?}")),
                }
                .map_err(|e| e.to_string())?;
                stream.play().map_err(|e| e.to_string())?;
                Ok(stream)
            };
            match run() {
                Ok(stream) => {
                    let _ = tx.send(Ok(()));
                    // The stream must live on this thread (it isn't Send on every OS).
                    while !stop.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    drop(stream);
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "Audio input didn't start".to_string())?
}

#[cfg(not(feature = "audio"))]
fn spawn_capture(_: &FollowInput, _: Arc<Mutex<Ring>>, _: Arc<AtomicBool>, _: Arc<AppState>) -> Result<(), String> {
    Err("This build doesn't include audio input".into())
}

// ───────────────────────────────────────────── listen + decide

fn spawn_follow(state: Arc<AppState>, app: AppHandle, model: PathBuf, ring: Arc<Mutex<Ring>>, stop: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("follow".into())
        .spawn(move || {
            let mut tx = match transcribe::load(&model) {
                Ok(t) => t,
                Err(e) => {
                    let mut rt = state.follow.lock().unwrap();
                    rt.status.error = Some(e);
                    rt.status.running = false;
                    stop.store(true, Ordering::SeqCst);
                    emit(&app, &rt);
                    return;
                }
            };
            spawn_ticker(state.clone(), app.clone(), ring.clone(), stop.clone());
            let mut agree = WordAgreement::default();
            while !stop.load(Ordering::SeqCst) {
                let started = Instant::now();
                let (samples, gate_samples, captured_ms) = {
                    let r = ring.lock().unwrap();
                    (r.last(SAMPLE_RATE as usize * WINDOW_SECS), r.last((SAMPLE_RATE as f32 * GATE_SECS) as usize), now_ms())
                };
                let level = suite_core::audio::rms_dbfs(&gate_samples);
                let (gate, prompt) = {
                    let mut rt = state.follow.lock().unwrap();
                    rt.status.level_db = level;
                    let gate = rt.input.as_ref().map(|i| i.gate_db).unwrap_or(-45.0);
                    let prompt = rt
                        .follower
                        .as_ref()
                        .filter(|f| f.settings().bias_prompt && f.live().is_some())
                        .map(|f| f.prompt_text(40));
                    (gate, prompt)
                };
                let voice = level >= gate && samples.len() >= SAMPLE_RATE as usize;
                if !voice {
                    agree.reset();
                }
                if voice {
                    match tx.transcribe(&samples, prompt.as_deref()) {
                        Ok(t) => {
                            // Word end times on the follower's clock: the chunk ended when it was captured.
                            let chunk_start = captured_ms.saturating_sub(samples.len() as u64 * 1000 / SAMPLE_RATE as u64);
                            let all: Vec<HeardWord> = t
                                .words
                                .iter()
                                .map(|(w, end)| HeardWord { word: normalize_word(w), end_ms: chunk_start + *end as u64 })
                                .filter(|w| !w.word.is_empty())
                                .collect();
                            // Only words two listens in a row agree on: the newest word of a listen is often a guess.
                            let words = agree.confirm(&all);
                            let heard = Heard { text: &t.text, all: &all, prompt: prompt.as_deref(), level_db: level };
                            handle_words(&state, &heard, &words, started.elapsed().as_millis() as u64)
                        }
                        Err(e) => state.follow.lock().unwrap().status.error = Some(e),
                    }
                }
                {
                    let mut rt = state.follow.lock().unwrap();
                    rt.status.voice = voice;
                    emit(&app, &rt);
                }
                if let Some(rest) = STEP.checked_sub(started.elapsed()) {
                    std::thread::sleep(rest);
                }
            }
        })
        .expect("spawn follow thread");
}

/// Every `TICK`: let the follower move on word by word between transcriptions.
fn spawn_ticker(state: Arc<AppState>, app: AppHandle, ring: Arc<Mutex<Ring>>, stop: Arc<AtomicBool>) {
    let _ = std::thread::Builder::new().name("follow-tick".into()).spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(TICK);
            let level = suite_core::audio::rms_dbfs(&ring.lock().unwrap().last((SAMPLE_RATE as f32 * TICK_GATE_SECS) as usize));
            let now = now_ms();
            let changed;
            let go;
            {
                let mut rt = state.follow.lock().unwrap();
                let gate = rt.input.as_ref().map(|i| i.gate_db).unwrap_or(-45.0);
                let Some(f) = rt.follower.as_mut() else { continue };
                let up = f.tick(now, level >= gate);
                let before = (rt.status.sung_word, rt.status.ready, rt.status.in_previous);
                go = apply_update(&state, &mut rt, up, now);
                if let Some(g) = go {
                    rt.log(serde_json::json!({ "kind": "tick_advance", "went": g }));
                }
                changed = before != (rt.status.sung_word, rt.status.ready, rt.status.in_previous);
                if changed {
                    emit(&app, &rt);
                }
            }
            if let Some((presentation, slide)) = go {
                state.dispatch(Command::GoSlide { presentation, slide });
            }
        }
    });
}

/// Show what the follower decided and, in Auto, pick the slide to go to (dispatched by the caller,
/// outside the follow lock — the events thread needs it).
fn apply_update(state: &AppState, rt: &mut FollowRuntime, up: FollowUpdate, now: u64) -> Option<(u32, u32)> {
    if let Some((_, _, since)) = rt.pending_auto {
        if now > since + PENDING_TIMEOUT_MS {
            rt.pending_auto = None;
        }
    }
    if let Some((_, since)) = rt.pending_jump {
        if now > since + PENDING_TIMEOUT_MS {
            rt.pending_jump = None;
        }
    }
    rt.status.confidence = up.confidence;
    rt.status.sung_word = up.sung_word;
    rt.status.trigger_word = up.trigger_word;
    rt.status.in_previous = up.in_previous;
    rt.status.ready = up.advance.as_ref().is_some_and(|a| a.allowed);
    rt.status.blocked = up.advance.as_ref().and_then(|a| a.blocked.clone());
    rt.status.reason = up.advance.as_ref().map(|a| a.reason.clone());
    rt.status.jump = up.jump.as_ref().map(|j| (j.presentation, j.slide));
    if let Some(j) = up.jump {
        rt.status.reason = Some(format!("jump: {}", j.reason));
        rt.status.blocked = j.blocked.clone();
        rt.status.ready = j.allowed;
        rt.jump_word = j.word;
        if !j.allowed || rt.pending_auto.is_some() || rt.pending_jump.is_some() {
            return None;
        }
        if state.engine.lock().unwrap().show.lyric_follow.mode != FollowMode::Auto {
            return None;
        }
        return take_jump(rt, (j.presentation, j.slide), j.word, now);
    }
    // `auto` is false on a blank slide until the next slide's words are heard (Assist shows Next as ready).
    let a = up.advance.filter(|a| a.allowed && a.auto)?;
    if rt.pending_auto.is_some() {
        return None;
    }
    // Only now read the mode (brief engine lock, and only when there's something to do).
    if state.engine.lock().unwrap().show.lyric_follow.mode != FollowMode::Auto {
        return None;
    }
    let next_pos = rt.pos.map(|p| p + 1).unwrap_or(0);
    rt.pending_auto = Some(((a.presentation, a.slide), next_pos, now));
    Some((a.presentation, a.slide))
}

/// Go to the slide the singer jumped to, picking up at `word` (dispatched by the caller).
fn take_jump(rt: &mut FollowRuntime, target: (u32, u32), word: usize, now: u64) -> Option<(u32, u32)> {
    if let Some(f) = rt.follower.as_mut() {
        f.land_at(target, word);
    }
    rt.pending_jump = Some((target, now));
    Some(target)
}

/// One listen, for the status line and the rehearsal log.
struct Heard<'a> {
    text: &'a str,
    all: &'a [HeardWord],
    prompt: Option<&'a str>,
    level_db: f32,
}

fn handle_words(state: &AppState, heard: &Heard, words: &[HeardWord], latency_ms: u64) {
    let now = now_ms();
    let go = {
        let mut rt = state.follow.lock().unwrap();
        rt.status.heard = heard.text.trim().to_string();
        rt.status.latency_ms = latency_ms;
        rt.status.error = None;
        let Some(f) = rt.follower.as_mut() else { return };
        let up = f.hear_timed(words, now);
        let logged = rt.rec.is_some().then(|| up.clone());
        let go = apply_update(state, &mut rt, up, now);
        if let Some(up) = logged {
            let w = |ws: &[HeardWord]| ws.iter().map(|x| serde_json::json!([x.word, rt.rec_ms(x.end_ms)])).collect::<Vec<_>>();
            let line = serde_json::json!({
                "kind": "heard", "text": heard.text.trim(), "words": w(heard.all), "confirmed": w(words),
                "prompt": heard.prompt, "latency_ms": latency_ms, "level_db": heard.level_db,
                "sung_word": up.sung_word, "confidence": up.confidence, "matched": up.matched,
                "advance": up.advance, "jump": up.jump, "went": go,
            });
            rt.log(line);
        }
        go
    };
    if let Some((presentation, slide)) = go {
        state.dispatch(Command::GoSlide { presentation, slide });
    }
}

fn stop(state: &AppState, app: &AppHandle) {
    if state.follow.lock().unwrap().rec.is_some() {
        let _ = finish_recording(state, app);
    }
    let mut rt = state.follow.lock().unwrap();
    if let Some(s) = rt.stop.take() {
        s.store(true, Ordering::SeqCst);
    }
    rt.status.running = false;
    rt.status.voice = false;
    rt.status.ready = false;
    emit(app, &rt);
}

// ───────────────────────────────────────────── commands

/// Async + blocking pool: opening the audio input waits for the device (up to 5 s), and a sync
/// command would freeze the window meanwhile (CLAUDE.md rule 7).
#[tauri::command]
pub async fn follow_start(app: AppHandle, state: State<'_, Arc<AppState>>, input: FollowInput) -> Result<FollowStatus, String> {
    let st: Arc<AppState> = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || start_blocking(st, app, input)).await.map_err(|e| e.to_string())?
}

fn start_blocking(st: Arc<AppState>, app: AppHandle, input: FollowInput) -> Result<FollowStatus, String> {
    stop(&st, &app);
    if !input.model.exists() {
        return Err("Download a speech model first".into());
    }
    let ring = Arc::new(Mutex::new(Ring { buf: VecDeque::new(), cap: SAMPLE_RATE as usize * (WINDOW_SECS + 1), rec: None }));
    let flag = Arc::new(AtomicBool::new(false));
    spawn_capture(&input, ring.clone(), flag.clone(), st.clone())?;
    {
        let mut rt = st.follow.lock().unwrap();
        rt.stop = Some(flag.clone());
        rt.ring = Some(ring.clone());
        rt.rec = None;
        rt.status.recording = false;
        rt.input = Some(input.clone());
        rt.status.running = true;
        rt.status.error = None;
        rt.status.input = Some(input.clone());
    }
    spawn_follow(st.clone(), app.clone(), input.model.clone(), ring, flag);
    // Remember this computer's choice.
    {
        let mut s = st.settings.lock().unwrap();
        s.follow_input = Some(input);
        let _ = s.save(&app);
    }
    // Pick up whatever slide is already live.
    let live = st.engine.lock().unwrap().live_slide();
    if let Some((p, s)) = live {
        on_slide_live(&st, &app, p, s);
    }
    let status = st.follow.lock().unwrap().status.clone();
    Ok(status)
}

// ───────────────────────────────────────────── rehearsal recording

/// Start (`on`) or stop a rehearsal recording. Stopping saves it and returns its folder.
#[tauri::command]
pub fn follow_record(app: AppHandle, state: State<'_, Arc<AppState>>, on: bool) -> Result<Option<String>, String> {
    if !on {
        let r = finish_recording(&state, &app).map(Some);
        emit(&app, &state.follow.lock().unwrap());
        return r;
    }
    let show = state.show();
    let mut rt = state.follow.lock().unwrap();
    if !rt.status.running {
        return Err("Start listening first".into());
    }
    let ring = rt.ring.clone().ok_or("Start listening first")?;
    ring.lock().unwrap().rec = Some(Vec::with_capacity(SAMPLE_RATE as usize * 60));
    rt.rec = Some((now_ms(), vec![]));
    rt.status.recording = true;
    let model = rt.input.as_ref().and_then(|i| i.model.file_name()).map(|n| n.to_string_lossy().to_string());
    let gate = rt.input.as_ref().map(|i| i.gate_db);
    rt.log(serde_json::json!({
        "kind": "start", "version": app.package_info().version.to_string(), "os": std::env::consts::OS,
        "model": model, "gate_db": gate, "settings": show.lyric_follow,
    }));
    emit(&app, &rt);
    drop(rt);
    // Log the slide that is already up.
    if let Some((p, s)) = state.engine.lock().unwrap().live_slide() {
        let mut rt = state.follow.lock().unwrap();
        let text = show.slide_text(p, s).unwrap_or("").to_string();
        rt.log(serde_json::json!({ "kind": "slide", "presentation": p, "slide": s, "sync": "already_live", "live": text }));
    }
    Ok(None)
}

/// Save the recording to app data "Lyric Follow recordings/<date time>/" (audio.wav + log.jsonl).
fn finish_recording(state: &AppState, app: &AppHandle) -> Result<String, String> {
    let (lines, audio) = {
        let mut rt = state.follow.lock().unwrap();
        rt.status.recording = false;
        let Some((_, lines)) = rt.rec.take() else { return Err("Not recording".into()) };
        let audio = rt.ring.as_ref().and_then(|r| r.lock().unwrap().rec.take()).unwrap_or_default();
        (lines, audio)
    };
    let dir = recordings_dir(app)?.join(format!("Rehearsal {}", stamp()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("audio.wav"), wav_bytes(&audio, SAMPLE_RATE)).map_err(|e| e.to_string())?;
    let mut text = String::new();
    for l in lines {
        text.push_str(&l.to_string());
        text.push('\n');
    }
    std::fs::write(dir.join("log.jsonl"), text).map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().to_string())
}

fn recordings_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("Lyric Follow recordings"))
}

/// Open the recordings folder in Finder / Explorer.
#[tauri::command]
pub fn follow_open_recordings(app: AppHandle) -> Result<(), String> {
    let dir = recordings_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::songs::open_with_system(&dir.to_string_lossy())
}

/// "2026-12-09 19.42.05" (UTC) for folder names — no date crate needed.
fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Days since 1970-01-01 → civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}.{:02}.{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

/// 16-bit mono PCM WAV.
fn wav_bytes(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[tauri::command]
pub fn follow_stop(app: AppHandle, state: State<'_, Arc<AppState>>) -> FollowStatus {
    stop(&state, &app);
    state.follow.lock().unwrap().status.clone()
}

#[tauri::command]
pub fn follow_status(state: State<'_, Arc<AppState>>) -> FollowStatus {
    let mut rt = state.follow.lock().unwrap();
    if rt.status.input.is_none() {
        rt.status.input = state.settings.lock().unwrap().follow_input.clone();
    }
    rt.status.mode = Some(state.engine.lock().unwrap().show.lyric_follow.mode);
    rt.status.clone()
}

#[tauri::command]
pub fn follow_set_gate(app: AppHandle, state: State<'_, Arc<AppState>>, gate_db: f32) {
    let mut rt = state.follow.lock().unwrap();
    if let Some(i) = rt.input.as_mut() {
        i.gate_db = gate_db;
    }
    if let Some(i) = rt.status.input.as_mut() {
        i.gate_db = gate_db;
    }
    let mut s = state.settings.lock().unwrap();
    if let Some(i) = s.follow_input.as_mut() {
        i.gate_db = gate_db;
        let _ = s.save(&app);
    }
}

/// Assist mode: the operator accepts "next". Treated like an auto advance so
/// the follower keeps listening through the end of the old slide.
#[tauri::command]
pub fn follow_take(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let target = {
        let mut rt = state.follow.lock().unwrap();
        if let Some(j) = rt.status.jump {
            let word = rt.jump_word;
            take_jump(&mut rt, j, word, now_ms());
            drop(rt);
            state.dispatch(Command::GoSlide { presentation: j.0, slide: j.1 });
            return Ok(());
        }
        let next = rt.follower.as_ref().and_then(|f| f.next()).ok_or("No next slide")?;
        let next_pos = rt.pos.map(|p| p + 1).unwrap_or(0);
        rt.pending_auto = Some((next, next_pos, now_ms()));
        next
    };
    state.dispatch(Command::GoSlide { presentation: target.0, slide: target.1 });
    Ok(())
}

// ───────────────────────────────────────────── speech models

const MODELS: &[(&str, u32, &str)] = &[
    ("tiny.en", 75, "Fastest, least accurate — older/slow PCs"),
    ("base.en", 142, "Recommended for most computers"),
    ("small.en", 466, "More accurate — Apple Silicon Macs or PCs with a good GPU"),
];

#[derive(Serialize)]
pub struct ModelInfo {
    pub name: String,
    pub size_mb: u32,
    pub note: String,
    pub path: PathBuf,
    pub downloaded: bool,
}

fn models_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("models"))
}

#[tauri::command]
pub fn follow_models(app: AppHandle) -> Result<Vec<ModelInfo>, String> {
    let dir = models_dir(&app)?;
    Ok(MODELS
        .iter()
        .map(|(name, mb, note)| {
            let path = dir.join(format!("ggml-{name}.bin"));
            ModelInfo { name: name.to_string(), size_mb: *mb, note: note.to_string(), downloaded: path.exists(), path }
        })
        .collect())
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub name: String,
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[tauri::command]
pub async fn follow_download_model(app: AppHandle, name: String) -> Result<PathBuf, String> {
    if !MODELS.iter().any(|(n, _, _)| *n == name) {
        return Err(format!("Unknown model {name}"));
    }
    let dir = models_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("ggml-{name}.bin"));
    let part = dir.join(format!("ggml-{name}.bin.part"));
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin");
    let mut resp = reqwest::get(&url).await.map_err(|e| format!("Download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed: HTTP {}", resp.status()));
    }
    let total = resp.content_length();
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut done: u64 = 0;
    let mut last_emit = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Download interrupted: {e}"))? {
        std::io::Write::write_all(&mut file, &chunk).map_err(|e| e.to_string())?;
        done += chunk.len() as u64;
        if done - last_emit > 2_000_000 {
            last_emit = done;
            let _ = app.emit("follow-model-progress", Progress { name: name.clone(), downloaded: done, total });
        }
    }
    drop(file);
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    let _ = app.emit("follow-model-progress", Progress { name, downloaded: done, total: Some(done) });
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use suite_core::presenter::{Arrangement, Slide};

    /// Replays a rehearsal recording's log through the follower (as it is now) and prints what it would do next to
    /// what the operator did. `FOLLOW_LOG=/path/log.jsonl cargo test -p production-suite replay_rehearsal -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn replay_rehearsal() {
        use suite_core::presenter::follow::FollowSettings;
        let Ok(path) = std::env::var("FOLLOW_LOG") else { return };
        let text = std::fs::read_to_string(&path).expect("read log");
        let lines: Vec<serde_json::Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let settings: FollowSettings = lines
            .iter()
            .find(|l| l["kind"] == "start")
            .and_then(|l| serde_json::from_value(l["settings"].clone()).ok())
            .unwrap_or_default();
        let mut f = LyricFollower::new(settings);
        let mut agree = WordAgreement::default();
        let (mut auto_changes, mut manual_changes) = (0, 0);
        for l in &lines {
            let t = l["t"].as_u64().unwrap_or(0);
            match l["kind"].as_str() {
                Some("slide") => {
                    let id = (l["presentation"].as_u64().unwrap_or(0) as u32, l["slide"].as_u64().unwrap_or(0) as u32);
                    let next_id = l["next_id"].as_array().map(|a| (a[0].as_u64().unwrap_or(0) as u32, a[1].as_u64().unwrap_or(0) as u32));
                    let txt = |k: &str| l[k].as_str().map(|s| s.to_string());
                    let (prev, live, next) = (txt("prev"), txt("live").unwrap_or_default(), txt("next"));
                    let manual = l["sync"] != "auto";
                    if manual {
                        manual_changes += 1;
                    } else {
                        auto_changes += 1;
                    }
                    println!("{t:>7} ── slide {:?} ({}) {:?}", id, if manual { "operator" } else { "follow" }, live.lines().next().unwrap_or(""));
                    f.set_slides(
                        prev.as_deref().map(|p| SlideRef { presentation: 0, slide: 0, text: p }),
                        SlideRef { presentation: id.0, slide: id.1, text: &live },
                        next.as_deref().zip(next_id).map(|(n, (p, s))| SlideRef { presentation: p, slide: s, text: n }),
                        t,
                        if manual { SyncKind::Manual } else { SyncKind::Auto },
                    );
                }
                Some("heard") => {
                    let all: Vec<HeardWord> = l["words"]
                        .as_array()
                        .map(|a| a.iter().map(|w| HeardWord { word: w[0].as_str().unwrap_or("").to_string(), end_ms: w[1].as_i64().unwrap_or(0).max(0) as u64 }).collect())
                        .unwrap_or_default();
                    let words = agree.confirm(&all);
                    let up = f.hear_timed(&words, t);
                    let then = (l["sung_word"].as_u64(), l["advance"]["allowed"].as_bool().unwrap_or(false), !l["jump"].is_null());
                    let now = (up.sung_word.map(|w| w as u64), up.advance.as_ref().is_some_and(|a| a.allowed), up.jump.is_some());
                    println!(
                        "{t:>7}   heard {:?}\n          then: word {:?} advance {} jump {} | now: word {:?} advance {} jump {}{}",
                        l["text"].as_str().unwrap_or(""),
                        then.0,
                        then.1,
                        then.2,
                        now.0,
                        now.1,
                        now.2,
                        if then != now { "   ← changed" } else { "" }
                    );
                }
                _ => {}
            }
        }
        println!("slide changes: {manual_changes} by the operator, {auto_changes} by Follow");
    }

    #[test]
    fn wav_header_and_date_stamp() {
        let w = wav_bytes(&[0, 1000, -1000], 16_000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 6);
        assert_eq!(w.len(), 50);
        let s = stamp();
        assert_eq!(s.len(), 19, "{s}");
        assert!(s.starts_with("20"), "{s}");
    }

    #[test]
    fn jump_candidates_start_after_the_live_slide() {
        let mut show = suite_core::demo::demo_show();
        let p = show.presentations.iter_mut().find(|p| p.id == 2).unwrap();
        p.slides = ["Verse 1", "Chorus", "Verse 2", "Bridge"]
            .iter()
            .enumerate()
            .map(|(i, l)| Slide { id: i as u32 + 1, label: l.to_string(), text: format!("{l} words"), ..Default::default() })
            .collect();
        let ids = |v: Vec<SongSlide>| v.iter().map(|s| s.slide).collect::<Vec<_>>();
        assert_eq!(ids(song_slides(&show, 2, 3)), vec![4, 1, 2], "as written, wrapping round, live left out");
        let p = show.presentations.iter_mut().find(|p| p.id == 2).unwrap();
        p.arrangements = vec![Arrangement { name: "Short".into(), sequence: vec!["Chorus".into(), "Verse 1".into()] }];
        p.arrangement = Some("Short".into());
        assert_eq!(ids(song_slides(&show, 2, 1)), vec![2, 3, 4], "arrangement order first, then slides it leaves out");
    }
}
