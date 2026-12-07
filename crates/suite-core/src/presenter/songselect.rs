//! Song files → slides in one call (the formats are read by `song_import`), plus the CCLI notice.
//! Planning Center arrangement lyrics use the same heading style and go through `import_song` too.

use super::song_import::{parse_song, to_presentation};
use super::Presentation;

/// Parse a song file / pasted text straight to slides. `fallback_title` is used when the text has none
/// (e.g. the file name). See `song_import` for the formats.
pub fn import_song(id: u32, text: &str, fallback_title: &str, max_lines: usize) -> Presentation {
    to_presentation(&parse_song(text, fallback_title), id, max_lines)
}

/// The copyright notice CCLI asks churches to show with the lyrics.
pub fn ccli_notice(p: &Presentation, license: &str) -> String {
    let mut parts: Vec<String> = vec![];
    let mut head = format!("“{}”", p.title);
    if !p.authors.is_empty() {
        head.push_str(&format!(" — {}", p.authors.replace(" | ", ", ")));
    }
    parts.push(head);
    if !p.copyright.is_empty() {
        parts.push(p.copyright.clone());
    }
    let mut ccli = vec![];
    if let Some(n) = &p.ccli {
        ccli.push(format!("CCLI Song # {n}"));
    }
    if !license.trim().is_empty() {
        ccli.push(format!("CCLI License # {}", license.trim()));
    }
    if !ccli.is_empty() {
        parts.push(ccli.join(" · "));
    }
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONGSELECT: &str = "Amazing Grace (My Chains Are Gone)\n\nVerse 1\nAmazing grace how sweet the sound\nThat saved a wretch like me\n\nChorus 1\nMy chains are gone\nI've been set free\n\nBridge\nThe earth shall soon dissolve like snow\n\nCCLI Song # 4768151\nChris Tomlin | John Newton | Louie Giglio\n© 2006 sixsteps Music (ASCAP) worshiptogether.com songs (ASCAP)\n(Admin. by Capitol CMG Publishing)\nFor use solely with the SongSelect® Terms of Use. All rights reserved. www.ccli.com\nCCLI License # 1234567\n";

    #[test]
    fn songselect_text() {
        let p = import_song(1, SONGSELECT, "file", 4);
        assert_eq!(p.title, "Amazing Grace (My Chains Are Gone)");
        assert_eq!(p.ccli.as_deref(), Some("4768151"));
        assert_eq!(p.authors, "Chris Tomlin | John Newton | Louie Giglio");
        assert!(p.copyright.starts_with("© 2006 sixsteps") && p.copyright.contains("Admin. by Capitol"));
        let labels: Vec<&str> = p.slides.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, vec!["Verse 1", "Chorus 1", "Bridge"]);
        assert!(!p.slides.iter().any(|s| s.text.contains("CCLI")));
        let n = ccli_notice(&p, "1234567");
        assert!(n.contains("CCLI Song # 4768151 · CCLI License # 1234567") && n.contains("Chris Tomlin, John Newton"));
    }

    #[test]
    fn chordpro_file() {
        let cp = "{title: Way Maker}\n{artist: Sinach}\n{ccli: 7115744}\n{copyright: 2016 Integrity Music}\n{key: E}\n\n{start_of_verse: Verse 1}\n[E]You are here, [B]moving in our [C#m]midst\n[A]\n[E]I worship You\n{end_of_verse}\n\n{soc}\nWay [E]maker, miracle [B]worker\n{eoc}\n{c: Bridge}\nEven when I don't see it\n";
        let p = import_song(2, cp, "file", 4);
        assert_eq!(p.title, "Way Maker");
        assert_eq!(p.ccli.as_deref(), Some("7115744"));
        assert_eq!(p.authors, "Sinach");
        assert_eq!(p.copyright, "2016 Integrity Music");
        let s: Vec<(&str, &str)> = p.slides.iter().map(|s| (s.label.as_str(), s.text.as_str())).collect();
        assert_eq!(s, vec![("Verse 1", "You are here, moving in our midst\nI worship You"), ("Chorus", "Way maker, miracle worker"), ("Bridge", "Even when I don't see it")]);
    }

    #[test]
    fn plain_lyrics_use_file_name() {
        let p = import_song(3, "Verse 1\nline one\nline two\n\nChorus\nla la", "My Song", 4);
        assert_eq!(p.title, "My Song");
        assert_eq!(p.slides.len(), 2);
        assert_eq!(p.ccli, None);
    }

    #[test]
    fn planning_center_caps_headings() {
        let p = import_song(4, "VERSE 1\nHere I am\n\nCHORUS\nHoly holy", "Here I Am", 4);
        assert_eq!(p.slides[0].label, "Verse 1");
        assert_eq!(p.slides[1].label, "Chorus");
    }
}
