//! Stage display layouts: what the band / speaker sees on a stage confidence monitor, and where.
//! A layout is a set of boxes (positions and sizes as fractions of the screen) showing live information.
//! The app draws them (presenter/StageView.tsx); each stage screen picks a layout (`ScreenOutput::stage_layout`).

/// A saved stage display layout.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct StageLayout {
    pub id: u32,
    pub name: String,
    /// Screen colour ("#rrggbb").
    pub background: String,
    pub items: Vec<StageItem>,
}

/// One box on a stage display.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct StageItem {
    pub id: u32,
    pub kind: StageItemKind,
    /// Left, top, width, height as fractions of the screen (0..1).
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Text size, % of the screen height. Long slide text shrinks to fit its box.
    pub size: f32,
    pub color: String,
    pub align: super::TextAlign,
    pub bold: bool,
    pub visible: bool,
    /// Show the box's caption ("NEXT", "CLOCK"…) above its contents.
    pub caption: bool,
    /// Words for a Notes box.
    pub text: String,
    /// Box background ("" = none).
    pub fill: String,
}

impl Default for StageItem {
    fn default() -> Self {
        Self {
            id: 0,
            kind: StageItemKind::CurrentSlide,
            x: 0.1,
            y: 0.1,
            w: 0.4,
            h: 0.2,
            size: 6.0,
            color: "#ffffff".into(),
            align: super::TextAlign::Left,
            bold: false,
            visible: true,
            caption: false,
            text: String::new(),
            fill: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
pub enum StageItemKind {
    /// The live slide's words.
    #[default]
    CurrentSlide,
    /// The next slide in the running order (arrangement and repeats included).
    NextSlide,
    /// Song title and section ("Goodness of God — Verse 1").
    Title,
    /// The song's key.
    Key,
    Clock,
    /// The running countdown timer.
    Countdown,
    /// The message typed in the Presenter for the stage.
    Message,
    /// The song's order (V1 · C · V2 · C · B) with the current section lit.
    SectionMap,
    /// Time since this song went live.
    SongTimer,
    /// Fixed words typed into the layout (reminders, set list…).
    Notes,
}

/// The layout used when a show has none: the stage display as it always looked, plus the message
/// and the section map.
pub fn default_layout() -> StageLayout {
    use super::TextAlign::{Center, Left, Right};
    use StageItemKind::*;
    let item = |id, kind, x, y, w, h, size: f32, color: &str, align, caption| StageItem {
        id,
        kind,
        x,
        y,
        w,
        h,
        size,
        color: color.into(),
        align,
        caption,
        bold: matches!(kind, Clock | Countdown | Message),
        ..Default::default()
    };
    StageLayout {
        id: 1,
        name: "Band".into(),
        background: "#000000".into(),
        items: vec![
            item(1, Title, 0.03, 0.02, 0.5, 0.07, 3.4, "#9ca3af", Left, false),
            item(2, Key, 0.53, 0.02, 0.12, 0.07, 3.4, "#f59e0b", Left, false),
            item(3, Countdown, 0.62, 0.02, 0.2, 0.07, 3.4, "#f59e0b", Right, false),
            item(4, Clock, 0.82, 0.02, 0.15, 0.07, 3.6, "#e5e7eb", Right, false),
            item(5, CurrentSlide, 0.03, 0.11, 0.94, 0.5, 8.0, "#ffffff", Left, false),
            item(6, NextSlide, 0.03, 0.63, 0.94, 0.27, 5.0, "#9ca3af", Left, true),
            item(7, SectionMap, 0.03, 0.91, 0.94, 0.07, 2.8, "#9ca3af", Left, false),
            StageItem { fill: "#b91c1c".into(), ..item(8, Message, 0.03, 0.63, 0.94, 0.27, 7.0, "#ffffff", Center, false) },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_boxes_fit_on_screen_and_have_unique_ids() {
        let l = default_layout();
        let mut ids: Vec<u32> = l.items.iter().map(|i| i.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), l.items.len());
        for i in &l.items {
            assert!(i.x >= 0.0 && i.y >= 0.0 && i.x + i.w <= 1.0001 && i.y + i.h <= 1.0001, "{:?} off screen", i.kind);
        }
        assert!(l.items.iter().any(|i| i.kind == StageItemKind::NextSlide && i.caption));
    }
}
