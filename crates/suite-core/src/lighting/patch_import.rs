//! Patch import from a spreadsheet export (Lightkey first, but any CSV / TSV / semicolon file).
//!
//! 1. [`parse_patch`] finds the delimiter and the header row, maps columns through aliases and reads
//!    each fixture row (addresses like `1.001`, `1/1`, `2:17` or absolute `529` = universe 2 ch 17).
//! 2. [`match_row`] finds a profile: exact manufacturer + model (+ mode by name or channel count), then
//!    fuzzy, against the bundled library and the show's own profiles. Nothing found = "needs profile":
//!    the fixture is still imported with a placeholder of the file's footprint so its addresses stay reserved.
//! 3. [`preview`] puts it together with address overlaps (inside the file and with the current patch).
//!
//! The library itself is never read here: the UI passes a flat [`Candidate`] list.

use crate::show::Show;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum ImportField {
    Name,
    Manufacturer,
    Model,
    Mode,
    Universe,
    Address,
    Channels,
    Group,
    /// How many identical fixtures the line stands for (Lightkey "Count"), packed one after another.
    Count,
    /// Position on the other program's stage plan (Lightkey "Position X / Y").
    PosX,
    PosY,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ImportColumn {
    pub header: String,
    pub field: Option<ImportField>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ImportRow {
    /// 1-based line in the file.
    pub line: usize,
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub mode: String,
    pub universe: Option<u16>,
    pub address: Option<u16>,
    /// Footprint from the file (a channels column, or "13ch" in the mode).
    pub channels: Option<u16>,
    pub group: String,
    /// Stage-plan position from the file (any units; the UI scales them onto the stage).
    pub x: Option<f32>,
    pub y: Option<f32>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParsedPatch {
    /// "comma" | "tab" | "semicolon"
    pub delimiter: String,
    pub header_line: usize,
    pub columns: Vec<ImportColumn>,
    pub rows: Vec<ImportRow>,
    /// Lines that weren't fixtures (blank model, totals…), with the reason.
    pub skipped: Vec<(usize, String)>,
    pub notes: Vec<String>,
}

/// One fixture mode the matcher may pick. `key` is handed back untouched (library position or profile id).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Candidate {
    pub key: String,
    pub manufacturer: String,
    pub model: String,
    pub mode: String,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MatchKind {
    /// Manufacturer and model are the same; the mode matched by name or channel count.
    Exact,
    /// Similar name — check it.
    Fuzzy,
    /// Not found: imported with a placeholder profile.
    NeedsProfile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum MatchSource {
    Library,
    /// A profile already in the show (the owner's own, e.g. MDAC).
    Show,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RowMatch {
    pub kind: MatchKind,
    pub source: Option<MatchSource>,
    pub key: Option<String>,
    /// What was matched, for the preview ("American DJ COB Cannon Wash · 4-channel").
    pub label: String,
    pub score: f32,
    pub footprint: u16,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PreviewRow {
    pub row: ImportRow,
    pub matched: RowMatch,
    pub universe: u16,
    pub address: u16,
    /// The file had no address: the next free one (after the rows before it) was picked.
    pub address_assigned: bool,
    /// Other rows of the file this one overlaps (their names).
    pub overlaps_file: Vec<String>,
    /// Fixtures already in the patch it overlaps (only matters when merging).
    pub overlaps_patch: Vec<String>,
    /// Runs past channel 512.
    pub past_end: bool,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ImportPreview {
    pub parsed: ParsedPatch,
    pub rows: Vec<PreviewRow>,
}

// ───────────────────────────────────────────── text helpers

/// Lowercase, `&` → and, everything that isn't a letter/digit becomes one space.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in s.to_lowercase().replace('&', " and ").chars() {
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        } else {
            space = true;
        }
    }
    out
}

fn compact(s: &str) -> String {
    norm(s).replace(' ', "")
}

/// Brand without the "DJ / Professional / Lighting" suffixes, with well-known short names.
pub fn manufacturer_family(s: &str) -> String {
    const ALIAS: &[(&str, &str)] = &[
        ("adj", "american"),
        ("american dj", "american"),
        ("elation professional", "elation"),
        ("martin professional", "martin"),
        ("robe lighting", "robe"),
        ("ayrton", "ayrton"),
        ("eurolite", "eurolite"),
        ("showtec", "showtec"),
        ("high end systems", "high end"),
        ("hes", "high end"),
    ];
    const DROP: &[&str] = &["dj", "professional", "pro", "lighting", "lights", "light", "inc", "ltd", "llc", "co", "gmbh", "supply", "group", "entertainment", "systems"];
    let n = norm(s);
    if let Some((_, to)) = ALIAS.iter().find(|(a, _)| *a == n) {
        return to.to_string();
    }
    let words: Vec<&str> = n.split(' ').filter(|w| !w.is_empty()).collect();
    let mut keep = words.len();
    while keep > 1 && DROP.contains(&words[keep - 1]) {
        keep -= 1;
    }
    let base = words[..keep].join(" ");
    ALIAS.iter().find(|(a, _)| *a == base).map_or(base, |(_, to)| to.to_string())
}

/// Sørensen–Dice similarity of character bigrams (0..1), on compacted text.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (compact(a), compact(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let grams = |s: &str| {
        let c: Vec<char> = s.chars().collect();
        if c.len() < 2 {
            return vec![(c[0], ' ')];
        }
        c.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
    };
    let ga = grams(&a);
    let mut gb = grams(&b);
    let total = ga.len() + gb.len();
    let mut hits = 0;
    for g in ga {
        if let Some(i) = gb.iter().position(|x| *x == g) {
            gb.swap_remove(i);
            hits += 1;
        }
    }
    2.0 * hits as f32 / total as f32
}

/// "13ch", "13 ch", "13-channel", "13 Channel Mode", "(13)" → 13.
pub fn channels_in(text: &str) -> Option<u16> {
    let n = norm(text);
    let w: Vec<&str> = n.split(' ').collect();
    for (i, word) in w.iter().enumerate() {
        let digits: String = word.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        let rest = &word[digits.len()..];
        let next = w.get(i + 1).copied().unwrap_or("");
        let unit = |s: &str| matches!(s, "ch" | "chs" | "chan" | "channel" | "channels" | "c");
        if unit(rest) || (rest.is_empty() && unit(next)) {
            return digits.parse().ok().filter(|v| (1..=512).contains(v));
        }
    }
    // "(13)" alone
    let t = text.trim();
    if t.starts_with('(') && t.ends_with(')') {
        return t[1..t.len() - 1].trim().parse().ok().filter(|v: &u16| (1..=512).contains(v));
    }
    None
}

// ───────────────────────────────────────────── parsing

/// File bytes → text: UTF-8 (with or without BOM), UTF-16 LE/BE with BOM (Excel "Unicode text"),
/// otherwise Latin-1 / Windows-1252 (older Excel CSV on Windows).
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |le: bool| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    }
}

fn split_line(line: &str, d: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && cur.trim().is_empty() {
            cur.clear();
            quoted = true;
        } else if c == d {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// Which field a column heading means, if any.
pub fn field_for(header: &str) -> Option<ImportField> {
    use ImportField::*;
    let h = norm(header);
    let h = h.trim_start_matches("fixture ").trim();
    let is = |list: &[&str]| list.contains(&h);
    if is(&["name", "label", "fixture name", "short name", "user name", "description", "display name", "nickname"]) {
        Some(Name)
    } else if is(&["manufacturer", "brand", "make", "vendor", "mfr", "mfg", "maker"]) {
        Some(Manufacturer)
    } else if is(&["model", "fixture", "type", "product", "profile", "device", "fixture type", "definition"]) {
        Some(Model)
    } else if is(&["mode", "personality", "dmx mode", "channel mode", "dmx personality"]) {
        Some(Mode)
    } else if is(&["universe", "univ", "uni", "dmx universe", "u", "line", "port"]) {
        Some(Universe)
    } else if is(&["address", "dmx", "start", "dmx address", "start address", "addr", "patch", "start channel", "dmx start", "channel", "dmx channel"]) {
        Some(Address)
    } else if is(&["channels", "channel count", "footprint", "ch", "chs", "number of channels", "num channels", "no of channels", "width", "dmx footprint"]) {
        Some(Channels)
    } else if is(&["group", "groups", "zone", "category", "layer"]) {
        Some(Group)
    } else if is(&["count", "quantity", "qty", "amount"]) {
        Some(Count)
    } else if is(&["position x", "pos x", "x", "x position", "plan x"]) {
        Some(PosX)
    } else if is(&["position y", "pos y", "y", "y position", "plan y"]) {
        Some(PosY)
    } else {
        None
    }
}

/// "1.001" / "1/1" / "1:1" / "1-001" → (universe, address); "17" → (None, 17); "529" → (2, 17).
pub fn parse_address(s: &str) -> Option<(Option<u16>, u16)> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    for sep in ['.', '/', ':', '-', ' '] {
        if let Some((u, a)) = t.split_once(sep) {
            let u = u.trim().trim_start_matches(|c: char| c.is_alphabetic()).trim();
            if let (Ok(u), Ok(a)) = (u.parse::<u16>(), a.trim().parse::<u16>()) {
                return (1..=512).contains(&a).then_some((Some(u), a));
            }
        }
    }
    let n: u32 = t.parse().ok()?;
    match n {
        0 => None,
        1..=512 => Some((None, n as u16)),
        _ => Some((Some(((n - 1) / 512 + 1) as u16), ((n - 1) % 512 + 1) as u16)),
    }
}

/// Read a patch export. Errors say what to fix in plain words.
pub fn parse_patch(text: &str) -> Result<ParsedPatch, String> {
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().collect();
    let sample: Vec<&str> = lines.iter().copied().filter(|l| !l.trim().is_empty()).take(12).collect();
    if sample.is_empty() {
        return Err("The file is empty.".into());
    }
    // Delimiter: the one giving the most header matches, then the most consistent column count.
    let mut best: Option<(usize, usize, char, usize)> = None; // (matches, cols, delim, header line idx)
    for d in ['\t', ',', ';'] {
        for (i, l) in lines.iter().enumerate().take(30) {
            let cells = split_line(l, d);
            if cells.len() < 2 {
                continue;
            }
            let hits = cells.iter().filter(|c| field_for(c).is_some()).count();
            if hits >= 2 && best.is_none_or(|b| hits > b.0) {
                best = Some((hits, cells.len(), d, i));
            }
        }
    }
    let Some((_, _, d, hi)) = best else {
        return Err("Couldn't find the column headings. The first row should name the columns, e.g. Name, Manufacturer, Model, Mode, Universe, Address.".into());
    };
    let headers = split_line(lines[hi], d);
    let mut columns: Vec<ImportColumn> = headers.iter().map(|h| ImportColumn { header: h.clone(), field: field_for(h) }).collect();
    // First column wins for each field; a second "fixture"-like column becomes the name.
    let mut seen: Vec<ImportField> = Vec::new();
    for c in columns.iter_mut() {
        if let Some(f) = c.field {
            if seen.contains(&f) {
                c.field = if f == ImportField::Model && !seen.contains(&ImportField::Name) { Some(ImportField::Name) } else { None };
            }
            if let Some(f) = c.field {
                seen.push(f);
            }
        }
    }
    let has = |f: ImportField| columns.iter().any(|c| c.field == Some(f));
    if !has(ImportField::Model) && !has(ImportField::Manufacturer) {
        return Err("Couldn't find a column with the fixture type (Model / Fixture / Type).".into());
    }
    let mut notes = Vec::new();
    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for (i, l) in lines.iter().enumerate().skip(hi + 1) {
        if l.trim().is_empty() {
            continue;
        }
        let cells = split_line(l, d);
        let get = |f: ImportField| {
            columns.iter().position(|c| c.field == Some(f)).and_then(|p| cells.get(p)).cloned().unwrap_or_default()
        };
        let mut r = ImportRow { line: i + 1, name: get(ImportField::Name), manufacturer: get(ImportField::Manufacturer), model: get(ImportField::Model), mode: get(ImportField::Mode), group: get(ImportField::Group), ..Default::default() };
        if r.model.is_empty() && r.manufacturer.is_empty() {
            skipped.push((i + 1, "no fixture type".to_string()));
            continue;
        }
        let uni = get(ImportField::Universe);
        r.universe = uni.trim().trim_start_matches(|c: char| c.is_alphabetic()).trim().parse().ok();
        match parse_address(&get(ImportField::Address)) {
            Some((u, a)) => {
                r.address = Some(a);
                if u.is_some() {
                    r.universe = u;
                }
            }
            None if !get(ImportField::Address).is_empty() => {
                skipped.push((i + 1, format!("address “{}” isn't a DMX address", get(ImportField::Address))));
                continue;
            }
            None => {}
        }
        r.channels = get(ImportField::Channels).trim().parse().ok().filter(|v| (1..=512).contains(v)).or_else(|| channels_in(&r.mode));
        let num = |f: ImportField| get(f).trim().replace(',', ".").parse::<f32>().ok().filter(|v| v.is_finite());
        r.x = num(ImportField::PosX);
        r.y = num(ImportField::PosY);
        // "Count" > 1: that many fixtures one after another (named "MH 1", "MH 2"… when the line has a name).
        let count: u16 = get(ImportField::Count).trim().parse().ok().filter(|n| (1..=512).contains(n)).unwrap_or(1);
        if count == 1 {
            rows.push(r);
        } else {
            for k in 0..count {
                let mut c = r.clone();
                if !r.name.is_empty() {
                    c.name = format!("{} {}", r.name, k + 1);
                }
                if let (Some(a), Some(fp)) = (r.address, r.channels) {
                    c.address = Some(a + k * fp);
                } else if k > 0 {
                    c.address = None; // no footprint known: let the preview find room
                }
                rows.push(c);
            }
        }
    }
    // Universe 0 in the file (Art-Net style) → shift everything up by one.
    if rows.iter().any(|r| r.universe == Some(0)) {
        for r in rows.iter_mut() {
            if let Some(u) = r.universe.as_mut() {
                *u += 1;
            }
        }
        notes.push("The file numbers universes from 0; they were shifted to start at 1.".into());
    }
    if rows.is_empty() {
        return Err("No fixtures found under the headings.".into());
    }
    let delimiter = match d {
        '\t' => "tab",
        ';' => "semicolon",
        _ => "comma",
    }
    .to_string();
    Ok(ParsedPatch { delimiter, header_line: hi + 1, columns, rows, skipped, notes })
}

// ───────────────────────────────────────────── matching

/// Pick the mode of one fixture (its candidates) for this row. Returns (candidate, exact?, note).
fn pick_mode<'a>(row: &ImportRow, modes: &[&'a Candidate]) -> Option<(&'a Candidate, bool, String)> {
    let m = norm(&row.mode);
    if !m.is_empty() {
        if let Some(c) = modes.iter().find(|c| norm(&c.mode) == m && row.channels.is_none_or(|n| n == c.channels)) {
            return Some((c, true, String::new()));
        }
    }
    if let Some(n) = row.channels {
        let same: Vec<&&Candidate> = modes.iter().filter(|c| c.channels == n).collect();
        return match same.len() {
            0 => None,
            1 => {
                let quiet = m.is_empty() || norm(&same[0].mode).starts_with(&m) || channels_in(&row.mode).is_some();
                Some((same[0], true, if quiet { String::new() } else { format!("mode “{}” taken as {}", row.mode, same[0].mode) }))
            }
            _ => {
                let best = same.iter().max_by(|a, b| similarity(&a.mode, &row.mode).total_cmp(&similarity(&b.mode, &row.mode))).unwrap();
                Some((best, false, format!("{} modes have {n} channels — picked {}", same.len(), best.mode)))
            }
        };
    }
    if modes.len() == 1 {
        return Some((modes[0], m.is_empty(), if m.is_empty() { String::new() } else { format!("only mode: {}", modes[0].mode) }));
    }
    let best = modes.iter().max_by(|a, b| similarity(&a.mode, &row.mode).total_cmp(&similarity(&b.mode, &row.mode)))?;
    Some((best, false, if m.is_empty() { format!("no mode in the file — picked {}", best.mode) } else { format!("mode “{}” ≈ {}", row.mode, best.mode) }))
}

/// The row's model text with its manufacturer removed from the front ("ADJ COB Cannon Wash" → "COB Cannon Wash").
fn bare_model(row: &ImportRow, cand_manufacturer: &str) -> String {
    let model = norm(&row.model);
    for m in [norm(&row.manufacturer), norm(cand_manufacturer), "adj".to_string(), "american dj".to_string()] {
        if !m.is_empty() {
            if let Some(rest) = model.strip_prefix(&format!("{m} ")) {
                return rest.to_string();
            }
        }
    }
    model
}

/// Find a profile for one row among library + show candidates.
pub fn match_row(row: &ImportRow, library: &[Candidate], show: &[Candidate]) -> RowMatch {
    let fam = manufacturer_family(&row.manufacturer);
    // Group candidates by (source, manufacturer, model).
    let mut fixtures: Vec<(MatchSource, &str, &str, Vec<&Candidate>)> = Vec::new();
    for (src, list) in [(MatchSource::Show, show), (MatchSource::Library, library)] {
        for c in list {
            match fixtures.iter_mut().find(|f| f.0 == src && f.1 == c.manufacturer && f.2 == c.model) {
                Some(f) => f.3.push(c),
                None => fixtures.push((src, &c.manufacturer, &c.model, vec![c])),
            }
        }
    }
    let label = |c: &Candidate| format!("{} {} · {}", c.manufacturer, c.model, c.mode);
    // 1. Exact manufacturer + model (show profiles first: the owner's own wins).
    for (src, man, model, modes) in &fixtures {
        let same_man = fam.is_empty() || manufacturer_family(man) == fam;
        if same_man && compact(&bare_model(row, man)) == compact(model) {
            if let Some((c, exact, note)) = pick_mode(row, modes) {
                return RowMatch {
                    kind: if exact { MatchKind::Exact } else { MatchKind::Fuzzy },
                    source: Some(*src),
                    key: Some(c.key.clone()),
                    label: label(c),
                    score: if exact { 1.0 } else { 0.9 },
                    footprint: c.channels,
                    note,
                };
            }
        }
    }
    // 2. Fuzzy: best name similarity with a usable mode.
    let mut best: Option<(f32, MatchSource, &Candidate, String)> = None;
    for (src, man, model, modes) in &fixtures {
        let man_sim = if fam.is_empty() { 0.6 } else if manufacturer_family(man) == fam { 1.0 } else { similarity(man, &row.manufacturer) * 0.8 };
        let model_sim = similarity(&bare_model(row, man), model).max(if row.manufacturer.is_empty() { similarity(&row.model, &format!("{man} {model}")) } else { 0.0 });
        let score = 0.7 * model_sim + 0.3 * man_sim;
        if score < 0.62 || best.as_ref().is_some_and(|b| b.0 >= score) {
            continue;
        }
        if let Some((c, _, note)) = pick_mode(row, modes) {
            best = Some((score, *src, c, note));
        }
    }
    if let Some((score, src, c, note)) = best {
        return RowMatch { kind: MatchKind::Fuzzy, source: Some(src), key: Some(c.key.clone()), label: label(c), score, footprint: c.channels, note };
    }
    let fp = row.channels.unwrap_or(1);
    RowMatch {
        kind: MatchKind::NeedsProfile,
        source: None,
        key: None,
        label: String::new(),
        score: 0.0,
        footprint: fp,
        note: if row.channels.is_some() { String::new() } else { "no channel count in the file — reserved 1 channel".into() },
    }
}

/// Parse, match and lay out the import against the current show.
pub fn preview(text: &str, library: &[Candidate], show: &Show) -> Result<ImportPreview, String> {
    let parsed = parse_patch(text)?;
    let own: Vec<Candidate> = show
        .profiles
        .iter()
        .map(|p| Candidate { key: p.id.clone(), manufacturer: p.manufacturer.clone(), model: p.model.clone(), mode: p.mode.clone(), channels: p.footprint() })
        .collect();
    let matches: Vec<RowMatch> = parsed.rows.iter().map(|r| match_row(r, library, &own)).collect();
    // Rows without an address go in the first gap of their universe big enough for them.
    let mut used: std::collections::BTreeMap<u16, Vec<bool>> = Default::default();
    let mut mark = |u: u16, a: u16, fp: u16| {
        let v = used.entry(u).or_insert_with(|| vec![false; 513]);
        for c in a..a.saturating_add(fp).min(513) {
            v[c as usize] = true;
        }
    };
    for (r, m) in parsed.rows.iter().zip(&matches) {
        if let Some(a) = r.address {
            mark(r.universe.unwrap_or(1), a, m.footprint);
        }
    }
    let mut rows: Vec<PreviewRow> = Vec::new();
    for (r, matched) in parsed.rows.iter().zip(matches) {
        let universe = r.universe.unwrap_or(1);
        let fp = matched.footprint.max(1);
        let (address, assigned) = match r.address {
            Some(a) => (a, false),
            None => {
                let v = used.entry(universe).or_insert_with(|| vec![false; 513]);
                let a = (1..=513 - fp).find(|&a| (a..a + fp).all(|c| !v[c as usize])).unwrap_or(1);
                for c in a..a + fp {
                    v[c as usize] = true;
                }
                (a, true)
            }
        };
        rows.push(PreviewRow { past_end: address as u32 + fp as u32 - 1 > 512, row: r.clone(), matched, universe, address, address_assigned: assigned, overlaps_file: vec![], overlaps_patch: vec![] });
    }
    let span = |u: u16, a: u16, fp: u16| (u, a, a + fp.max(1) - 1);
    let hit = |x: (u16, u16, u16), y: (u16, u16, u16)| x.0 == y.0 && x.1 <= y.2 && y.1 <= x.2;
    let name_of = |p: &PreviewRow| if p.row.name.is_empty() { format!("line {}", p.row.line) } else { p.row.name.clone() };
    for i in 0..rows.len() {
        let me = span(rows[i].universe, rows[i].address, rows[i].matched.footprint);
        let file: Vec<String> = (0..rows.len()).filter(|&j| j != i && hit(me, span(rows[j].universe, rows[j].address, rows[j].matched.footprint))).map(|j| name_of(&rows[j])).collect();
        let patch: Vec<String> = show
            .fixtures
            .iter()
            .filter(|f| hit(me, span(f.universe, f.address, show.profile(&f.profile_id).map_or(1, |p| p.footprint()))))
            .map(|f| f.name.clone())
            .collect();
        rows[i].overlaps_file = file;
        rows[i].overlaps_patch = patch;
    }
    Ok(ImportPreview { parsed, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Vec<Candidate> {
        let c = |key: &str, man: &str, model: &str, mode: &str, ch: u16| Candidate { key: key.into(), manufacturer: man.into(), model: model.into(), mode: mode.into(), channels: ch };
        vec![
            c("cob3", "American DJ", "COB Cannon Wash", "3-channel", 3),
            c("cob4", "American DJ", "COB Cannon Wash", "4-channel", 4),
            c("cob7", "American DJ", "COB Cannon Wash", "7-channel", 7),
            c("pearl4", "American DJ", "COB Cannon Wash Pearl", "4 Channel", 4),
            c("int13", "Chauvet", "Intimidator Spot LED 250", "Advanced", 13),
            c("int8", "Chauvet", "Intimidator Spot LED 250", "Basic", 8),
            c("int255", "Chauvet", "Intimidator Spot 255 IRC", "13 Channel", 13),
            c("par", "Chauvet DJ", "SlimPAR 56", "7-Channel", 7),
        ]
    }

    #[test]
    fn decodes_excel_encodings() {
        let mut le = vec![0xFF, 0xFE];
        for u in "Name\tModel".encode_utf16() {
            le.extend(u.to_le_bytes());
        }
        assert_eq!(decode_text(&le), "Name\tModel");
        assert_eq!(decode_text(b"\xEF\xBB\xBFName"), "Name");
        assert_eq!(decode_text(b"Caf\xe9"), "Café");
    }

    #[test]
    fn real_lightkey_export() {
        // Lightkey "Export patch" (tab-separated), from the owner's Demo Project, plus a Count = 3 line.
        let text = "Universe\tAddress\tCount\tManufacturer\tModel\tManufacturer & model\tMode\tChannels\tShort name\tExternal reference\tComments\tPosition X\tPosition Y\n\
            1\t001\t1\tGeneric\tSampleMove\tGeneric SampleMove\tMode 1\t20\tMH1\t\t\t0.0\t1.0\n\
            1\t161\t1\tGeneric\tSampleMove Wash LED\tGeneric SampleMove Wash LED\tMode 1\t39\tW1\t\t\t27.0\t0.0\n\
            1\t403\t1\tGeneric\tPAR Spot\tGeneric PAR Spot\tMode 1\t1\tFS1\t\t\t28.0\t73.0\n\
            2\t001\t3\tADJ\tCOB Cannon Wash\tADJ COB Cannon Wash\tMode 2\t4\tBack\t\t\t10.0\t5.0\n";
        let p = parse_patch(text).unwrap();
        assert_eq!(p.delimiter, "tab");
        assert_eq!(p.rows.len(), 6);
        assert_eq!((p.rows[0].name.as_str(), p.rows[0].universe, p.rows[0].address, p.rows[0].channels), ("MH1", Some(1), Some(1), Some(20)));
        assert_eq!((p.rows[2].x, p.rows[2].y), (Some(28.0), Some(73.0)));
        let names: Vec<(&str, Option<u16>)> = p.rows[3..].iter().map(|r| (r.name.as_str(), r.address)).collect();
        assert_eq!(names, vec![("Back 1", Some(1)), ("Back 2", Some(5)), ("Back 3", Some(9))]);
        assert_eq!(match_row(&p.rows[3], &lib(), &[]).key.as_deref(), Some("cob4"));
        assert_eq!(match_row(&p.rows[0], &lib(), &[]).kind, MatchKind::NeedsProfile, "Lightkey's demo fixtures aren't real");
    }

    #[test]
    fn helpers() {
        assert_eq!(manufacturer_family("ADJ"), "american");
        assert_eq!(manufacturer_family("American DJ"), "american");
        assert_eq!(manufacturer_family("Chauvet DJ"), "chauvet");
        assert_eq!(manufacturer_family("Chauvet Professional"), "chauvet");
        assert_eq!(channels_in("Mode 2 (4ch)"), Some(4));
        assert_eq!(channels_in("13-Channel"), Some(13));
        assert_eq!(channels_in("8 Channel Mode"), Some(8));
        assert_eq!(channels_in("Mode 2"), None);
        assert_eq!(parse_address("1.001"), Some((Some(1), 1)));
        assert_eq!(parse_address("2/17"), Some((Some(2), 17)));
        assert_eq!(parse_address("U3:100"), Some((Some(3), 100)));
        assert_eq!(parse_address("17"), Some((None, 17)));
        assert_eq!(parse_address("529"), Some((Some(2), 17)));
        assert_eq!(parse_address("1.600"), None);
        assert!(similarity("Intimidator Spot LED 250", "intimidator spot led250") > 0.95);
        assert!(similarity("COB Cannon Wash", "SlimPAR 56") < 0.3);
    }

    #[test]
    fn lightkey_style_csv() {
        let text = "\u{feff}Lightkey Patch\n\nName,Manufacturer,Fixture,Mode,Universe,Address,Channels\n\
            \"Back 1\",ADJ,COB Cannon Wash,\"Mode 2\",1,1,4\n\
            Back 2,ADJ,COB Cannon Wash,Mode 2,1,5,4\n\
            Spot L,Chauvet,Intimidator Spot LED 250,13-Channel,1,100,13\n\
            Curtain 1,MDAC,Curtain,Mode 1,1,200,8\n\
            Odd one,Acme,Blinkomatic 3000,Mode 1,2,1,6\n\
            ,,,,,,\n";
        let p = parse_patch(text).unwrap();
        assert_eq!(p.delimiter, "comma");
        assert_eq!(p.header_line, 3);
        assert_eq!(p.rows.len(), 5);
        assert_eq!(p.rows[0].name, "Back 1");
        assert_eq!(p.rows[0].channels, Some(4));

        let mdac = vec![Candidate { key: "mdac-curtain-8ch".into(), manufacturer: "MDAC".into(), model: "Curtain".into(), mode: "8ch".into(), channels: 8 }];
        let m: Vec<RowMatch> = p.rows.iter().map(|r| match_row(r, &lib(), &mdac)).collect();
        assert_eq!((m[0].kind, m[0].key.as_deref()), (MatchKind::Exact, Some("cob4")), "{:?}", m[0]);
        assert_eq!(m[0].note, "mode “Mode 2” taken as 4-channel");
        assert_eq!((m[2].kind, m[2].key.as_deref()), (MatchKind::Exact, Some("int13")));
        assert_eq!((m[3].kind, m[3].source, m[3].key.as_deref()), (MatchKind::Exact, Some(MatchSource::Show), Some("mdac-curtain-8ch")));
        assert_eq!((m[4].kind, m[4].footprint), (MatchKind::NeedsProfile, 6));
    }

    #[test]
    fn generic_tab_and_semicolon_files() {
        // Tab, combined "universe.address", model includes the brand, no manufacturer column.
        let tsv = "Label\tType\tDMX\tFootprint\tGroup\nWash 1\tADJ COB Cannon Wash\t1.001\t4\tBack\nMover\tIntimidator Spot LED 250\t2/1\t13\tMovers\n";
        let p = parse_patch(tsv).unwrap();
        assert_eq!(p.delimiter, "tab");
        assert_eq!((p.rows[1].universe, p.rows[1].address), (Some(2), Some(1)));
        assert_eq!(p.rows[0].group, "Back");
        let m0 = match_row(&p.rows[0], &lib(), &[]);
        assert_eq!(m0.key.as_deref(), Some("cob4"), "{m0:?}");
        let m1 = match_row(&p.rows[1], &lib(), &[]);
        assert_eq!(m1.key.as_deref(), Some("int13"), "{m1:?}");

        // Semicolons, typo'd model → fuzzy, absolute addresses.
        let ssv = "Fixture name;Manufacturer;Model;Mode;Address\nA;Chauvet;Intimidator Spot LED250;Advanced;513\n";
        let p = parse_patch(ssv).unwrap();
        assert_eq!(p.delimiter, "semicolon");
        assert_eq!((p.rows[0].universe, p.rows[0].address), (Some(2), Some(1)));
        let m = match_row(&p.rows[0], &lib(), &[]);
        assert_eq!(m.key.as_deref(), Some("int13"), "{m:?}");

        // No headings at all.
        assert!(parse_patch("1,2,3\n4,5,6\n").is_err());
    }

    #[test]
    fn preview_overlaps_and_assigned_addresses() {
        let show = crate::demo::demo_show();
        let text = "Name,Model,Manufacturer,Universe,Address,Channels\nA,COB Cannon Wash,ADJ,1,1,4\nB,COB Cannon Wash,ADJ,1,3,4\nC,COB Cannon Wash,ADJ,1,,4\nD,COB Cannon Wash,ADJ,1,510,4\n";
        let pv = preview(text, &lib(), &show).unwrap();
        assert_eq!(pv.rows[0].overlaps_file, vec!["B".to_string()]);
        assert!(pv.rows[2].address_assigned);
        assert_eq!(pv.rows[2].address, 7, "after B (3..6)");
        assert!(pv.rows[3].past_end);
        // The demo patch starts at 1.1, so merging would clash.
        assert!(!pv.rows[0].overlaps_patch.is_empty());
    }
}
