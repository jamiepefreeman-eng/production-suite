//! Lyric Follow — listens to the singer and advances to the **next** slide.
//!
//! It never decides *which* slide to show; it only decides *when* to press
//! "next". The follower tracks how far the singer has got through the live
//! slide, and fires when they reach the advance point:
//!
//! ```text
//! words_early = 3
//! "I once was lost but now am found was blind but [now I see]"
//!                                             ^ advance here (3 words left)
//! ```
//!
//! Context it matches against:
//!   [tail of previous slide] [live slide] [next slide]
//! * Previous tail: after an early advance the singer is still finishing the
//!   last slide — those words are recognised and ignored instead of being
//!   mistaken for the new slide.
//! * Next slide: if the advance point was missed (cough, mis-hearing) and the
//!   singer is already on the next slide's words, it advances anyway.
//!
//! Input is words from a speech-to-text engine (Whisper in the desktop app),
//! fed as an overlapping rolling window; the follower aligns the latest words
//! with fuzzy matching so mis-heard words ("amazin grays") still count.

/// What the follower is allowed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum FollowMode {
    /// Not listening.
    #[default]
    Off,
    /// Highlights "next" when it would advance; the operator presses it.
    Assist,
    /// Advances on its own. Any manual slide change pauses it briefly.
    Auto,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct FollowSettings {
    pub mode: FollowMode,
    /// Advance when this many words of the live slide are left to sing.
    /// 0 = on the last word.
    pub words_early: u32,
    /// 0..1 — how sure the match must be before acting.
    pub min_confidence: f32,
    /// Never advance sooner than this after a slide goes live.
    pub min_slide_ms: u32,
    /// After the operator changes slides by hand, wait this long before
    /// auto-advancing again.
    pub manual_hold_ms: u32,
    /// Give the speech engine the words already sung as a hint (more accurate; never the upcoming ones).
    pub bias_prompt: bool,
    /// Follow word by word between transcriptions: from the singer's pace, move on at most one word
    /// past the last word heard while they are still singing (hides the speech engine's delay).
    pub predict: bool,
    /// When the singing matches neither the live nor the next slide but clearly matches another
    /// slide of the same song (the leader went back to the bridge, skipped a verse…), go there.
    pub jump: bool,
}

impl Default for FollowSettings {
    fn default() -> Self {
        Self {
            mode: FollowMode::Off,
            words_early: 1,
            min_confidence: 0.6,
            min_slide_ms: 1500,
            manual_hold_ms: 4000,
            bias_prompt: true,
            predict: true,
            jump: true,
        }
    }
}

/// How many of the most recent heard words are aligned each update.
const HEARD_WINDOW: usize = 10;
/// Words of the previous slide kept as context.
const PREV_TAIL: usize = 8;
/// Fewest matching words before anything moves.
const MIN_MATCHED: usize = 3;
const GAP_HEARD: f32 = 0.7; // transcriber added a word
const GAP_LYRIC: f32 = 0.5; // transcriber dropped a word
const LAST_ROW_SLACK: usize = 2; // newest heard words may be cut off mid-word
/// Most words the follower runs ahead of what it has actually heard (`FollowSettings::predict`).
const MAX_LEAD: usize = 1;
/// Singing pace limits (ms per word) and smoothing.
const PACE_MIN_MS: f32 = 150.0;
const PACE_MAX_MS: f32 = 2000.0;
const PACE_SMOOTH: f32 = 0.3;
/// Stop running ahead when nothing new was heard for this many words' worth of time (a pause).
const LEAD_STALE_WORDS: f32 = 4.0;

/// A jump needs at least this many words, heard since the slide went live, matched in the other slide…
const JUMP_MIN_MATCHED: usize = 6;
/// …at least this sure…
const JUMP_MIN_CONF: f32 = 0.8;
/// …that many more matching words than the live slide explains (songs repeat lines across sections)…
const JUMP_MARGIN: f32 = 2.0;
/// …and the same slide found on this many hearings in a row.
const JUMP_CONFIRM: u32 = 3;
/// On a blank slide (no words), this many words of the next slide are enough to move on.
const BLANK_NEXT_WORDS: usize = 2;
/// Each hearing may move the cursor only this many words further than the new words heard since the
/// last one (a far-off place with the same words must not pull it ahead)…
const STEP_SLACK: usize = 2;
/// …unless the match is this strong (the operator was late and the singer really is further on).
const STRONG_MATCHED: usize = 6;
const STRONG_CONF: f32 = 0.9;
/// "Already singing the next slide" needs this many of its words, so one shared word can't do it.
const NEXT_SLIDE_WORDS: usize = 2;
/// The second, shorter try uses only this many of the newest words.
const RECENT_WORDS: usize = 5;
/// Look-ahead between hearings only after a match of at least this many words.
const LEAD_MIN_MATCHED: usize = 4;
/// Moving into the live (or next) slide needs this many of the matched words to have been sung after the
/// slide went live: right after a change the transcript still holds the old slide's last line, and songs
/// often start the next slide with the same words.
const FRESH_MIN: usize = 2;
/// A slide can't be left before this share of the time its words take at the singer's pace.
const MIN_TIME_SHARE: f32 = 0.5;
/// Two listens "agree" on a word when it ends within this many ms in both (`WordAgreement`) — sung words'
/// timings wobble more than spoken ones (700 ms threw away too many real words).
const AGREE_MS: u64 = 1200;
/// …and they are the same word, give or take a spelling.
const AGREE_SIMILAR: f32 = 0.75;
/// A jump is only looked for once the live slide hasn't explained what's being sung for this long.
const LOST_MS: u64 = 2500;

/// One heard word and when it ended (same clock as `now_ms`).
#[derive(Debug, Clone, PartialEq)]
pub struct HeardWord {
    /// Normalized (`normalize_word`).
    pub word: String,
    pub end_ms: u64,
}

/// Lower-case, letters and digits only. A token with none is not a word.
/// The UI uses the same rule (any letter/digit) to number words on screen.
pub fn normalize_word(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.split_whitespace().map(normalize_word).filter(|w| !w.is_empty()).collect()
}

/// Remove speech-engine annotations: "[Music]", "(singing)", "♪", "*applause*".
pub fn strip_annotations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0i32;
    let mut star = false;
    for c in text.chars() {
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            '*' => star = !star,
            '♪' | '♫' | '♬' => out.push(' '),
            _ if depth == 0 && !star => out.push(c),
            _ => {}
        }
    }
    out
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Words the speech engine spells differently from the lyrics but that sound the same (sung, they're
/// indistinguishable): each maps to one spelling. Digits become words ("1" → "one").
fn canonical(w: &str) -> &str {
    match w {
        "your" | "youre" | "yore" => "your",
        "there" | "their" | "theyre" => "there",
        "know" | "no" => "know",
        "knew" | "new" => "new",
        "one" | "won" | "1" => "one",
        "two" | "too" | "to" | "2" => "to",
        "for" | "four" | "fore" | "4" => "for",
        "son" | "sun" => "son",
        "him" | "hymn" => "him",
        "praise" | "prays" | "preys" => "praise",
        "whole" | "hole" => "whole",
        "holy" | "wholly" | "holey" => "holy",
        "right" | "write" | "rite" => "right",
        "reign" | "rain" | "rein" | "reins" | "reigns" => "reign",
        "through" | "threw" | "thru" => "through",
        "be" | "bee" => "be",
        "see" | "sea" => "see",
        "i" | "eye" => "i",
        "weak" | "week" => "weak",
        "heal" | "heel" | "he'll" | "hell" => "heal",
        "peace" | "piece" => "peace",
        "hear" | "here" => "hear",
        "where" | "wear" | "ware" => "where",
        "way" | "weigh" | "whey" => "way",
        "grace" | "graze" => "grace",
        "lord" | "lored" => "lord",
        "king" | "kin" => "king",
        "until" | "till" | "til" => "until",
        "because" | "cause" | "cuz" | "coz" => "because",
        "them" | "em" => "them",
        "o" | "oh" | "ooh" | "ohh" | "oo" => "oh",
        "alleluia" | "hallelujah" | "halleluiah" | "hallelujahs" => "hallelujah",
        "hosanna" | "hosana" | "hossana" => "hosanna",
        "gonna" | "going" => "going",
        "wanna" | "want" => "want",
        "3" => "three",
        "5" => "five",
        "10" => "ten",
        "1000" => "thousand",
        "10000" => "tenthousand",
        _ => w,
    }
}

/// Sung extras the lyrics usually don't write ("oh", "yeah", "whoa") — skipping one costs almost nothing.
fn is_filler(w: &str) -> bool {
    matches!(w, "oh" | "o" | "ooh" | "ohh" | "oo" | "ah" | "ahh" | "yeah" | "yea" | "hey" | "whoa" | "woah" | "wo" | "la" | "na" | "mm" | "mmm" | "hmm" | "uh" | "um")
}

/// Lyric "words" that aren't sung as written: fillers and stage directions ("(x2)", "2x", "Repeat").
fn is_skippable_lyric(w: &str) -> bool {
    is_filler(w) || matches!(w, "x2" | "2x" | "x3" | "3x" | "x4" | "4x" | "repeat" | "rpt" | "rep" | "twice" | "chorus" | "verse" | "bridge" | "tag" | "instrumental")
}

/// 0..1 similarity between two normalized words.
pub fn similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (a, b) = (canonical(a), canonical(b));
    if a == b {
        return 0.95;
    }
    let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if ac.len() <= 2 || bc.len() <= 2 {
        return 0.0; // "a" vs "i" — short words must match exactly
    }
    1.0 - levenshtein(&ac, &bc) as f32 / ac.len().max(bc.len()) as f32
}

/// +1 exact, 0 at 50 % similar, down to -1.
fn word_score(a: &str, b: &str) -> f32 {
    ((similarity(a, b) - 0.5) * 2.0).max(-1.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncKind {
    /// The operator changed slides: start at the top, pause auto briefly.
    Manual,
    /// Lyric Follow (or "Take") advanced: keep listening through the tail of
    /// the previous slide.
    Auto,
}

/// One slide's identity and text, as the follower sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideRef<'a> {
    pub presentation: u32,
    pub slide: u32,
    pub text: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Advance {
    pub presentation: u32,
    pub slide: u32,
    /// False when a guard (min time on slide, manual hold) is holding it back.
    pub allowed: bool,
    pub blocked: Option<String>,
    pub reason: String,
    /// Auto mode may take it. False on a blank slide until the next slide's words are heard
    /// (Assist still shows Next as ready).
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FollowUpdate {
    pub confidence: f32,
    pub matched: usize,
    /// Index (among the live slide's words) of the last word sung, if the
    /// singer is inside the live slide.
    pub sung_word: Option<usize>,
    /// Index of the word at which it advances.
    pub trigger_word: Option<usize>,
    /// Singer is still finishing the previous slide.
    pub in_previous: bool,
    /// `sung_word` is one word ahead of what was heard (`FollowSettings::predict`).
    pub predicted: bool,
    pub advance: Option<Advance>,
    /// The singer is somewhere else in the song (`FollowSettings::jump`).
    pub jump: Option<Jump>,
}

/// Go to a slide that isn't next: the leader went somewhere else in the song.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Jump {
    pub presentation: u32,
    pub slide: u32,
    /// Words of that slide already sung (where to pick up after going there).
    pub word: usize,
    pub allowed: bool,
    pub blocked: Option<String>,
    pub reason: String,
}

/// A slide the singer might jump to (`LyricFollower::set_song`).
#[derive(Debug, Clone, PartialEq)]
pub struct SongSlide {
    pub presentation: u32,
    pub slide: u32,
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone)]
struct Align {
    end: usize, // exclusive index into ctx
    row: usize, // heard words used, counted from the window's start (the last one aligned is row - 1)
    start: usize, // first heard row of the match
    score: f32,
    matched: usize,
    conf: f32,
}

/// The speech engine rewrites the newest words of each listen as more audio comes in, and on unclear
/// audio (guitar, a held note) it guesses. A word is passed on only once two listens in a row agree on it
/// (same word, ending at about the same time) — the usual "local agreement" trick for live transcription.
/// Costs one listen (~0.4 s) of delay; stops guesses from moving the slide on.
#[derive(Debug, Default, Clone)]
pub struct WordAgreement {
    prev: Vec<HeardWord>,
}

impl WordAgreement {
    /// The words of this listen that the previous listen also heard.
    pub fn confirm(&mut self, words: &[HeardWord]) -> Vec<HeardWord> {
        let out = words
            .iter()
            .filter(|w| self.prev.iter().any(|p| p.end_ms.abs_diff(w.end_ms) <= AGREE_MS && similarity(&p.word, &w.word) >= AGREE_SIMILAR))
            .cloned()
            .collect();
        self.prev = words.to_vec();
        out
    }

    pub fn reset(&mut self) {
        self.prev.clear();
    }
}

pub struct LyricFollower {
    settings: FollowSettings,
    ctx: Vec<String>,     // normalized: prev tail ++ live ++ next
    raw: Vec<String>,     // same, original spelling (for the speech-engine hint)
    prev_len: usize,
    live_len: usize,
    live: Option<(u32, u32)>,
    next: Option<(u32, u32)>,
    cursor: usize, // ctx index of the next word expected
    /// Live-slide word the singer started from when it went live (0, or where a jump landed).
    start_word: usize,
    live_since_ms: u64,
    hold_until_ms: u64,
    /// When the word just before `cursor` was heard ending.
    last_word_ms: Option<u64>,
    /// Smoothed singing pace, ms per word.
    pace_ms: Option<f32>,
    last_conf: f32,
    last_matched: usize,
    /// Newest word end seen (timed hearings), to count the words that are new in each one.
    heard_until: u64,
    /// Other slides of the live song, normalized words (in the order to prefer on a tie).
    song: Vec<(SongSlide, Vec<String>)>,
    /// Candidate jump seen on consecutive hearings: (slide, times, word).
    jump_seen: Option<((u32, u32), u32, usize)>,
    /// After a jump, where to put the cursor when that slide goes live.
    landing: Option<((u32, u32), usize)>,
    /// The slide that was live before this one (never jumped back to: its words linger in the transcript).
    left: Option<(u32, u32)>,
    /// Last time the live context explained what was heard (a jump needs `LOST_MS` without that).
    explained_ms: u64,
}

fn raw_words(text: &str) -> Vec<String> {
    text.split_whitespace().filter(|w| !normalize_word(w).is_empty()).map(|w| w.to_string()).collect()
}

impl LyricFollower {
    pub fn new(settings: FollowSettings) -> Self {
        Self {
            settings,
            ctx: vec![],
            raw: vec![],
            prev_len: 0,
            live_len: 0,
            live: None,
            next: None,
            cursor: 0,
            start_word: 0,
            live_since_ms: 0,
            hold_until_ms: 0,
            last_word_ms: None,
            pace_ms: None,
            last_conf: 0.0,
            last_matched: 0,
            heard_until: 0,
            song: vec![],
            jump_seen: None,
            landing: None,
            left: None,
            explained_ms: 0,
        }
    }

    /// The slides the singer could jump to — normally every slide of the live song, starting with
    /// the ones after the live slide in the running order (they win when two slides have the same words).
    pub fn set_song(&mut self, slides: Vec<SongSlide>) {
        self.song = slides
            .into_iter()
            .map(|s| {
                let w = tokenize(&s.text);
                (s, w)
            })
            .filter(|(_, w)| !w.is_empty())
            .collect();
    }

    /// Going to this slide because of a jump: start following at `word` instead of the top.
    pub fn land_at(&mut self, slide: (u32, u32), word: usize) {
        self.landing = Some((slide, word));
    }

    /// Smoothed singing pace (ms per word), once known.
    pub fn pace_ms(&self) -> Option<f32> {
        self.pace_ms
    }

    pub fn settings(&self) -> &FollowSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, s: FollowSettings) {
        self.settings = s;
    }

    pub fn live(&self) -> Option<(u32, u32)> {
        self.live
    }

    pub fn next(&self) -> Option<(u32, u32)> {
        self.next
    }

    /// Call whenever a slide goes live.
    pub fn set_slides(&mut self, prev: Option<SlideRef>, live: SlideRef, next: Option<SlideRef>, now_ms: u64, kind: SyncKind) {
        // After an auto advance, if the singer was still in the old slide's
        // tail, keep tracking it; otherwise start at the top of the slide.
        let mut raw_prev = prev.map(|p| raw_words(p.text)).unwrap_or_default();
        let keep_from = raw_prev.len().saturating_sub(PREV_TAIL);
        raw_prev.drain(..keep_from);
        let still_in_prev = match kind {
            SyncKind::Auto => {
                // Words of the old live slide not yet sung when we advanced.
                let old_live_end = self.prev_len + self.live_len;
                if self.live.is_some() && self.cursor < old_live_end && self.cursor >= self.prev_len {
                    Some(old_live_end - self.cursor)
                } else {
                    None
                }
            }
            SyncKind::Manual => None,
        };

        if self.live != Some((live.presentation, live.slide)) {
            self.left = self.live;
        }
        let raw_live = raw_words(live.text);
        let raw_next = next.as_ref().map(|n| raw_words(n.text)).unwrap_or_default();
        self.prev_len = raw_prev.len();
        self.live_len = raw_live.len();
        self.raw = raw_prev.into_iter().chain(raw_live).chain(raw_next).collect();
        self.ctx = self.raw.iter().map(|w| normalize_word(w)).collect();
        self.live = Some((live.presentation, live.slide));
        self.next = next.map(|n| (n.presentation, n.slide));
        self.live_since_ms = now_ms;
        self.cursor = match still_in_prev {
            Some(left) => self.prev_len.saturating_sub(left.min(self.prev_len)),
            None => self.prev_len,
        };
        self.jump_seen = None;
        self.start_word = 0;
        self.explained_ms = now_ms;
        if let Some((target, word)) = self.landing.take() {
            if target == (live.presentation, live.slide) {
                // We jumped here because they're already singing it: carry on from where they are.
                self.cursor = self.prev_len + word.min(self.live_len);
                self.start_word = word.min(self.live_len);
                return;
            }
        }
        if kind == SyncKind::Manual {
            self.hold_until_ms = now_ms + self.settings.manual_hold_ms as u64;
            self.last_word_ms = None; // don't run ahead until the singer is found on this slide
        }
    }

    pub fn clear(&mut self) {
        self.live = None;
        self.next = None;
        self.ctx.clear();
        self.raw.clear();
        self.prev_len = 0;
        self.live_len = 0;
        self.cursor = 0;
        self.last_word_ms = None;
    }

    /// Word index (in the live slide) where the advance fires.
    pub fn trigger_word(&self) -> Option<usize> {
        // Stage directions at the end ("(x2)", "Repeat") are never sung: count back from the last real word.
        let live = self.ctx.get(self.prev_len..self.prev_len + self.live_len).unwrap_or(&[]);
        let trailing = live.iter().rev().take_while(|w| is_skippable_lyric(w) && !is_filler(w)).count();
        let len = if trailing < live.len() { self.live_len - trailing } else { self.live_len };
        trigger_index(len, self.settings.words_early)
    }

    /// Words already sung (up to the cursor), to steer the speech engine toward this song's words.
    /// Never the upcoming lyrics: on unclear audio (guitar, held notes) Whisper writes out the hint it was
    /// given, so it "heard" words before they were sung — early changes and jumps to other slides.
    pub fn prompt_text(&self, max_words: usize) -> String {
        let end = self.cursor.min(self.raw.len());
        self.raw[end.saturating_sub(max_words)..end].join(" ")
    }

    /// Shortest time this slide must be up before it may change: the setting, or half the time its
    /// words take at the singer's pace (from where they started on it to the advance point).
    fn min_time_ms(&self) -> u64 {
        let base = self.settings.min_slide_ms as u64;
        match (self.pace_ms, self.trigger_word()) {
            (Some(pace), Some(t)) => base.max((pace * (t + 1).saturating_sub(self.start_word) as f32 * MIN_TIME_SHARE) as u64),
            _ => base,
        }
    }

    /// Feed the latest transcript words (normalized, oldest first), without word timings.
    pub fn hear(&mut self, heard: &[String], now_ms: u64) -> FollowUpdate {
        let timed: Vec<HeardWord> = heard.iter().map(|w| HeardWord { word: w.clone(), end_ms: now_ms }).collect();
        self.hear_inner(&timed, now_ms, false)
    }

    /// Feed the latest transcript words with the time each one ended (oldest first).
    pub fn hear_timed(&mut self, heard: &[HeardWord], now_ms: u64) -> FollowUpdate {
        self.hear_inner(heard, now_ms, true)
    }

    fn hear_inner(&mut self, heard: &[HeardWord], now_ms: u64, timed: bool) -> FollowUpdate {
        let mut up = FollowUpdate { trigger_word: self.trigger_word(), ..Default::default() };
        if self.live.is_none() {
            return up;
        }
        let hw = &heard[heard.len().saturating_sub(HEARD_WINDOW)..];
        let h: Vec<String> = hw.iter().map(|w| w.word.clone()).collect();
        // How far the singer can have got since the last hearing: the new words, plus a little.
        let reach = if timed {
            let new = hw.iter().filter(|w| w.end_ms > self.heard_until).count();
            self.heard_until = hw.iter().map(|w| w.end_ms).max().unwrap_or(self.heard_until).max(self.heard_until);
            new + STEP_SLACK
        } else {
            usize::MAX / 2
        };
        let mut explained = false;
        let mut local_score = 0.0f32;
        // On a blank slide the next slide's first couple of words are enough.
        let min = if self.live_len == 0 { BLANK_NEXT_WORDS } else { MIN_MATCHED };
        // The whole recent window first; if that isn't sure (misheard words in the middle drag it down),
        // just the newest words — what is being sung now.
        let attempt = |from: usize| {
            if h.len() < from + min || self.ctx.is_empty() {
                return None;
            }
            align(&self.ctx, &h[from..], self.cursor, min, reach, self.settings.min_confidence).map(|mut a| {
                a.row += from;
                a.start += from;
                a
            })
        };
        let best = match attempt(0) {
            Some(a) if a.conf >= self.settings.min_confidence => Some(a),
            whole => attempt(h.len().saturating_sub(RECENT_WORDS)).filter(|a| a.conf >= self.settings.min_confidence).or(whole),
        };
        {
            if let Some(a) = best {
                // Anywhere in the live context — a line sung again inside this slide isn't a jump.
                explained = a.conf >= self.settings.min_confidence;
                local_score = a.score;
                up.confidence = a.conf;
                up.matched = a.matched;
                self.last_conf = a.conf;
                self.last_matched = a.matched;
                if a.conf >= self.settings.min_confidence {
                    // Singing pace from the matched words' timings.
                    let span = a.row.saturating_sub(a.start);
                    if span >= 3 {
                        let (t0, t1) = (hw[a.start].end_ms, hw[a.row - 1].end_ms);
                        if t1 > t0 {
                            let sample = ((t1 - t0) as f32 / (span - 1) as f32).clamp(PACE_MIN_MS, PACE_MAX_MS);
                            self.pace_ms = Some(self.pace_ms.map_or(sample, |p| p + PACE_SMOOTH * (sample - p)));
                        }
                    }
                    let too_far = a.end > self.cursor.saturating_add(reach) && !(a.matched >= STRONG_MATCHED && a.conf >= STRONG_CONF);
                    // Into this slide only on words sung since it went live (not the old slide's lingering last line).
                    let fresh = hw[a.start..a.row].iter().filter(|w| w.end_ms >= self.live_since_ms).count();
                    let stale = a.end > self.prev_len && fresh < FRESH_MIN.min(a.matched);
                    if too_far || stale {
                        // Probably the same words further on (or still the last slide) — stay put until it's clear.
                    } else if a.end > self.cursor {
                        self.cursor = a.end; // only ever forward
                        self.last_word_ms = Some(hw[a.row - 1].end_ms);
                    } else if a.end == self.cursor {
                        // The same word again — a later transcription can place its end more exactly.
                        self.last_word_ms = Some(hw[a.row - 1].end_ms.max(self.last_word_ms.unwrap_or(0)));
                    }
                }
            }
        }
        let mut up = self.report(self.cursor, false, up, now_ms);
        // Only words sung since this slide went live can say "they're somewhere else"; older ones are
        // the previous slide still in the transcript.
        let fresh: Vec<String> = hw.iter().filter(|w| w.end_ms >= self.live_since_ms).map(|w| w.word.clone()).collect();
        if explained {
            self.explained_ms = now_ms;
        }
        let lost = now_ms.saturating_sub(self.explained_ms) >= LOST_MS;
        if !explained && lost && self.settings.jump && fresh.len() >= JUMP_MIN_MATCHED {
            up.jump = self.find_jump(&fresh, local_score, now_ms);
            if up.jump.is_some() {
                up.advance = None; // they're not where "next" assumes
            }
        } else {
            self.jump_seen = None;
        }
        up
    }

    /// The singing doesn't fit the live / next slide: is it clearly another slide of the song?
    fn find_jump(&mut self, h: &[String], local_score: f32, now_ms: u64) -> Option<Jump> {
        let live = self.live?;
        let mut best: Option<(&SongSlide, Align)> = None;
        for (slide, words) in &self.song {
            if (slide.presentation, slide.slide) == live || Some((slide.presentation, slide.slide)) == self.left {
                continue;
            }
            let Some(a) = align(words, h, 0, JUMP_MIN_MATCHED, usize::MAX / 2, JUMP_MIN_CONF) else { continue };
            if a.matched < JUMP_MIN_MATCHED || a.conf < JUMP_MIN_CONF.max(self.settings.min_confidence) {
                continue;
            }
            // Strictly better only, so the first slide (nearest ahead in the running order) wins ties.
            if best.as_ref().is_none_or(|(_, b)| a.score > b.score + 0.01) {
                best = Some((slide, a));
            }
        }
        let Some((slide, a)) = best else {
            self.jump_seen = None;
            return None;
        };
        if a.score <= local_score + JUMP_MARGIN {
            self.jump_seen = None;
            return None; // the live context explains it about as well
        }
        let key = (slide.presentation, slide.slide);
        let times = match self.jump_seen {
            Some((k, n, _)) if k == key => n + 1,
            _ => 1,
        };
        self.jump_seen = Some((key, times, a.end));
        if times < JUMP_CONFIRM {
            return None;
        }
        let blocked = (now_ms < self.hold_until_ms).then(|| "paused after a manual slide change".to_string());
        Some(Jump {
            presentation: slide.presentation,
            slide: slide.slide,
            word: a.end,
            allowed: blocked.is_none(),
            blocked,
            reason: format!("singing “{}”", slide.label),
        })
    }

    /// Between transcriptions (call often, e.g. every 50–100 ms): while the singer is still singing
    /// (`voice`), move on word by word at their pace — at most `MAX_LEAD` word past what was heard.
    pub fn tick(&mut self, now_ms: u64, voice: bool) -> FollowUpdate {
        let up = FollowUpdate {
            trigger_word: self.trigger_word(),
            confidence: self.last_conf,
            matched: self.last_matched,
            ..Default::default()
        };
        if self.live.is_none() {
            return up;
        }
        let lead = self.lead(now_ms, voice);
        let live_end = self.prev_len + self.live_len;
        let cursor = (self.cursor + lead).min(live_end.max(self.cursor));
        self.report(cursor, cursor > self.cursor, up, now_ms)
    }

    /// How many words past the heard cursor the singer probably is now.
    fn lead(&self, now_ms: u64, voice: bool) -> usize {
        if !self.settings.predict || !voice || self.last_conf < self.settings.min_confidence || self.last_matched < LEAD_MIN_MATCHED {
            return 0;
        }
        let (Some(last), Some(pace)) = (self.last_word_ms, self.pace_ms) else { return 0 };
        let since = now_ms.saturating_sub(last) as f32;
        if since > pace * LEAD_STALE_WORDS {
            return 0; // a pause: wait to hear them again
        }
        ((since / pace) as usize).min(MAX_LEAD)
    }

    /// Where the singer is (with `cursor`) and whether to advance.
    fn report(&self, cursor: usize, predicted: bool, mut up: FollowUpdate, now_ms: u64) -> FollowUpdate {
        let live_end = self.prev_len + self.live_len;
        up.predicted = predicted;
        if cursor > 0 {
            let s = cursor - 1;
            if s < self.prev_len {
                up.in_previous = true;
            } else if s < live_end {
                up.sung_word = Some(s - self.prev_len);
            } else {
                up.sung_word = self.live_len.checked_sub(1);
            }
        }

        let Some((np, ns)) = self.next else { return up };
        let blank = self.live_len == 0;
        let reason = if cursor >= live_end + if blank { 1 } else { NEXT_SLIDE_WORDS } {
            Some(if blank { "next slide's words heard".to_string() } else { "already singing the next slide".to_string() })
        } else if blank {
            Some("blank slide — next is ready".to_string())
        } else {
            match (up.sung_word, up.trigger_word) {
                (Some(w), Some(t)) if w >= t && cursor > self.prev_len => Some(if self.settings.words_early == 0 {
                    "last word sung".to_string()
                } else {
                    format!("{} word(s) before the end", self.settings.words_early)
                }),
                _ => None,
            }
        };
        if let Some(reason) = reason {
            let blocked = if now_ms < self.hold_until_ms {
                Some("paused after a manual slide change".to_string())
            } else if now_ms < self.live_since_ms + self.min_time_ms() {
                Some("slide hasn't been up long enough".to_string())
            } else {
                None
            };
            // On a blank slide, Auto waits for the next slide's words; Assist shows Next as ready now.
            let auto = !blank || cursor > live_end;
            up.advance = Some(Advance { presentation: np, slide: ns, allowed: blocked.is_none(), blocked, reason, auto });
        }
        up
    }

}

/// Local alignment (Smith-Waterman) of the newest heard words against `ctx`, ending at (or within
/// LAST_ROW_SLACK of) the newest word. Ties (repeated phrases) go to the nearest place at/after `cursor`.
/// Places ahead of `cursor + reach` (more than the singer can have sung) and behind the cursor are marked down,
/// so the same words further on only win when they match clearly better.
/// When some candidates are sure enough (`min_conf`), only those are considered: a longer match through
/// misheard words must not hide a short clean one of what is being sung now.
fn align(ctx: &[String], h: &[String], cursor: usize, min_matched: usize, reach: usize, min_conf: f32) -> Option<Align> {
    {
        #[derive(Clone, Copy, Default)]
        struct Cell {
            score: f32,
            matched: u16,
            start: u16,
        }
        let (m, n) = (h.len(), ctx.len());
        // An ad-lib heard ("oh", "yeah") or a filler / stage direction in the lyrics is cheap to skip.
        let gap_heard: Vec<f32> = h.iter().map(|w| if is_filler(w) { 0.1 } else { GAP_HEARD }).collect();
        let gap_lyric: Vec<f32> = ctx.iter().map(|w| if is_skippable_lyric(w) { 0.05 } else { GAP_LYRIC }).collect();
        let mut prev = vec![Cell::default(); n + 1];
        let mut cur = vec![Cell::default(); n + 1];
        let mut cands: Vec<Align> = Vec::new();
        for i in 1..=m {
            cur[0] = Cell { score: 0.0, matched: 0, start: i as u16 };
            for j in 1..=n {
                let s = word_score(&h[i - 1], &ctx[j - 1]);
                let p = prev[j - 1];
                let diag = Cell {
                    score: p.score + s,
                    matched: p.matched + u16::from(s > 0.0),
                    start: if p.score <= 0.0 { (i - 1) as u16 } else { p.start },
                };
                let up = Cell { score: prev[j].score - gap_heard[i - 1], ..prev[j] };
                let left = Cell { score: cur[j - 1].score - gap_lyric[j - 1], ..cur[j - 1] };
                let mut best = Cell { score: 0.0, matched: 0, start: i as u16 };
                for c in [diag, up, left] {
                    if c.score > best.score {
                        best = c;
                    }
                }
                cur[j] = best;
                if i + LAST_ROW_SLACK >= m && best.matched as usize >= min_matched {
                    let adjusted = best.score - 0.5 * (m - i) as f32;
                    let span = i - best.start as usize;
                    let conf = (adjusted / span.max(min_matched + 1) as f32).clamp(0.0, 1.0);
                    cands.push(Align { end: j, row: i, start: best.start as usize, score: adjusted, matched: best.matched as usize, conf });
                }
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        // Distance from where we are: behind the cursor costs a little, beyond the reach costs per word.
        let penalty = |e: usize| {
            if e < cursor {
                0.3 + 0.05 * (cursor - e) as f32
            } else {
                0.35 * e.saturating_sub(cursor.saturating_add(reach)) as f32
            }
        };
        if cands.iter().any(|c| c.conf >= min_conf) {
            cands.retain(|c| c.conf >= min_conf);
        }
        let best = cands.iter().map(|c| c.score - penalty(c.end)).fold(f32::MIN, f32::max);
        // Near-ties (repeated phrases): the nearest place at/after the cursor.
        let dist = |e: usize| if e >= cursor { e - cursor } else { 1000 + cursor - e };
        cands.into_iter().filter(|c| c.score - penalty(c.end) >= best - 0.3).min_by_key(|c| dist(c.end))
    }
}

/// Advance point for a slide with `len` words, `early` words before the end.
pub fn trigger_index(len: usize, early: u32) -> Option<usize> {
    if len == 0 {
        None
    } else {
        Some(len.saturating_sub(1).saturating_sub(early as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "Amazing grace how sweet the sound\nThat saved a wretch like me";
    const B: &str = "I once was lost but now am found\nWas blind but now I see";
    const C: &str = "Twas grace that taught my heart to fear\nAnd grace my fears relieved";

    fn s(slide: u32, text: &str) -> SlideRef<'_> {
        SlideRef { presentation: 1, slide, text }
    }
    fn words(t: &str) -> Vec<String> {
        tokenize(t)
    }
    fn settings(early: u32) -> FollowSettings {
        FollowSettings { words_early: early, min_slide_ms: 0, manual_hold_ms: 0, ..Default::default() }
    }
    /// Feed the slide word by word as a growing transcript; return the word
    /// count at which an advance first appeared.
    fn feed_until_advance(f: &mut LyricFollower, text: &str, now: u64) -> Option<usize> {
        let w = words(text);
        for k in 1..=w.len() {
            if f.hear(&w[..k], now).advance.is_some() {
                return Some(k);
            }
        }
        None
    }

    #[test]
    fn three_words_early() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        // 12 words; 3 early -> fires once word 9 ("a") is heard.
        assert_eq!(f.trigger_word(), Some(8));
        assert_eq!(feed_until_advance(&mut f, A, 10_000), Some(9));
    }

    #[test]
    fn zero_early_waits_for_last_word() {
        let mut f = LyricFollower::new(settings(0));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        assert_eq!(feed_until_advance(&mut f, A, 10_000), Some(12));
    }

    #[test]
    fn misheard_words_still_count() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        let up = f.hear(&words("amazin grays how sweet the sound that saved a"), 10_000);
        assert!(up.advance.is_some(), "{up:?}");
        assert_eq!(up.advance.unwrap().slide, 2);
    }

    #[test]
    fn unrelated_words_do_nothing() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        let up = f.hear(&words("thank you so much for watching please subscribe"), 10_000);
        assert!(up.advance.is_none());
        assert_eq!(up.sung_word, None);
    }

    #[test]
    fn catches_up_if_already_on_next_slide() {
        let mut f = LyricFollower::new(settings(0));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        let up = f.hear(&words("i once was lost but now"), 10_000);
        assert_eq!(up.advance.unwrap().reason, "already singing the next slide");
    }

    #[test]
    fn tail_of_previous_slide_is_ignored_after_early_advance() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        let w = words(A);
        assert!(f.hear(&w[..9], 10_000).advance.is_some());
        // App advances; singer finishes "wretch like me".
        f.set_slides(Some(s(1, A)), s(2, B), Some(s(3, C)), 10_000, SyncKind::Auto);
        let up = f.hear(&w[..12], 11_000);
        assert!(up.in_previous, "{up:?}");
        assert!(up.advance.is_none());
        // Then sings slide 2 and it advances 3 words early again.
        let mut all = w.clone();
        all.extend(words(B));
        let mut fired = None;
        for k in 13..=all.len() {
            if f.hear(&all[..k], 12_000).advance.is_some() {
                fired = Some(k - 12);
                break;
            }
        }
        assert_eq!(fired, Some(14 - 3)); // slide 2 has 14 words
    }

    #[test]
    fn guards_hold_it_back() {
        let mut f = LyricFollower::new(FollowSettings { words_early: 3, min_slide_ms: 3000, manual_hold_ms: 5000, ..Default::default() });
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        let a = f.hear(&words(A), 1000).advance.unwrap();
        assert!(!a.allowed);
        assert_eq!(a.blocked.as_deref(), Some("paused after a manual slide change"));
        assert!(f.hear(&words(A), 6000).advance.unwrap().allowed);
    }

    #[test]
    fn last_slide_has_nothing_to_advance_to() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(None, s(1, A), None, 0, SyncKind::Manual);
        assert!(f.hear(&words(A), 10_000).advance.is_none());
    }

    #[test]
    fn annotations_and_tokens() {
        assert_eq!(tokenize(&strip_annotations("[Music] ♪ 'Twas grace (singing) that—")), vec!["twas", "grace", "that"]);
        assert_eq!(trigger_index(2, 5), Some(0));
        assert_eq!(trigger_index(0, 3), None);
    }

    /// A singer at `pace` ms per word; the speech engine reports every `step` ms, `latency` ms late,
    /// with exact word end times. Ticks every 50 ms. Returns (time the advance fired, time the trigger
    /// word was actually sung).
    fn simulate(predict: bool, pace: u64, step: u64, latency: u64) -> (u64, u64) {
        let mut f = LyricFollower::new(FollowSettings { predict, ..settings(0) });
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        let w = words(A);
        let sung_at = |k: usize| 1000 + pace * (k as u64 + 1); // end of word k
        let trigger = sung_at(w.len() - 1);
        let mut next_report = step;
        let mut t = 0;
        while t < trigger + 3000 {
            if t >= next_report {
                // Words that had ended by (t - latency), when the audio was captured.
                let heard: Vec<HeardWord> = (0..w.len())
                    .filter(|&k| sung_at(k) <= t - latency)
                    .map(|k| HeardWord { word: w[k].clone(), end_ms: sung_at(k) })
                    .collect();
                if f.hear_timed(&heard, t).advance.is_some() {
                    return (t, trigger);
                }
                next_report += step;
            }
            let voice = t < trigger + 1000; // the last word is held
            if f.tick(t, voice).advance.is_some() {
                return (t, trigger);
            }
            t += 50;
        }
        panic!("never advanced");
    }

    #[test]
    fn follows_word_by_word_not_in_chunks() {
        // Old behaviour: a report every 900 ms, 300 ms late — the advance lands well after the word.
        let (fired, sung) = simulate(false, 400, 900, 300);
        assert!(fired >= sung + 300, "without prediction it is late: {fired} vs {sung}");
        // Faster reports + word timings + one word of look-ahead: within ~one word of the real moment.
        let (fired, sung) = simulate(true, 400, 400, 300);
        assert!(fired + 400 >= sung && fired <= sung + 250, "word by word: fired {fired}, sung {sung}");
    }

    #[test]
    fn learns_the_pace_and_never_runs_ahead_in_a_pause() {
        let mut f = LyricFollower::new(settings(0));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        let w = words(A);
        let heard: Vec<HeardWord> = w[..5].iter().enumerate().map(|(k, x)| HeardWord { word: x.clone(), end_ms: 1000 + 500 * k as u64 }).collect();
        let up = f.hear_timed(&heard, 3200);
        assert_eq!(up.sung_word, Some(4));
        assert!((f.pace_ms().unwrap() - 500.0).abs() < 1.0);
        // Still singing 600 ms after "the" (ended at 3000): one word ahead, never two.
        let up = f.tick(3600, true);
        assert_eq!((up.sung_word, up.predicted), (Some(5), true));
        assert_eq!(f.tick(4400, true).sung_word, Some(5), "at most one word past what was heard");
        // Quiet (gate closed) or a long pause: back to what was heard.
        assert_eq!(f.tick(3600, false).sung_word, Some(4));
        assert_eq!(f.tick(3000 + 500 * 5, true).sung_word, Some(4), "paused longer than 4 words");
        // Turned off: never ahead.
        f.set_settings(FollowSettings { predict: false, ..settings(0) });
        assert_eq!(f.tick(3600, true).sung_word, Some(4));
    }

    #[test]
    fn look_ahead_stops_at_the_end_of_the_slide() {
        let mut f = LyricFollower::new(settings(0));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        let w = words(A);
        let n = w.len();
        let heard: Vec<HeardWord> = w.iter().enumerate().map(|(k, x)| HeardWord { word: x.clone(), end_ms: 1000 + 300 * k as u64 }).collect();
        let up = f.hear_timed(&heard, 1000 + 300 * n as u64);
        assert_eq!(up.sung_word, Some(n - 1));
        let up = f.tick(1000 + 300 * n as u64 + 100, true);
        assert_eq!(up.sung_word, Some(n - 1));
        assert!(up.advance.is_some() && !up.advance.unwrap().reason.contains("next slide"));
    }

    fn song(slides: &[(u32, &str, &str)]) -> Vec<SongSlide> {
        slides.iter().map(|(id, label, text)| SongSlide { presentation: 1, slide: *id, label: label.to_string(), text: text.to_string() }).collect()
    }

    const BRIDGE: &str = "My chains are gone I've been set free\nMy God my Saviour has ransomed me";

    #[test]
    fn jumps_when_the_leader_goes_back_to_the_bridge() {
        let mut f = LyricFollower::new(settings(3));
        f.set_song(song(&[(2, "Verse 2", B), (3, "Bridge", BRIDGE), (4, "Verse 3", C)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        // Singing the live slide in order: no jump.
        assert!(f.hear(&words("Amazing grace how sweet the sound"), 1000).jump.is_none());
        // The leader goes to the bridge instead.
        let heard = words("My chains are gone I've been set");
        let first = f.hear(&heard, 2000);
        assert!(first.jump.is_none() && first.advance.is_none(), "not lost yet: the live slide matched 1 s ago");
        assert!(f.hear(&heard, 3000).jump.is_none(), "still under LOST_MS");
        assert!(f.hear(&heard, 3600).jump.is_none(), "lost now, but needs three hearings to be sure");
        assert!(f.hear(&heard, 3800).jump.is_none());
        let j = f.hear(&words("My chains are gone I've been set free"), 4000).jump.expect("jump to the bridge");
        assert_eq!((j.slide, j.word, j.allowed), (3, 8, true));
        assert!(j.reason.contains("Bridge"));
        // Going there picks up where they are, not at the top, with no manual-change pause.
        f.land_at((1, 3), j.word);
        f.set_slides(None, s(3, BRIDGE), Some(s(4, C)), 4100, SyncKind::Auto);
        let up = f.hear(&words("My chains are gone I've been set free My God"), 4600);
        assert_eq!(up.sung_word, Some(9));
        assert!(up.jump.is_none());
    }

    #[test]
    fn no_jump_when_singing_in_order_or_when_turned_off() {
        let mut f = LyricFollower::new(settings(0));
        f.set_song(song(&[(1, "Verse 1", A), (2, "Verse 2", B), (3, "Bridge", BRIDGE)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        for t in [1000, 1400, 1800] {
            let up = f.hear(&words("Amazing grace how sweet the sound That saved a wretch like me"), t);
            assert!(up.jump.is_none());
        }
        // Running on into the next slide is the normal advance, not a jump.
        for t in [2200, 2600] {
            let up = f.hear(&words("wretch like me I once was lost but now am found"), t);
            assert!(up.jump.is_none() && up.advance.is_some());
        }
        let mut f = LyricFollower::new(FollowSettings { jump: false, ..settings(3) });
        f.set_song(song(&[(3, "Bridge", BRIDGE)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        for t in [1000, 1400, 1800, 2200] {
            assert!(f.hear(&words("My chains are gone I've been set free"), t).jump.is_none());
        }
    }

    #[test]
    fn no_jump_back_to_the_slide_just_left_or_on_a_shared_line() {
        let mut f = LyricFollower::new(settings(3));
        f.set_song(song(&[(1, "Verse 1", A), (2, "Verse 2", B), (3, "Bridge", BRIDGE)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        // The operator moves on by hand while the transcript still holds the old slide's words.
        f.set_slides(None, s(2, B), Some(s(3, BRIDGE)), 5000, SyncKind::Manual);
        let old: Vec<HeardWord> = words("grace how sweet the sound That saved a wretch like me")
            .into_iter()
            .enumerate()
            .map(|(k, w)| HeardWord { word: w, end_ms: 3000 + 150 * k as u64 })
            .collect();
        for t in [5200, 5600, 6000, 6400] {
            assert!(f.hear_timed(&old, t).jump.is_none(), "old words never pull it back");
        }
        // A line the live slide also has (sung again) isn't a jump even if another slide shares it.
        let mut f = LyricFollower::new(settings(3));
        f.set_song(song(&[(3, "Tag", "I once was lost but now am found was blind but now I see")]));
        f.set_slides(None, s(2, B), Some(s(4, C)), 0, SyncKind::Auto);
        for t in [1000, 1400, 1800, 2200] {
            assert!(f.hear(&words("I once was lost but now am found Was blind but now"), t).jump.is_none());
        }
    }

    #[test]
    fn blank_slide_is_ready_and_moves_on_the_first_words() {
        let mut f = LyricFollower::new(settings(3));
        f.set_slides(Some(s(1, A)), s(9, ""), Some(s(2, B)), 0, SyncKind::Auto);
        let up = f.hear(&[], 500);
        let a = up.advance.expect("Next is ready on a blank");
        assert!(a.allowed && !a.auto, "Assist shows it; Auto waits for words");
        let up = f.hear(&words("I once"), 1500);
        assert!(up.advance.unwrap().auto, "two words of the next slide are enough");
    }

    #[test]
    fn same_words_twice_goes_to_the_one_ahead() {
        let mut f = LyricFollower::new(FollowSettings { manual_hold_ms: 10_000, ..settings(3) });
        // Two chorus slides with the same words; the list starts after the live slide.
        f.set_song(song(&[(5, "Chorus", BRIDGE), (3, "Chorus", BRIDGE)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Manual);
        f.hear(&words("My chains are gone I've been set free"), 5000);
        f.hear(&words("My chains are gone I've been set free"), 5200);
        let j = f.hear(&words("My chains are gone I've been set free"), 5400).jump.unwrap();
        assert_eq!(j.slide, 5);
        assert!(!j.allowed, "manual hold still applies");
    }

    fn timed(ws: &[&str], start_ms: u64, pace: u64) -> Vec<HeardWord> {
        ws.iter().enumerate().map(|(k, w)| HeardWord { word: normalize_word(w), end_ms: start_ms + pace * k as u64 }).collect()
    }

    #[test]
    fn repeated_words_on_this_and_the_next_slide_dont_pull_it_ahead() {
        const LIVE: &str = "Your name is holy your name is good\nYou are faithful";
        const NEXT: &str = "Your name is great forever";
        let mut f = LyricFollower::new(settings(1));
        f.set_slides(None, s(1, LIVE), Some(s(2, NEXT)), 0, SyncKind::Auto);
        let mut heard = timed(&["your", "name", "is"], 1000, 400);
        let up = f.hear_timed(&heard, 2000);
        assert_eq!(up.sung_word, Some(2), "the first 'your name is', not a later one");
        assert!(up.advance.is_none());
        heard.extend(timed(&["holy", "your"], 2200, 400));
        let up = f.hear_timed(&heard, 3000);
        assert_eq!(up.sung_word, Some(4));
        heard.extend(timed(&["name", "is", "good"], 3000, 400));
        let up = f.hear_timed(&heard, 4000);
        assert_eq!(up.sung_word, Some(7));
        assert!(up.advance.is_none(), "still 2 words before the end");
    }

    #[test]
    fn a_stray_word_from_the_end_of_the_slide_is_ignored() {
        let mut f = LyricFollower::new(settings(1));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        let mut heard = timed(&["amazing", "grace", "how"], 1000, 400);
        assert_eq!(f.hear_timed(&heard, 2000).sung_word, Some(2));
        // The speech engine "hears" the slide's last words — far more than 2 new words could reach.
        heard.extend(timed(&["wretch", "like", "me"], 2300, 300));
        let up = f.hear_timed(&heard, 3200);
        assert_eq!(up.sung_word, Some(2), "stays put");
        assert!(up.advance.is_none(), "no early slide change");
        // Then the singer really carries on: it follows.
        heard.extend(timed(&["sweet", "the", "sound"], 3300, 400));
        assert_eq!(f.hear_timed(&heard, 4500).sung_word, Some(5));
    }

    #[test]
    fn old_slides_last_line_does_not_move_the_new_slide_on() {
        // Owner: "quickly goes to the next slide after it has changed". The old slide's last line is still in
        // the transcript (re-heard with slightly different timings) and the new slide starts with the same line.
        const LIVE: &str = "We lift our hands to You\nHoly holy holy is the Lord God";
        const NEXT: &str = "Holy holy holy is the Lord God\nAlmighty";
        const AFTER: &str = "The earth is filled with His glory";
        let line = ["holy", "holy", "holy", "is", "the", "lord", "god"];
        let mut f = LyricFollower::new(settings(1));
        f.set_slides(None, s(1, LIVE), Some(s(2, NEXT)), 0, SyncKind::Auto);
        let mut heard = timed(&["we", "lift", "our", "hands", "to", "you"], 500, 400);
        heard.extend(timed(&line, 2900, 400));
        assert!(f.hear_timed(&heard, 5600).advance.is_some());
        // The operator changed it at 5.6 s as the singer finished — no previous-slide context.
        f.set_slides(None, s(2, NEXT), Some(s(3, AFTER)), 5600, SyncKind::Manual);
        // The next listen hears the same old line, its word ends placed a little later.
        let relisten = timed(&line, 3300, 380);
        let up = f.hear_timed(&relisten, 6000);
        assert_eq!(up.sung_word, None, "the lingering line isn't this slide's yet: {up:?}");
        assert!(up.advance.is_none(), "{up:?}");
        // Then they really sing it: it follows and changes at the end as usual.
        let mut now = relisten.clone();
        now.extend(timed(&line, 6200, 450));
        let up = f.hear_timed(&now, 9200);
        assert_eq!(up.sung_word, Some(6));
        now.extend(timed(&["almighty"], 9300, 450));
        assert!(f.hear_timed(&now, 9800).advance.is_some());
    }

    #[test]
    fn the_hint_for_the_speech_engine_is_only_words_already_sung() {
        let mut f = LyricFollower::new(settings(1));
        f.set_slides(Some(s(0, C)), s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        let heard = timed(&["amazing", "grace", "how", "sweet"], 500, 400);
        f.hear_timed(&heard, 2000);
        let p = f.prompt_text(40).to_lowercase();
        assert!(p.ends_with("amazing grace how sweet"), "{p}");
        for w in ["sound", "wretch", "lost", "found"] {
            assert!(!p.split_whitespace().any(|x| x == w), "upcoming word '{w}' in the hint: {p}");
        }
    }

    #[test]
    fn a_word_counts_once_two_listens_agree() {
        let mut ag = WordAgreement::default();
        let w = |t: &str, e: u64| HeardWord { word: t.into(), end_ms: e };
        // First listen: nothing confirmed yet.
        assert!(ag.confirm(&[w("amazing", 1000), w("grace", 1400), w("how", 1800)]).is_empty());
        // Second listen: "how" became "house" (a guess), a new word "sweet" appears.
        let c = ag.confirm(&[w("amazing", 1050), w("grace", 1420), w("house", 1900), w("sweet", 2300)]);
        assert_eq!(c.iter().map(|x| x.word.as_str()).collect::<Vec<_>>(), ["amazing", "grace"]);
        // Third: "how sweet" both agree with... only "sweet" now (house → how changed again).
        let c = ag.confirm(&[w("grace", 1400), w("how", 1850), w("sweet", 2250)]);
        assert_eq!(c.iter().map(|x| x.word.as_str()).collect::<Vec<_>>(), ["grace", "sweet"]);
    }

    #[test]
    fn a_slide_is_not_left_much_faster_than_it_can_be_sung() {
        let mut f = LyricFollower::new(settings(1));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        // Learns a pace of 500 ms per word on slide 1.
        let heard = timed(&words(A).iter().map(|x| x.as_str()).collect::<Vec<_>>(), 500, 500);
        assert!(f.hear_timed(&heard, 7000).advance.is_some());
        f.set_slides(Some(s(1, A)), s(2, B), Some(s(3, C)), 7000, SyncKind::Auto);
        // A burst of slide-2 words 1.5 s later (a misfire) is held back: 13 words at 500 ms need ~3.2 s.
        let mut h2 = heard.clone();
        h2.extend(timed(&words(B).iter().map(|x| x.as_str()).collect::<Vec<_>>(), 7100, 100));
        let up = f.hear_timed(&h2, 8500);
        if let Some(a) = up.advance {
            assert!(!a.allowed, "{a:?}");
            assert_eq!(a.blocked.as_deref(), Some("slide hasn't been up long enough"));
        }
    }

    #[test]
    fn ad_libs_and_sound_alike_words_still_follow() {
        // Lyrics as written; the singer adds "oh" / "yeah" and the speech engine spells words its own way.
        const LIVE: &str = "You're the King who reigns forever\nHoly is Your name (x2)";
        const NEXT: &str = "We lift our hands";
        let mut f = LyricFollower::new(settings(0));
        f.set_slides(None, s(1, LIVE), Some(s(2, NEXT)), 0, SyncKind::Auto);
        let heard = timed(&["oh", "your", "the", "king", "who", "rains", "forever", "yeah", "wholly", "is", "you're", "name"], 500, 400);
        let up = f.hear_timed(&heard, 6000);
        assert!(up.confidence >= 0.6, "{up:?}");
        assert!(up.sung_word >= Some(9), "followed to 'name' (the '(x2)' marker is skipped): {up:?}");
        assert!(up.advance.is_some(), "ready to move on at the end: {up:?}");
    }

    #[test]
    fn a_short_burst_of_another_slides_words_does_not_jump() {
        let mut f = LyricFollower::new(settings(3));
        f.set_song(song(&[(2, "Verse 2", B), (3, "Bridge", BRIDGE), (4, "Verse 3", C)]));
        f.set_slides(None, s(1, A), Some(s(2, B)), 0, SyncKind::Auto);
        f.hear(&words("Amazing grace how sweet the sound"), 1000);
        // The speech engine writes out the bridge for under 2.5 s (a guess over the guitar), then the live slide again.
        let wrong = words("My chains are gone I've been set free");
        for t in [1500, 1900, 2300, 2700, 3100] {
            assert!(f.hear(&wrong, t).jump.is_none(), "no jump at {t} ms");
        }
        let up = f.hear(&words("Amazing grace how sweet the sound that saved a wretch"), 3400);
        assert!(up.jump.is_none());
        assert_eq!(up.sung_word, Some(9));
    }
}
