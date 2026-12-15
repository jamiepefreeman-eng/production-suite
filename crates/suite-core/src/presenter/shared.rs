//! Shared folder: presentations (announcements, sermon slides) made on one computer and used on another.
//!
//! The church picks a folder that Dropbox / iCloud Drive / OneDrive / Google Drive keeps in step on every
//! computer. A shared presentation is one file in `Presentations/` holding the presentation, the media items
//! it uses (paths relative to the folder, the files themselves copied into `Media/`) and its theme.
//!
//! Each computer adds it to its own service file with a [`SharedLink`]; the desktop app then keeps the two in
//! step both ways (edits here are written back, edits from the other computer are read in). This module is
//! the pure part: building a package from a show, merging a package into a show (new ids, media reused by
//! path) and a stable fingerprint for change detection.

use super::{MediaItem, Presentation, SlideTrigger, Theme};
use crate::show::Show;

/// Bumped when the file layout changes incompatibly.
pub const FORMAT: u32 = 1;
/// Sub-folders of the shared folder.
pub const PRESENTATIONS_DIR: &str = "Presentations";
pub const MEDIA_DIR: &str = "Media";
/// File name ending of a shared presentation.
pub const EXTENSION: &str = ".pcshare.json";

/// One shared presentation as written to the folder.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SharedPresentation {
    pub format: u32,
    pub presentation: Presentation,
    /// Media the slides / theme use; `path` is relative to the shared folder ("Media/ab12cd34-logo.png").
    pub media: Vec<MediaItem>,
    /// The presentation's theme, so it looks the same where no theme of that name exists yet.
    pub theme: Option<Theme>,
    /// Milliseconds since 1970 and the computer that last wrote it (shown in the list).
    pub updated_ms: u64,
    pub updated_by: String,
}

/// A presentation in a service that is kept in step with a shared file. (What was last in step is kept by the
/// desktop app outside the show, so the UI sending the whole show while someone types can't undo it.)
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct SharedLink {
    /// File name in `Presentations/`.
    pub file: String,
}

/// FNV-1a, 64 bit — stable on every computer and every build (std's hasher isn't promised to be).
pub fn fnv64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Media ids a presentation uses: slide backgrounds (media cues), pictures / videos on slides, and the
/// background of its theme. In first-use order, no repeats.
pub fn media_used(show: &Show, p: &Presentation) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let mut add = |id: u32| {
        if !out.contains(&id) {
            out.push(id);
        }
    };
    for s in &p.slides {
        for t in &s.triggers {
            if let SlideTrigger::Media { media: Some(id) } = t {
                add(*id);
            }
        }
        for e in &s.elements {
            if let Some(id) = e.media {
                add(id);
            }
        }
    }
    if let Some(id) = show.themes.iter().find(|t| t.name == p.theme).and_then(|t| t.background_media) {
        add(id);
    }
    out
}

/// Build the shared file for presentation `id`. `rel` gives each media item's path inside the shared folder
/// (the caller copies the file there). `None` when there is no such presentation.
pub fn package(show: &Show, id: u32, mut rel: impl FnMut(&MediaItem) -> String, updated_ms: u64, updated_by: &str) -> Option<SharedPresentation> {
    let p = show.presentations.iter().find(|p| p.id == id)?;
    let mut presentation = p.clone();
    presentation.shared = None;
    let media = media_used(show, p)
        .into_iter()
        .filter_map(|m| show.media.iter().find(|x| x.id == m))
        .map(|m| MediaItem { path: rel(m), thumb: None, ..m.clone() })
        .collect();
    Some(SharedPresentation {
        format: FORMAT,
        presentation,
        media,
        theme: show.themes.iter().find(|t| t.name == p.theme).cloned(),
        updated_ms,
        updated_by: updated_by.to_string(),
    })
}

/// Join the shared folder and a relative path with the folder's own separator.
pub fn absolute(base: &str, rel: &str) -> String {
    let sep = if base.contains('\\') && !base.contains('/') { '\\' } else { '/' };
    let rel = rel.replace(['/', '\\'], &sep.to_string());
    format!("{}{}{}", base.trim_end_matches(['/', '\\']), sep, rel)
}

/// Put a shared presentation into `show`: its media are added (or reused when the show already has an item
/// with the same file), ids are renumbered to fit this show, its theme is added if the show has none of that
/// name (an existing theme of the same name wins — the main computer's look stays), and it is linked to `file`.
/// `replace` = the linked presentation to update in place (keeps its id, so the service order stays).
/// Returns the presentation's id here. It is not added to the service running order.
pub fn merge(show: &mut Show, pkg: &SharedPresentation, base: &str, file: &str, replace: Option<u32>) -> u32 {
    // Media: shared id -> id in this show.
    let mut map: Vec<(u32, u32)> = Vec::new();
    for m in &pkg.media {
        let path = absolute(base, &m.path);
        let id = match show.media.iter().find(|x| x.path == path) {
            Some(x) => x.id,
            None => {
                let id = show.media.iter().map(|x| x.id).max().unwrap_or(0) + 1;
                show.media.push(MediaItem { id, path, thumb: None, ..m.clone() });
                id
            }
        };
        map.push((m.id, id));
    }
    let remap = |id: u32| map.iter().find(|(a, _)| *a == id).map(|(_, b)| *b);

    let mut p = pkg.presentation.clone();
    for s in &mut p.slides {
        for t in &mut s.triggers {
            if let SlideTrigger::Media { media: Some(id) } = t {
                *t = SlideTrigger::Media { media: remap(*id) };
            }
        }
        for e in &mut s.elements {
            e.media = e.media.and_then(remap);
        }
    }
    if let Some(theme) = &pkg.theme {
        if !show.themes.iter().any(|t| t.name == theme.name) {
            let mut t = theme.clone();
            t.background_media = t.background_media.and_then(remap);
            show.themes.push(t);
        }
    }
    let link = SharedLink { file: file.to_string() };
    match replace.and_then(|id| show.presentations.iter().position(|x| x.id == id)) {
        Some(i) => {
            let old = &show.presentations[i];
            p.id = old.id;
            p.library = old.library.clone();
            p.shared = Some(link);
            show.presentations[i] = p;
            show.presentations[i].id
        }
        None => {
            let id = show.presentations.iter().map(|x| x.id).max().unwrap_or(0) + 1;
            p.id = id;
            p.shared = Some(link);
            show.presentations.push(p);
            id
        }
    }
}

/// A safe file name for a shared presentation ("Sunday Announcements 7f3a.pcshare.json").
pub fn file_name(title: &str, unique: u64) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_()&'".contains(c) { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean = if clean.is_empty() { "Presentation".to_string() } else { clean.chars().take(60).collect() };
    format!("{clean} {:04x}{EXTENSION}", unique & 0xffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenter::{ElementKind, MediaKind, PresentationKind, Slide, SlideElement};

    fn media(id: u32, path: &str) -> MediaItem {
        MediaItem { id, name: path.rsplit('/').next().unwrap().into(), path: path.into(), kind: MediaKind::Image, analysis: None, triggers: vec![], settings: Default::default(), thumb: Some("data:".into()) }
    }

    fn home_show() -> Show {
        let mut show = Show {
            media: vec![media(1, "/Users/pastor/Pictures/unused.jpg"), media(2, "/Users/pastor/Pictures/bg.jpg"), media(3, "/Users/pastor/Pictures/logo.png"), media(4, "/Users/pastor/Pictures/theme.jpg")],
            ..Default::default()
        };
        show.themes.push(Theme { name: "Sermon".into(), background_media: Some(4), ..Default::default() });
        let slide = |id: u32, bg: Option<u32>, el: Option<u32>| Slide {
            id,
            label: String::new(),
            text: format!("Point {id}"),
            triggers: bg.map(|m| vec![SlideTrigger::Media { media: Some(m) }]).unwrap_or_default(),
            style: Default::default(),
            elements: el.map(|m| vec![SlideElement { id: 1, kind: ElementKind::Media, media: Some(m), ..Default::default() }]).unwrap_or_default(),
        };
        show.presentations.push(Presentation {
            id: 7,
            title: "Sermon — Week 3".into(),
            kind: PresentationKind::Announcement,
            theme: "Sermon".into(),
            slides: vec![slide(1, Some(2), None), slide(2, None, Some(3)), slide(3, Some(2), None)],
            ..Default::default()
        });
        show
    }

    #[test]
    fn package_takes_only_the_media_it_uses_with_shared_paths() {
        let show = home_show();
        let pkg = package(&show, 7, |m| format!("Media/{}", m.name), 1000, "Pastor's laptop").unwrap();
        assert_eq!(pkg.media.iter().map(|m| m.id).collect::<Vec<_>>(), vec![2, 3, 4]);
        assert_eq!(pkg.media[0].path, "Media/bg.jpg");
        assert!(pkg.media.iter().all(|m| m.thumb.is_none()));
        assert_eq!(pkg.theme.as_ref().unwrap().name, "Sermon");
        assert_eq!(pkg.updated_by, "Pastor's laptop");
        assert!(package(&show, 99, |m| m.name.clone(), 0, "").is_none());
    }

    #[test]
    fn merge_renumbers_reuses_media_and_links() {
        let pkg = package(&home_show(), 7, |m| format!("Media/{}", m.name), 1000, "laptop").unwrap();
        // The main computer already has other presentations and media, one of them the same shared file.
        let mut main = Show { media: vec![media(1, "/Users/av/Dropbox/Church/Media/logo.png"), media(9, "/x/other.mp4")], ..Default::default() };
        main.presentations.push(Presentation { id: 7, title: "Song".into(), ..Default::default() });
        let id = merge(&mut main, &pkg, "/Users/av/Dropbox/Church", "Sermon 0001.pcshare.json", None);
        assert_eq!(id, 8, "new id, the song keeps 7");
        let p = main.presentations.iter().find(|p| p.id == id).unwrap();
        assert_eq!(p.shared.as_ref().unwrap().file, "Sermon 0001.pcshare.json");
        // bg.jpg and theme.jpg are new (ids 10, 11), logo.png is reused (id 1).
        let bg = main.media.iter().find(|m| m.path.ends_with("/Media/bg.jpg")).unwrap();
        assert_eq!(bg.path, "/Users/av/Dropbox/Church/Media/bg.jpg");
        assert_eq!(p.slides[0].triggers, vec![SlideTrigger::Media { media: Some(bg.id) }]);
        assert_eq!(p.slides[1].elements[0].media, Some(1));
        assert_eq!(main.media.len(), 4);
        // The theme came along, pointing at the copied background.
        let theme = main.themes.iter().find(|t| t.name == "Sermon").unwrap();
        assert_eq!(main.media.iter().find(|m| Some(m.id) == theme.background_media).unwrap().name, "theme.jpg");

        // Updated on the other computer: replaced in place, same id, no duplicate media.
        let mut pkg2 = pkg.clone();
        pkg2.presentation.slides.truncate(2);
        pkg2.presentation.title = "Sermon — Week 3 (final)".into();
        let again = merge(&mut main, &pkg2, "/Users/av/Dropbox/Church", "Sermon 0001.pcshare.json", Some(id));
        assert_eq!(again, id);
        assert_eq!(main.presentations.len(), 2);
        let p = main.presentations.iter().find(|p| p.id == id).unwrap();
        assert_eq!((p.slides.len(), p.title.as_str()), (2, "Sermon — Week 3 (final)"));
        assert_eq!(main.media.len(), 4);
    }

    #[test]
    fn an_existing_theme_of_the_same_name_wins() {
        let pkg = package(&home_show(), 7, |m| format!("Media/{}", m.name), 0, "").unwrap();
        let mut main = Show::default();
        main.themes.push(Theme { name: "Sermon".into(), color: "#ffcc00".into(), ..Default::default() });
        merge(&mut main, &pkg, "C:\\Users\\av\\OneDrive\\Church", "f.pcshare.json", None);
        assert_eq!(main.themes.len(), 1);
        assert_eq!(main.themes[0].color, "#ffcc00");
        // Windows folder: backslashes.
        assert!(main.media.iter().any(|m| m.path == "C:\\Users\\av\\OneDrive\\Church\\Media\\bg.jpg"), "{:?}", main.media);
    }

    #[test]
    fn names_and_fingerprints() {
        assert_eq!(file_name("Sunday: Announcements / Dec 14", 0x1_2345), "Sunday Announcements Dec 14 2345.pcshare.json");
        assert_eq!(file_name("???", 1), "Presentation 0001.pcshare.json");
        assert_eq!(fnv64(b""), 0xcbf2_9ce4_8422_2325);
        assert_ne!(fnv64(b"a"), fnv64(b"b"));
        assert_eq!(fnv64(b"hello"), fnv64(b"hello"));
    }
}
