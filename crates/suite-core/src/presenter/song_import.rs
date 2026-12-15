//! Song files → one [`ImportedSong`] → a song [`Presentation`].
//!
//! Every format is read into the same shape (title, sections, the order they're sung in, CCLI number,
//! writers, ©, key, BPM…); slides are then built from it with the chosen lines per slide, so the
//! review screen can re-split or re-order without reading the file again.
//!
//! * **SongSelect lyrics `.txt`** — title, section headings, then a footer. The footer layout has
//!   changed over the years, so each footer line is recognised by its pattern, never its position:
//!   newer files (2024+, the owner's real downloads) put the writers ("A, B, C") BEFORE `CCLI Song #`,
//!   older ones after it ("A | B | C"). The footer never reaches a slide.
//! * **ChordPro** — `{title}`, `{artist}`, `{key}`, `{tempo}`, `{time}`, `{ccli}`, `{copyright}`,
//!   `{start_of_verse: Verse 1}` / `{soc}` / `{comment: Bridge}` / plain headings, `{chorus}` (sing the
//!   chorus again). Chords are stripped from the lyrics but kept for a chord chart.
//! * **OpenLyrics XML** (OpenLP, …) — titles, authors, copyright, ccliNo, key, tempo, verseOrder,
//!   verses with `<br/>` line breaks and `<chord>`s.
//! * **ProPresenter 6 `.pro6`** — VERIFY (built from the format's known layout, no real file tested):
//!   CCLI attributes on the document, slide groups, each slide's PlainText (base64) or RTFData,
//!   arrangements. ProPresenter 7 `.pro` is a binary format and isn't read.
//! * Anything else: plain lyrics with headings, like the paste box.

use super::lyrics::{section_label, split_balanced};
use super::xmlish::{self, Node};
use super::{Arrangement, ChartSection, Presentation, PresentationKind, Slide, SongSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum SongFormat {
    SongSelect,
    ChordPro,
    OpenLyrics,
    ProPresenter6,
    PlanningCenter,
    #[default]
    Plain,
}

/// One section ("Verse 1"): its lines, "" = a slide break the file asked for.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SongSection {
    pub label: String,
    pub lines: Vec<String>,
    /// The same lines with chords ("[G]Amazing [D]grace"); empty when the song has no chords.
    pub chords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct ImportedSong {
    pub title: String,
    /// Each section once, in the order they first appear.
    pub sections: Vec<SongSection>,
    /// Section labels in the order they're sung (repeats included) — the file's order.
    pub arrangement: Vec<String>,
    /// Other named orders in the file (ProPresenter arrangements).
    pub arrangements: Vec<Arrangement>,
    pub ccli: Option<String>,
    pub authors: Vec<String>,
    pub copyright: String,
    /// The church's licence number printed in a SongSelect footer (`CCLI License # …`).
    pub license: Option<String>,
    pub key: Option<String>,
    pub bpm: Option<f32>,
    /// Time signature ("4/4"), ChordPro `{time}`.
    pub time: Option<String>,
    pub format: SongFormat,
}

/// Read a song file / pasted text. `fallback_title` (e.g. the file name) is used when the text has none.
pub fn parse_song(text: &str, fallback_title: &str) -> ImportedSong {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim_start_matches('\u{feff}');
    let head = text.chars().take(4000).collect::<String>().to_lowercase();
    let mut song = if head.trim_start().starts_with('<') && head.contains("<rvpresentationdocument") {
        pro6(text)
    } else if head.trim_start().starts_with('<') && head.contains("<song") {
        openlyrics(text)
    } else if is_chordpro(text) {
        chordpro(text)
    } else {
        songselect(text)
    };
    if song.title.trim().is_empty() {
        song.title = fallback_title.trim().to_string();
    }
    song
}

/// Slides from an imported song. Sections in file order; each block (between the file's own breaks)
/// is split evenly into slides of at most `max_lines`. A sung order that differs from the written
/// order (repeated choruses, ProPresenter / OpenLyrics orders) becomes the selected arrangement.
pub fn to_presentation(song: &ImportedSong, id: u32, max_lines: usize) -> Presentation {
    let mut slides: Vec<Slide> = vec![];
    for s in &song.sections {
        for block in s.lines.split(|l| l.is_empty()) {
            for chunk in split_balanced(block, max_lines.max(1)) {
                slides.push(Slide { id: slides.len() as u32 + 1, label: s.label.clone(), text: chunk.join("\n"), ..Default::default() });
            }
        }
    }
    let written: Vec<String> = song.sections.iter().map(|s| s.label.clone()).collect();
    let mut arrangements = vec![];
    let mut arrangement = None;
    if !song.arrangement.is_empty() && song.arrangement != written {
        let name = match song.format {
            SongFormat::OpenLyrics => "Verse order",
            SongFormat::ProPresenter6 => "Arrangement",
            _ => "From file",
        };
        arrangements.push(Arrangement { name: name.into(), sequence: song.arrangement.clone() });
        arrangement = Some(name.to_string());
    }
    for a in &song.arrangements {
        if !arrangements.iter().any(|x: &Arrangement| x.name == a.name) {
            arrangements.push(a.clone());
        }
    }
    Presentation {
        id,
        title: song.title.clone(),
        kind: PresentationKind::Song,
        ccli: song.ccli.clone().filter(|c| !c.is_empty()),
        slides,
        theme: "Default".into(),
        groups: vec![],
        arrangements,
        arrangement,
        library: String::new(),
        authors: song.authors.join(" | "),
        copyright: song.copyright.clone(),
        bpm: song.bpm,
        key: song.key.clone(),
        chart: song
            .sections
            .iter()
            .filter(|s| !s.chords.is_empty())
            .map(|s| ChartSection { label: s.label.clone(), lines: s.chords.clone() })
            .collect(),
        source: Some(SongSource { format: song.format, file: String::new(), imported_at: 0 }),
        shared: None,
    }
}

/// Is this a file a browser just downloaded from SongSelect? (For the Downloads watcher: a lyrics .txt
/// with the SongSelect footer, or a ChordPro chart carrying a `{ccli}` number.)
pub fn is_songselect_download(text: &str) -> bool {
    let low = text.to_lowercase();
    let footer = low.contains("ccli song") && (low.contains("songselect") || low.contains("ccli.com"));
    let chordpro_ccli = is_chordpro(text) && (low.contains("{ccli:") || low.contains("{ccli :") || low.contains("{ccli_song"));
    footer || chordpro_ccli
}

// ───────────────────────────────────────────── shared: building sections

/// Collects sections as the file is read. A section repeated with the same label and words (ChordPro
/// `{soc}` written out twice) is sung again, not added twice; same label, different words → "Chorus (2)".
#[derive(Default)]
struct Builder {
    sections: Vec<SongSection>,
    order: Vec<usize>,
    cur: Option<usize>,
}

impl Builder {
    fn start(&mut self, label: &str) {
        self.close();
        self.sections.push(SongSection { label: tidy_label(label.trim()), ..Default::default() });
        self.cur = Some(self.sections.len() - 1);
        self.order.push(self.sections.len() - 1);
    }
    fn line(&mut self, text: &str, chords: Option<&str>) {
        if self.cur.is_none() {
            self.start("Lyrics");
        }
        let s = &mut self.sections[self.cur.unwrap()];
        s.lines.push(text.to_string());
        s.chords.push(chords.unwrap_or(text).to_string());
    }
    fn brk(&mut self) {
        if let Some(i) = self.cur {
            let s = &mut self.sections[i];
            if s.lines.last().is_some_and(|l| !l.is_empty()) {
                s.lines.push(String::new());
                s.chords.push(String::new());
            }
        }
    }
    /// Sing an earlier section again (ChordPro `{chorus}`).
    fn repeat(&mut self, idx: usize) {
        self.close();
        self.order.push(idx);
    }
    /// Tidy the section just finished: trim breaks; if it repeats an earlier one, sing that instead.
    fn close(&mut self) {
        let Some(i) = self.cur.take() else { return };
        let s = &mut self.sections[i];
        while s.lines.last().is_some_and(|l| l.is_empty()) {
            s.lines.pop();
            s.chords.pop();
        }
        while s.lines.first().is_some_and(|l| l.is_empty()) {
            s.lines.remove(0);
            s.chords.remove(0);
        }
        let label = s.label.clone();
        let same = self.sections[..i].iter().position(|e| e.label.eq_ignore_ascii_case(&label) && (e.lines == self.sections[i].lines || self.sections[i].lines.is_empty()));
        if let Some(e) = same {
            // Same section again (or a bare "Chorus" heading = sing it again).
            self.sections.remove(i);
            if let Some(last) = self.order.last_mut() {
                *last = e;
            }
        } else if self.sections[i].lines.is_empty() {
            self.sections.remove(i);
            self.order.pop();
        } else if self.sections[..i].iter().any(|e| e.label.eq_ignore_ascii_case(&label)) {
            let mut n = 2;
            while self.sections.iter().any(|e| e.label.eq_ignore_ascii_case(&format!("{label} ({n})"))) {
                n += 1;
            }
            self.sections[i].label = format!("{label} ({n})");
        }
    }
    fn finish(mut self, song: &mut ImportedSong) {
        self.close();
        if self.sections.iter().all(|s| s.chords == s.lines) {
            for s in &mut self.sections {
                s.chords.clear();
            }
        }
        song.arrangement = self.order.iter().map(|&i| self.sections[i].label.clone()).collect();
        song.sections = self.sections;
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "VERSE 1" → "Verse 1", "PRE-CHORUS" → "Pre-Chorus" (so groups get their usual colours).
fn tidy_label(l: &str) -> String {
    if l.chars().any(|c| c.is_lowercase()) {
        return l.to_string();
    }
    l.split(' ')
        .map(|w| w.split('-').map(|p| capitalise(&p.to_lowercase())).collect::<Vec<_>>().join("-"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// "Chris Tomlin | John Newton" or "Ben Fielding, Brooke Ligertwood" → names.
fn split_authors(line: &str) -> Vec<String> {
    let l = line.trim();
    let l = ["words and music by", "words & music by", "written by", "by "]
        .iter()
        .find_map(|p| l.to_lowercase().starts_with(p).then(|| l[p.len()..].trim()))
        .unwrap_or(l);
    let sep = if l.contains('|') { '|' } else { ',' };
    l.split(sep).map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn parse_bpm(s: &str) -> Option<f32> {
    let n: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.parse::<f32>().ok().filter(|b| (20.0..=300.0).contains(b))
}

// ───────────────────────────────────────────── SongSelect / plain text

#[derive(Debug, PartialEq)]
enum FooterLine {
    SongNumber(String),
    License(String),
    Copyright,
    Terms,
    Other,
}

fn footer_kind(line: &str) -> FooterLine {
    let t = line.trim();
    let low = t.to_lowercase();
    let squashed = low.replace(['-', ' '], "");
    if squashed.starts_with("cclisong") {
        FooterLine::SongNumber(digits(t))
    } else if squashed.starts_with("cclilicense") || squashed.starts_with("cclilicence") {
        FooterLine::License(digits(t))
    } else if t.starts_with('©') || low.starts_with("copyright") || low.starts_with("(c)") || low.starts_with("public domain") {
        FooterLine::Copyright
    } else if low.contains("songselect") || low.contains("www.ccli.com") || low.starts_with("for use solely") || low.starts_with("all rights reserved") || low.starts_with("note:") {
        FooterLine::Terms
    } else {
        FooterLine::Other
    }
}

fn songselect(text: &str) -> ImportedSong {
    let lines: Vec<&str> = text.lines().collect();
    let mut song = ImportedSong::default();
    // Footer = trailing paragraph(s) carrying CCLI / © / terms lines.
    let mut end = lines.iter().rposition(|l| !l.trim().is_empty()).map(|i| i + 1).unwrap_or(0);
    let mut footer: Vec<&str> = vec![];
    loop {
        let start = lines[..end].iter().rposition(|l| l.trim().is_empty()).map(|i| i + 1).unwrap_or(0);
        let para = &lines[start..end];
        let markers = para.iter().filter(|l| footer_kind(l) != FooterLine::Other).count();
        // The last paragraph must carry a marker; an earlier one only joins if it is ALL footer lines.
        let take = if footer.is_empty() { markers > 0 } else { markers == para.len() };
        if !take || start == 0 {
            break;
        }
        footer.splice(0..0, para.iter().copied());
        end = lines[..start].iter().rposition(|l| !l.trim().is_empty()).map(|i| i + 1).unwrap_or(0);
    }
    let mut copyright: Vec<String> = vec![];
    for l in &footer {
        match footer_kind(l) {
            FooterLine::SongNumber(n) => song.ccli = Some(n).filter(|n| !n.is_empty()),
            FooterLine::License(n) => song.license = Some(n).filter(|n| !n.is_empty()),
            FooterLine::Copyright => copyright.push(l.trim().to_string()),
            FooterLine::Terms => {}
            // Before the © line: the writers (either layout). After it: publisher lines continuing the ©.
            FooterLine::Other if copyright.is_empty() => song.authors.extend(split_authors(l)),
            FooterLine::Other => copyright.push(l.trim().to_string()),
        }
    }
    song.copyright = copyright.join(" ");
    song.format = if footer.is_empty() { SongFormat::Plain } else { SongFormat::SongSelect };

    let body = &lines[..end];
    // Title: the first line, when it isn't a heading and is followed by a blank line or a heading.
    let mut start = 0;
    if let Some(first) = body.iter().position(|l| !l.trim().is_empty()) {
        let cand = body[first].trim();
        let next = body.get(first + 1).map(|l| l.trim()).unwrap_or("");
        if section_label(cand).is_none() && (next.is_empty() || section_label(next).is_some()) && body.len() > first + 1 {
            song.title = cand.to_string();
            start = first + 1;
        }
    }
    let mut b = Builder::default();
    for l in &body[start..] {
        if let Some(label) = section_label(l) {
            b.start(&label);
        } else if l.trim().is_empty() {
            b.brk();
        } else {
            b.line(l.trim(), None);
        }
    }
    b.finish(&mut song);
    song
}

// ───────────────────────────────────────────── ChordPro

fn is_chordpro(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim().to_lowercase();
        t.starts_with('{')
            && t.ends_with('}')
            && ["{title", "{t:", "{start_of", "{so", "{c:", "{comment", "{ccli", "{key", "{artist", "{tempo"].iter().any(|p| t.starts_with(p))
    })
}

/// Remove `[G]`, `[D/F#]` chords; a line that was only chords becomes empty.
fn strip_chords(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0;
    for c in line.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn chordpro(text: &str) -> ImportedSong {
    let mut song = ImportedSong { format: SongFormat::ChordPro, ..Default::default() };
    let mut copyright: Vec<String> = vec![];
    let mut b = Builder::default();
    let mut in_tab = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue; // ChordPro comment
        }
        if line.starts_with('{') && line.ends_with('}') {
            let inner = &line[1..line.len() - 1];
            let (mut key, mut val) = match inner.split_once(':') {
                Some((k, v)) => (k.trim().to_lowercase(), v.trim().to_string()),
                None => (inner.trim().to_lowercase(), String::new()),
            };
            if key == "meta" {
                // {meta: key E}
                let (k, v) = val.split_once(' ').map(|(k, v)| (k.to_lowercase(), v.trim().to_string())).unwrap_or((val.to_lowercase(), String::new()));
                key = k;
                val = v;
            }
            match key.as_str() {
                "title" | "t" => song.title = val,
                "ccli" | "ccli_song" | "ccli_number" | "ccli_song_number" => song.ccli = Some(digits(&val)).filter(|n| !n.is_empty()),
                "ccli_license" | "ccli_licence" => song.license = Some(digits(&val)).filter(|n| !n.is_empty()),
                "artist" | "composer" | "lyricist" | "author" | "subtitle" | "st" if !val.is_empty() => {
                    for a in split_authors(&val) {
                        if !song.authors.contains(&a) {
                            song.authors.push(a);
                        }
                    }
                }
                "copyright" | "footer" if !val.is_empty() => copyright.push(val),
                "key" if !val.is_empty() => song.key = Some(val),
                "tempo" | "bpm" => song.bpm = parse_bpm(&val),
                "time" if !val.is_empty() => song.time = Some(val),
                "start_of_tab" | "sot" | "start_of_grid" | "sog" => in_tab = true,
                "end_of_tab" | "eot" | "end_of_grid" | "eog" => in_tab = false,
                k if k.starts_with("start_of_") || matches!(k, "soc" | "sov" | "sob") => {
                    let kind = match k {
                        "soc" => "chorus",
                        "sov" => "verse",
                        "sob" => "bridge",
                        _ => k.trim_start_matches("start_of_"),
                    };
                    b.start(&if val.is_empty() { capitalise(kind) } else { val });
                }
                k if k.starts_with("end_of_") || matches!(k, "eoc" | "eov" | "eob") => b.brk(),
                // {chorus} = sing the last chorus again.
                "chorus" => {
                    if let Some(i) = b.sections.iter().rposition(|s| s.label.to_lowercase().starts_with("chorus")) {
                        b.repeat(i);
                    }
                }
                // Comments are usually section names ("Verse 2", "Chorus x2").
                "comment" | "c" | "comment_italic" | "ci" | "comment_box" | "cb" | "highlight" if section_label(&val).is_some() => b.start(&val),
                _ => {}
            }
            continue;
        }
        if in_tab {
            continue;
        }
        // In ChordPro, [brackets] are chords, so only bare headings ("Verse 2") start a section.
        if let Some(label) = section_label(line).filter(|_| !line.starts_with('[')) {
            b.start(&label);
            continue;
        }
        let plain = strip_chords(raw);
        if plain.is_empty() {
            if raw.trim().is_empty() {
                b.brk();
            }
            continue; // a chord-only line
        }
        b.line(&plain, Some(line));
    }
    song.copyright = copyright.join(" ");
    b.finish(&mut song);
    song
}

// ───────────────────────────────────────────── OpenLyrics

/// "v1" → "Verse 1", "c" → "Chorus", "p2" → "Pre-Chorus 2", "b" → "Bridge", "e" → "Ending".
fn openlyrics_label(name: &str) -> String {
    let n = name.trim();
    let split = n.find(|c: char| c.is_ascii_digit()).unwrap_or(n.len());
    let (kind, num) = (&n[..split], &n[split..]);
    let word = match kind.to_lowercase().as_str() {
        "v" => "Verse",
        "c" => "Chorus",
        "p" => "Pre-Chorus",
        "b" => "Bridge",
        "e" => "Ending",
        "i" => "Intro",
        "o" => "Outro",
        "t" => "Tag",
        _ => return tidy_label(&capitalise(n)),
    };
    if num.is_empty() {
        word.to_string()
    } else {
        format!("{word} {num}")
    }
}

/// One `<lines>` element → (lyric lines, chord lines). Line breaks are `<br/>` only; source
/// whitespace is collapsed.
fn openlyrics_lines(n: &Node) -> (Vec<String>, Vec<String>) {
    let mut lines = vec![String::new()];
    let mut chords = vec![String::new()];
    fn walk(n: &Node, lines: &mut Vec<String>, chords: &mut Vec<String>) {
        for c in &n.children {
            match c {
                xmlish::Child::Text(raw) => {
                    let t = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if t.is_empty() {
                        continue;
                    }
                    // Source whitespace before the text separates it from what came before.
                    let space = raw.starts_with(char::is_whitespace);
                    for s in [lines.last_mut().unwrap(), chords.last_mut().unwrap()] {
                        if space && !s.is_empty() && !s.ends_with(' ') {
                            s.push(' ');
                        }
                        s.push_str(&t);
                        if raw.ends_with(char::is_whitespace) {
                            s.push(' ');
                        }
                    }
                }
                xmlish::Child::El(e) if e.is("br") => {
                    lines.push(String::new());
                    chords.push(String::new());
                }
                xmlish::Child::El(e) if e.is("chord") => {
                    let name = e.attr("name").map(str::to_string).unwrap_or_else(|| {
                        let root = e.attr("root").unwrap_or("");
                        let structure = e.attr("structure").unwrap_or("");
                        let bass = e.attr("bass").map(|b| format!("/{b}")).unwrap_or_default();
                        format!("{root}{}{bass}", if structure.starts_with('m') && !structure.starts_with("maj") { "m" } else { "" })
                    });
                    if !name.is_empty() {
                        chords.last_mut().unwrap().push_str(&format!("[{name}]"));
                    }
                    walk(e, lines, chords);
                }
                xmlish::Child::El(e) if e.is("comment") => {}
                xmlish::Child::El(e) => walk(e, lines, chords),
            }
        }
    }
    walk(n, &mut lines, &mut chords);
    let keep: Vec<usize> = (0..lines.len()).filter(|&i| !lines[i].trim().is_empty()).collect();
    (keep.iter().map(|&i| lines[i].trim().to_string()).collect(), keep.iter().map(|&i| chords[i].trim().to_string()).collect())
}

fn openlyrics(text: &str) -> ImportedSong {
    let doc = xmlish::parse(text);
    let mut song = ImportedSong { format: SongFormat::OpenLyrics, ..Default::default() };
    let Some(root) = doc.find("song") else { return song };
    let props = root.find("properties");
    let get = |name: &str| props.and_then(|p| p.find(name)).map(|n| n.text().trim().to_string()).filter(|t| !t.is_empty());
    song.title = props.and_then(|p| p.find("titles")).and_then(|t| t.elements().find(|e| e.is("title"))).map(|t| t.text().trim().to_string()).unwrap_or_default();
    if let Some(a) = props.and_then(|p| p.find("authors")) {
        for au in a.elements().filter(|e| e.is("author")) {
            let name = au.text().trim().to_string();
            if !name.is_empty() && !song.authors.contains(&name) {
                song.authors.push(name);
            }
        }
    }
    song.copyright = get("copyright").map(|c| if c.starts_with('©') { c } else { format!("© {c}") }).unwrap_or_default();
    song.ccli = get("ccliNo").map(|c| digits(&c)).filter(|c| !c.is_empty());
    song.key = get("key");
    song.bpm = props.and_then(|p| p.find("tempo")).filter(|t| t.attr("type").is_none_or(|ty| ty.eq_ignore_ascii_case("bpm"))).and_then(|t| parse_bpm(&t.text()));
    let order = get("verseOrder");

    let mut b = Builder::default();
    let mut names: Vec<(String, String)> = vec![]; // OpenLyrics name → our label
    let mut verses = vec![];
    if let Some(l) = root.find("lyrics") {
        l.find_all("verse", &mut verses);
    }
    let mut first_lang: Option<String> = None;
    for v in verses {
        // Several languages: keep the first one.
        if let Some(lang) = v.attr("lang") {
            match &first_lang {
                None => first_lang = Some(lang.to_string()),
                Some(f) if f != lang => continue,
                _ => {}
            }
        }
        let name = v.attr("name").unwrap_or("v").to_string();
        if names.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            continue;
        }
        b.start(&openlyrics_label(&name));
        for ls in v.elements().filter(|e| e.is("lines")) {
            let (lines, chords) = openlyrics_lines(ls);
            for (l, c) in lines.iter().zip(&chords) {
                b.line(l, Some(c));
            }
            b.brk();
        }
        names.push((name, b.sections.last().map(|s| s.label.clone()).unwrap_or_default()));
    }
    b.finish(&mut song);
    if let Some(order) = order {
        let seq: Vec<String> = order
            .split_whitespace()
            .filter_map(|n| names.iter().find(|(name, _)| name.eq_ignore_ascii_case(n)).map(|(_, l)| l.clone()))
            .filter(|l| song.sections.iter().any(|s| &s.label == l))
            .collect();
        if !seq.is_empty() {
            song.arrangement = seq;
        }
    }
    song
}

// ───────────────────────────────────────────── ProPresenter 6 (VERIFY)

/// A slide's words: the PlainText (base64 UTF-8) of its first text box, else its RTFData.
fn pro6_slide_text(slide: &Node) -> String {
    let mut boxes = vec![];
    slide.find_all("RVTextElement", &mut boxes);
    for tb in boxes {
        let mut strings = vec![];
        tb.find_all("NSString", &mut strings);
        let field = |name: &str| strings.iter().find(|s| s.attr("rvXMLIvarName").is_some_and(|v| v.eq_ignore_ascii_case(name))).map(|s| s.text());
        let decode = |b64: String| xmlish::base64_decode(b64.trim()).map(|b| String::from_utf8_lossy(&b).into_owned());
        let text = field("PlainText")
            .and_then(decode)
            .or_else(|| field("RTFData").and_then(decode).map(|r| xmlish::rtf_to_text(&r)))
            .or_else(|| tb.attr("RTFData").and_then(|r| decode(r.to_string())).map(|r| xmlish::rtf_to_text(&r)))
            .unwrap_or_default();
        if !text.trim().is_empty() {
            return text;
        }
    }
    String::new()
}

fn pro6(text: &str) -> ImportedSong {
    let doc = xmlish::parse(text);
    let mut song = ImportedSong { format: SongFormat::ProPresenter6, ..Default::default() };
    let Some(root) = doc.find("RVPresentationDocument") else { return song };
    let a = |k: &str| root.attr(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    song.title = a("CCLISongTitle").unwrap_or_default();
    song.authors = a("CCLIAuthor").map(|v| split_authors(&v)).unwrap_or_default();
    song.ccli = a("CCLISongNumber").map(|v| digits(&v)).filter(|v| !v.is_empty());
    let year = a("CCLICopyrightYear").or_else(|| a("CCLICopyrightDate")).unwrap_or_default();
    let publisher = a("CCLIPublisher").unwrap_or_default();
    if !year.is_empty() || !publisher.is_empty() {
        song.copyright = format!("© {year} {publisher}").split_whitespace().collect::<Vec<_>>().join(" ");
    }

    let mut groups = vec![];
    root.find_all("RVSlideGrouping", &mut groups);
    let mut b = Builder::default();
    let mut ids: Vec<(String, usize)> = vec![]; // group uuid → its place in the written order
    for g in groups {
        let label = g.attr("name").filter(|n| !n.trim().is_empty()).unwrap_or("Slide");
        let before = b.order.len();
        b.start(label);
        let mut slides = vec![];
        g.find_all("RVDisplaySlide", &mut slides);
        for s in slides {
            let t = pro6_slide_text(s);
            for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
                b.line(l, None);
            }
            b.brk();
        }
        b.close(); // settles this group's label (a group with no words is dropped)
        if let (Some(id), true) = (g.attr("uuid"), b.order.len() > before) {
            ids.push((id.to_string(), b.order.len() - 1));
        }
    }
    b.finish(&mut song);
    let written = song.arrangement.clone();
    // Arrangements: lists of group uuids. The selected one is the song's order; others are kept by name.
    let label_of = |uuid: &str, _: &ImportedSong| -> Option<String> {
        let (_, pos) = ids.iter().find(|(u, _)| u == uuid)?;
        written.get(*pos).cloned()
    };
    let selected = a("selectedArrangementID");
    let mut arrs = vec![];
    root.find_all("RVSongArrangement", &mut arrs);
    for ar in arrs {
        let mut idn = vec![];
        ar.find_all("NSString", &mut idn);
        let seq: Vec<String> = idn.iter().filter_map(|n| label_of(n.text().trim(), &song)).collect();
        if seq.is_empty() {
            continue;
        }
        let name = ar.attr("name").unwrap_or("Arrangement").to_string();
        if selected.as_deref() == ar.attr("uuid") {
            song.arrangement = seq;
        } else {
            song.arrangements.push(Arrangement { name, sequence: seq });
        }
    }
    song
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEAUTIFUL_NAME: &str = include_str!("../../tests/data/What_A_Beautiful_Name-lyrics.txt");
    const HOLY_FOREVER: &str = include_str!("../../tests/data/Holy_Forever_Christmas-lyrics.txt");
    const GOODNESS: &str = include_str!("../../tests/data/Goodness_Of_God-lyrics.txt");

    fn labels(s: &ImportedSong) -> Vec<&str> {
        s.sections.iter().map(|x| x.label.as_str()).collect()
    }

    /// The owner's real SongSelect downloads (Dec 2026): writers BEFORE "CCLI Song #", comma separated,
    /// "CCLI Song #7068424" without a space, the licence number last with no newline.
    #[test]
    fn real_songselect_what_a_beautiful_name() {
        let s = parse_song(BEAUTIFUL_NAME, "file");
        assert_eq!(s.format, SongFormat::SongSelect);
        assert_eq!(s.title, "What A Beautiful Name");
        assert_eq!(s.ccli.as_deref(), Some("7068424"));
        assert_eq!(s.license.as_deref(), Some("7654321"));
        assert_eq!(s.authors, vec!["Ben Fielding", "Brooke Ligertwood"]);
        assert_eq!(s.copyright, "© 2016 Hillsong Music Publishing Australia");
        assert_eq!(labels(&s), vec!["Verse 1", "Chorus 1", "Verse 2", "Chorus 2", "Bridge 1", "Bridge 2", "Chorus 3", "Ending"]);
        assert_eq!(s.arrangement, labels(&s));
        let p = to_presentation(&s, 9, 4);
        assert!(p.slides.iter().all(|sl| sl.text.lines().count() <= 4 && !sl.text.contains("CCLI") && !sl.text.contains("Fielding")));
        // Chorus 2 has 9 lines → 3 + 3 + 3.
        let c2: Vec<usize> = p.slides.iter().filter(|x| x.label == "Chorus 2").map(|x| x.text.lines().count()).collect();
        assert_eq!(c2, vec![3, 3, 3]);
        assert!(p.arrangement.is_none(), "SongSelect order = written order");
        assert_eq!(p.authors, "Ben Fielding | Brooke Ligertwood");
        assert_eq!(p.source.as_ref().unwrap().format, SongFormat::SongSelect);
    }

    #[test]
    fn real_songselect_holy_forever_and_goodness() {
        let s = parse_song(HOLY_FOREVER, "file");
        assert_eq!(s.title, "Holy Forever (Christmas)");
        assert_eq!(s.ccli.as_deref(), Some("7249209"));
        assert_eq!(s.authors.len(), 6);
        assert_eq!(s.authors[5], "Phil Wickham");
        assert!(s.copyright.starts_with("© 2024 Brian and Jenn Publishing;") && s.copyright.ends_with("Bethel Music Publishing"));
        assert_eq!(labels(&s), vec!["Verse 1", "Pre-Chorus", "Chorus 1", "Verse 2", "Chorus 2", "Ending"]);
        assert_eq!(s.sections[1].lines[0], "(Jesus) Pre-Chorus placeholder line 1 light");

        let g = parse_song(GOODNESS, "file");
        assert_eq!(g.title, "Goodness Of God");
        assert_eq!(g.ccli.as_deref(), Some("7117726"));
        assert_eq!(g.authors, vec!["Ben Fielding", "Brian Johnson", "Ed Cash", "Jason Ingram", "Jenn Johnson"]);
        assert_eq!(labels(&g), vec!["Verse 1", "Chorus", "Verse 2", "Bridge"]);
        assert!(g.sections[3].lines.contains(&"It’s Bridge placeholder line 2 faith".to_string()), "curly apostrophes kept");
        let p = to_presentation(&g, 1, 4);
        let bridge: Vec<usize> = p.slides.iter().filter(|x| x.label == "Bridge").map(|x| x.text.lines().count()).collect();
        assert_eq!(bridge, vec![3, 3, 3], "no line stranded on its own slide");
        assert!(is_songselect_download(GOODNESS) && is_songselect_download(BEAUTIFUL_NAME));
    }

    /// Older SongSelect layout: CCLI # first, writers "A | B" after it, ©, admin line, terms, licence.
    #[test]
    fn older_songselect_footer() {
        let t = "Amazing Grace (My Chains Are Gone)\n\nVerse 1\nAmazing grace how sweet the sound\nThat saved a wretch like me\n\nChorus 1\nMy chains are gone\n\nCCLI Song # 4768151\nChris Tomlin | John Newton | Louie Giglio\n© 2006 sixsteps Music (ASCAP) worshiptogether.com songs (ASCAP)\n(Admin. by Capitol CMG Publishing)\nFor use solely with the SongSelect® Terms of Use. All rights reserved. www.ccli.com\nCCLI License # 1234567\n";
        let s = parse_song(t, "file");
        assert_eq!(s.ccli.as_deref(), Some("4768151"));
        assert_eq!(s.license.as_deref(), Some("1234567"));
        assert_eq!(s.authors, vec!["Chris Tomlin", "John Newton", "Louie Giglio"]);
        assert!(s.copyright.starts_with("© 2006 sixsteps") && s.copyright.ends_with("(Admin. by Capitol CMG Publishing)"));
        assert_eq!(labels(&s), vec!["Verse 1", "Chorus 1"]);
    }

    #[test]
    fn plain_lyrics_keep_breaks_and_use_file_name() {
        let s = parse_song("Verse 1\nline one\nline two\n\nline three\n\nChorus\nla la", "My Song");
        assert_eq!(s.format, SongFormat::Plain);
        assert_eq!(s.title, "My Song");
        assert_eq!(s.sections[0].lines, vec!["line one", "line two", "", "line three"]);
        let p = to_presentation(&s, 1, 4);
        let texts: Vec<&str> = p.slides.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, vec!["line one\nline two", "line three", "la la"]);
        assert!(!is_songselect_download("Verse 1\nla la"));
    }

    #[test]
    fn chordpro_metadata_chords_and_repeats() {
        let cp = "{title: Way Maker}\n{artist: Sinach}\n{ccli: 7115744}\n{copyright: 2016 Integrity Music}\n{key: E}\n{tempo: 68}\n{time: 6/8}\n\n{start_of_verse: Verse 1}\n[E]You are here, [B]moving in our [C#m]midst\n[A]\n[E]I worship You\n{end_of_verse}\n\n{soc}\nWay [E]maker, miracle [B]worker\n{eoc}\n{start_of_verse: Verse 2}\nYou are here, touching every heart\n{end_of_verse}\n{chorus}\n{c: Bridge}\nEven when I don't see it\n";
        let s = parse_song(cp, "file");
        assert_eq!(s.format, SongFormat::ChordPro);
        assert_eq!((s.title.as_str(), s.ccli.as_deref(), s.key.as_deref(), s.bpm, s.time.as_deref()), ("Way Maker", Some("7115744"), Some("E"), Some(68.0), Some("6/8")));
        assert_eq!(s.authors, vec!["Sinach"]);
        assert_eq!(labels(&s), vec!["Verse 1", "Chorus", "Verse 2", "Bridge"]);
        assert_eq!(s.arrangement, vec!["Verse 1", "Chorus", "Verse 2", "Chorus", "Bridge"]);
        assert_eq!(s.sections[0].lines, vec!["You are here, moving in our midst", "I worship You"]);
        assert_eq!(s.sections[0].chords[0], "[E]You are here, [B]moving in our [C#m]midst");
        let p = to_presentation(&s, 1, 4);
        assert_eq!(p.bpm, Some(68.0));
        assert_eq!(p.key.as_deref(), Some("E"));
        assert_eq!(p.arrangement.as_deref(), Some("From file"));
        assert_eq!(p.arrangements[0].sequence.len(), 5);
        assert!(p.slides.iter().all(|x| !x.text.contains('[')));
        assert_eq!(p.chart[1].lines, vec!["Way [E]maker, miracle [B]worker"]);
        assert!(is_songselect_download(cp));
    }

    #[test]
    fn chordpro_written_out_chorus_twice_is_one_section() {
        let cp = "{title: X}\n{soc}\nLa la\n{eoc}\n{sov: Verse 2}\nWords\n{eov}\n{soc}\nLa la\n{eoc}\n{soc}\nDifferent words\n{eoc}\n";
        let s = parse_song(cp, "f");
        assert_eq!(labels(&s), vec!["Chorus", "Verse 2", "Chorus (2)"]);
        assert_eq!(s.arrangement, vec!["Chorus", "Verse 2", "Chorus", "Chorus (2)"]);
        assert!(s.sections.iter().all(|x| x.chords.is_empty()), "no chords → no chart");
    }

    #[test]
    fn openlyrics_file() {
        let x = r#"<?xml version="1.0" encoding="UTF-8"?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.8" createdIn="OpenLP 2.4">
  <properties>
    <titles><title>Amazing Grace</title><title lang="es">Sublime Gracia</title></titles>
    <authors><author>John Newton</author></authors>
    <copyright>Public Domain</copyright>
    <ccliNo>22025</ccliNo>
    <key>G</key>
    <tempo type="bpm">72</tempo>
    <verseOrder>v1 c v2 c</verseOrder>
  </properties>
  <lyrics>
    <verse name="v1">
      <lines><chord name="G"/>Amazing grace how <chord name="C"/>sweet the sound<br/>That saved a wretch like me</lines>
      <lines>I once was lost<br/>but now am found</lines>
    </verse>
    <verse name="c"><lines>My chains are gone<br/><comment>repeat</comment>I've been set free</lines></verse>
    <verse name="v2"><lines>'Twas grace that taught &amp; grace relieved</lines></verse>
  </lyrics>
</song>"#;
        let s = parse_song(x, "f");
        assert_eq!(s.format, SongFormat::OpenLyrics);
        assert_eq!((s.title.as_str(), s.ccli.as_deref(), s.key.as_deref(), s.bpm), ("Amazing Grace", Some("22025"), Some("G"), Some(72.0)));
        assert_eq!(s.copyright, "© Public Domain");
        assert_eq!(labels(&s), vec!["Verse 1", "Chorus", "Verse 2"]);
        assert_eq!(s.arrangement, vec!["Verse 1", "Chorus", "Verse 2", "Chorus"]);
        assert_eq!(s.sections[0].lines, vec!["Amazing grace how sweet the sound", "That saved a wretch like me", "", "I once was lost", "but now am found"]);
        assert_eq!(s.sections[0].chords[0], "[G]Amazing grace how [C]sweet the sound");
        assert_eq!(s.sections[2].lines, vec!["'Twas grace that taught & grace relieved"]);
        let p = to_presentation(&s, 1, 4);
        assert_eq!(p.slides.len(), 4, "the file's two <lines> blocks stay two slides");
        assert_eq!(p.arrangement.as_deref(), Some("Verse order"));
    }

    #[test]
    fn propresenter6_file() {
        let b64 = |s: &str| {
            // tiny encoder for the test
            const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let b = s.as_bytes();
            let mut o = String::new();
            for ch in b.chunks(3) {
                let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
                for i in 0..4 {
                    o.push(if i <= ch.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
                }
            }
            o
        };
        let rtf = r"{\rtf1\ansi{\fonttbl\f0 Arial;}\f0 My chains are gone\par I\'92ve been set free}";
        let x = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<RVPresentationDocument height="1080" width="1920" CCLISongTitle="Amazing Grace (My Chains Are Gone)" CCLIAuthor="Chris Tomlin, Louie Giglio" CCLIPublisher="sixsteps Music" CCLICopyrightYear="2006" CCLISongNumber="4768151" selectedArrangementID="A1">
  <array rvXMLIvarName="groups">
    <RVSlideGrouping name="Verse 1" uuid="G1" color="0 0 1 1">
      <array rvXMLIvarName="slides">
        <RVDisplaySlide><array rvXMLIvarName="displayElements"><RVTextElement><NSString rvXMLIvarName="PlainText">{}</NSString></RVTextElement></array></RVDisplaySlide>
        <RVDisplaySlide><array rvXMLIvarName="displayElements"><RVTextElement><NSString rvXMLIvarName="PlainText">{}</NSString></RVTextElement></array></RVDisplaySlide>
      </array>
    </RVSlideGrouping>
    <RVSlideGrouping name="Chorus" uuid="G2">
      <array rvXMLIvarName="slides">
        <RVDisplaySlide><array rvXMLIvarName="displayElements"><RVTextElement><NSString rvXMLIvarName="RTFData">{}</NSString></RVTextElement></array></RVDisplaySlide>
      </array>
    </RVSlideGrouping>
  </array>
  <array rvXMLIvarName="arrangements">
    <RVSongArrangement name="Sunday" uuid="A1"><array rvXMLIvarName="groupIDs"><NSString>G1</NSString><NSString>G2</NSString><NSString>G2</NSString></array></RVSongArrangement>
    <RVSongArrangement name="Short" uuid="A2"><array rvXMLIvarName="groupIDs"><NSString>G2</NSString></array></RVSongArrangement>
  </array>
</RVPresentationDocument>"#,
            b64("Amazing grace how sweet the sound\nThat saved a wretch like me"),
            b64("I once was lost"),
            b64(rtf)
        );
        let s = parse_song(&x, "f");
        assert_eq!(s.format, SongFormat::ProPresenter6);
        assert_eq!(s.title, "Amazing Grace (My Chains Are Gone)");
        assert_eq!((s.ccli.as_deref(), s.copyright.as_str()), (Some("4768151"), "© 2006 sixsteps Music"));
        assert_eq!(s.authors, vec!["Chris Tomlin", "Louie Giglio"]);
        assert_eq!(s.sections[0].lines, vec!["Amazing grace how sweet the sound", "That saved a wretch like me", "", "I once was lost"]);
        assert_eq!(s.sections[1].lines, vec!["My chains are gone", "I’ve been set free"]);
        assert_eq!(s.arrangement, vec!["Verse 1", "Chorus", "Chorus"]);
        assert_eq!(s.arrangements[0].name, "Short");
        let p = to_presentation(&s, 1, 4);
        assert_eq!(p.slides.len(), 3, "each ProPresenter slide stays a slide");
        assert_eq!(p.arrangements.len(), 2);
    }
}
