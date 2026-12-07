//! Just enough XML / base64 / RTF to read song files (OpenLyrics, ProPresenter 6) without a dependency.
//! Tolerant: unknown constructs are skipped, unclosed tags are closed at the end.

#[derive(Debug, Clone, PartialEq)]
pub enum Child {
    El(Node),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    /// Tag name without a namespace prefix ("song", not "ol:song"), case as written.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Child>,
}

impl Node {
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn elements(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|c| match c {
            Child::El(n) => Some(n),
            Child::Text(_) => None,
        })
    }
    /// First descendant (depth-first, document order) with this name.
    pub fn find(&self, name: &str) -> Option<&Node> {
        for n in self.elements() {
            if n.is(name) {
                return Some(n);
            }
            if let Some(f) = n.find(name) {
                return Some(f);
            }
        }
        None
    }
    /// Every descendant with this name, in document order (not looking inside matches).
    pub fn find_all<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        for n in self.elements() {
            if n.is(name) {
                out.push(n);
            } else {
                n.find_all(name, out);
            }
        }
    }
    /// All text inside, concatenated.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for c in &self.children {
            match c {
                Child::Text(t) => s.push_str(t),
                Child::El(n) => s.push_str(&n.text()),
            }
        }
        s
    }
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

/// Parse a document; the returned node is a synthetic root holding the top-level elements.
pub fn parse(src: &str) -> Node {
    let mut stack: Vec<Node> = vec![Node { name: "#doc".into(), ..Default::default() }];
    let b = src.as_bytes();
    let mut i = 0;
    let push_child = |stack: &mut Vec<Node>, c: Child| {
        if let Some(top) = stack.last_mut() {
            top.children.push(c);
        }
    };
    while i < b.len() {
        if b[i] != b'<' {
            let end = src[i..].find('<').map(|p| i + p).unwrap_or(b.len());
            let t = decode_entities(&src[i..end]);
            if !t.is_empty() {
                push_child(&mut stack, Child::Text(t));
            }
            i = end;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with("<!--") {
            i += rest.find("-->").map(|p| p + 3).unwrap_or(rest.len());
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").unwrap_or(rest.len());
            push_child(&mut stack, Child::Text(rest[9..end.max(9)].to_string()));
            i += (end + 3).min(rest.len());
        } else if rest.starts_with("<?") {
            i += rest.find("?>").map(|p| p + 2).unwrap_or(rest.len());
        } else if rest.starts_with("<!") {
            i += rest.find('>').map(|p| p + 1).unwrap_or(rest.len());
        } else if rest.starts_with("</") {
            let end = rest.find('>').unwrap_or(rest.len());
            let name = local(rest[2..end].trim());
            // Close up to the matching open tag (tolerates a missing close tag in between).
            if let Some(pos) = stack.iter().rposition(|n| n.name.eq_ignore_ascii_case(&name)) {
                if pos > 0 {
                    while stack.len() > pos {
                        let n = stack.pop().unwrap();
                        push_child(&mut stack, Child::El(n));
                    }
                }
            }
            i += (end + 1).min(rest.len());
        } else {
            // Start tag: name, attributes (quoted values may contain '>'), optional '/'.
            let mut j = 1;
            let rb = rest.as_bytes();
            while j < rb.len() && !rb[j].is_ascii_whitespace() && rb[j] != b'>' && rb[j] != b'/' {
                j += 1;
            }
            let mut node = Node { name: local(&rest[1..j]), ..Default::default() };
            let mut self_close = false;
            loop {
                while j < rb.len() && rb[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= rb.len() {
                    break;
                }
                if rb[j] == b'>' {
                    j += 1;
                    break;
                }
                if rb[j] == b'/' {
                    self_close = true;
                    j += 1;
                    continue;
                }
                let k0 = j;
                while j < rb.len() && rb[j] != b'=' && !rb[j].is_ascii_whitespace() && rb[j] != b'>' && rb[j] != b'/' {
                    j += 1;
                }
                let key = local(&rest[k0..j]);
                while j < rb.len() && rb[j].is_ascii_whitespace() {
                    j += 1;
                }
                let mut val = String::new();
                if j < rb.len() && rb[j] == b'=' {
                    j += 1;
                    while j < rb.len() && rb[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < rb.len() && (rb[j] == b'"' || rb[j] == b'\'') {
                        let q = rb[j];
                        let v0 = j + 1;
                        j = v0;
                        while j < rb.len() && rb[j] != q {
                            j += 1;
                        }
                        val = decode_entities(&rest[v0..j]);
                        j += 1;
                    }
                }
                if key.is_empty() {
                    j += 1; // stray character
                } else {
                    node.attrs.push((key, val));
                }
            }
            i += j.min(rest.len());
            if self_close {
                push_child(&mut stack, Child::El(node));
            } else {
                stack.push(node);
            }
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap();
        push_child(&mut stack, Child::El(n));
    }
    stack.pop().unwrap_or_default()
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Standard base64 (whitespace ignored). None if it isn't base64.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Windows-1252 byte → char (RTF `\'92` etc.).
fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{9d}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Plain text out of RTF: paragraphs become lines; font / colour tables, pictures and `\*` destinations are skipped.
pub fn rtf_to_text(rtf: &str) -> String {
    const SKIP: &[&str] = &["fonttbl", "colortbl", "stylesheet", "info", "pict", "expandedcolortbl", "listtable", "listoverridetable", "themedata", "header", "footer"];
    let c: Vec<char> = rtf.chars().collect();
    let mut out = String::new();
    let mut skip_stack: Vec<bool> = vec![];
    let mut skip = false;
    let mut uc_skip = 0usize;
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '{' => {
                skip_stack.push(skip);
                i += 1;
            }
            '}' => {
                skip = skip_stack.pop().unwrap_or(false);
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&n) = c.get(i) else { break };
                if n == '\\' || n == '{' || n == '}' {
                    if !skip {
                        out.push(n);
                    }
                    i += 1;
                } else if n == '\'' {
                    let hex: String = c.iter().skip(i + 1).take(2).collect();
                    if let (Ok(b), false) = (u8::from_str_radix(&hex, 16), skip) {
                        if uc_skip > 0 {
                            uc_skip -= 1;
                        } else {
                            out.push(cp1252(b));
                        }
                    }
                    i += 3;
                } else if n == '*' {
                    skip = true;
                    i += 1;
                } else if n.is_ascii_alphabetic() {
                    let w0 = i;
                    while i < c.len() && c[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = c[w0..i].iter().collect();
                    let n0 = i;
                    if i < c.len() && c[i] == '-' {
                        i += 1;
                    }
                    while i < c.len() && c[i].is_ascii_digit() {
                        i += 1;
                    }
                    let num: Option<i32> = c[n0..i].iter().collect::<String>().parse().ok();
                    if i < c.len() && c[i] == ' ' {
                        i += 1;
                    }
                    if SKIP.contains(&word.as_str()) {
                        skip = true;
                    } else if !skip {
                        match word.as_str() {
                            "par" | "line" => out.push('\n'),
                            "tab" => out.push('\t'),
                            "u" => {
                                if let Some(v) = num {
                                    let v = if v < 0 { v + 65536 } else { v } as u32;
                                    if let Some(ch) = char::from_u32(v) {
                                        out.push(ch);
                                    }
                                    uc_skip = 1; // the ASCII fallback that follows
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    i += 1; // \~ \- etc.
                }
            }
            '\r' | '\n' => i += 1,
            _ => {
                if !skip {
                    if uc_skip > 0 {
                        uc_skip -= 1;
                    } else {
                        out.push(ch);
                    }
                }
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_tree() {
        let d = parse("<?xml version=\"1.0\"?><!-- x --><ol:song xmlns:ol=\"u\"><a k='1 &amp; 2'>x<br/>y &lt;3</a><b><![CDATA[<raw>]]></b></ol:song>");
        let song = d.find("song").unwrap();
        let a = song.find("a").unwrap();
        assert_eq!(a.attr("k"), Some("1 & 2"));
        assert_eq!(a.text(), "xy <3");
        assert_eq!(a.elements().next().unwrap().name, "br");
        assert_eq!(song.find("b").unwrap().text(), "<raw>");
    }

    #[test]
    fn unclosed_tags_close_at_end() {
        let d = parse("<a><b>text</a>");
        assert_eq!(d.find("a").unwrap().find("b").unwrap().text(), "text");
    }

    #[test]
    fn base64_and_entities() {
        assert_eq!(base64_decode("QW1hemluZyBncmFjZQ==").unwrap(), b"Amazing grace");
        assert_eq!(base64_decode("QW1h\nemluZw").unwrap(), b"Amazing");
        assert!(base64_decode("not*base64").is_none());
        assert_eq!(decode_entities("&#8217;s &#x2019; &bogus; a&b"), "’s ’ &bogus; a&b");
    }

    #[test]
    fn rtf_text() {
        let r = r"{\rtf1\ansi{\fonttbl\f0\fswiss Helvetica;}{\colortbl;\red255\green255\blue255;}{\*\expandedcolortbl;;}\f0\fs120 Amazing grace\par how sweet the sound\line It\'92s me \u8364?5\}}";
        assert_eq!(rtf_to_text(r), "Amazing grace\nhow sweet the sound\nIt’s me €5}");
    }
}
