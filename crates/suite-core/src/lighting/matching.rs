//! "Match background": which lights follow the picture on the screens, and how it fades.
//!
//! The picture itself is sampled in the main window (`shared/bgmatch.ts`, it needs pixels); the engine
//! owns whether matching is on, for which lights and with what fade, so slides, macros, cues, MIDI,
//! the scene builder and a remote can all switch it.

use crate::show::Show;

/// Default fade for colour changes when the background changes.
pub const DEFAULT_FADE_MS: u32 = 1500;

/// Saved in the show: the owner's choices for "match background".
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct MatchSettings {
    /// Fade (ms) used whenever the background changes, and when matching starts / stops.
    pub fade_ms: u32,
    /// Per-group choice, overriding the group's role.
    pub groups: Vec<GroupFollow>,
    /// Per-light choice, overriding its groups.
    pub fixtures: Vec<FixtureFollow>,
}

impl Default for MatchSettings {
    fn default() -> Self {
        Self { fade_ms: DEFAULT_FADE_MS, groups: Vec::new(), fixtures: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GroupFollow {
    pub group: String,
    pub follow: bool,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FixtureFollow {
    pub fixture: u32,
    pub follow: bool,
}

/// "Match background on / off" as an action (slide trigger, macro step, cue option, command).
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct MatchAction {
    pub on: bool,
    /// Fade (ms); `None` = the show's setting.
    pub fade_ms: Option<u32>,
    /// Only these groups (empty = the show's choice of lights).
    pub groups: Vec<String>,
}

/// What the engine is doing (sent to the windows; the main window runs the sampler).
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MatchState {
    pub fixtures: Vec<u32>,
    pub fade_ms: u32,
}

/// Does this group follow the background (the owner's choice, else its role)?
pub fn group_follows(show: &Show, group: &str) -> bool {
    if let Some(c) = show.match_background.groups.iter().find(|g| g.group.eq_ignore_ascii_case(group)) {
        return c.follow;
    }
    show.groups.iter().find(|g| g.name.eq_ignore_ascii_case(group)).is_none_or(|g| g.role().follows_background())
}

/// Does this light follow the background? Its own choice wins; otherwise it follows unless one of
/// its groups doesn't (a front-wash light that's also in "All Lights" stays out).
pub fn fixture_follows(show: &Show, fixture: u32) -> bool {
    if let Some(c) = show.match_background.fixtures.iter().find(|f| f.fixture == fixture) {
        return c.follow;
    }
    show.groups.iter().filter(|g| g.fixtures.contains(&fixture)).all(|g| group_follows(show, &g.name))
}

/// The lights that follow: exactly the named groups when given (an action's target override),
/// else the show's choice. Unknown group names are returned as the second value.
pub fn match_fixtures(show: &Show, groups: &[String]) -> (Vec<u32>, Vec<String>) {
    if groups.is_empty() {
        return (show.fixtures.iter().map(|f| f.id).filter(|id| fixture_follows(show, *id)).collect(), Vec::new());
    }
    let mut ids = Vec::new();
    let mut unknown = Vec::new();
    for name in groups {
        match show.groups.iter().find(|g| g.name.eq_ignore_ascii_case(name) || g.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))) {
            Some(g) => g.fixtures.iter().for_each(|id| {
                if !ids.contains(id) {
                    ids.push(*id)
                }
            }),
            None => unknown.push(name.clone()),
        }
    }
    (ids, unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::GroupRole;

    fn ids_of(show: &Show, group: &str) -> Vec<u32> {
        show.groups.iter().find(|g| g.name == group).unwrap().fixtures.clone()
    }

    #[test]
    fn roles_are_guessed_from_names() {
        assert_eq!(GroupRole::guess("Front Wash"), GroupRole::FrontWash);
        assert_eq!(GroupRole::guess("House Lights"), GroupRole::House);
        assert_eq!(GroupRole::guess("Followspot"), GroupRole::Spot);
        assert_eq!(GroupRole::guess("Back Wall"), GroupRole::BackWall);
        assert_eq!(GroupRole::guess("Side Walls"), GroupRole::Side);
        assert_eq!(GroupRole::guess("Movers"), GroupRole::Effects);
        assert_eq!(GroupRole::guess("Backlights"), GroupRole::Stage);
    }

    #[test]
    fn default_excludes_house_front_and_spots() {
        let show = crate::demo::demo_show();
        let (ids, unknown) = match_fixtures(&show, &[]);
        assert!(unknown.is_empty());
        for f in ids_of(&show, "Front Wash") {
            assert!(!ids.contains(&f), "front wash keeps lighting faces");
        }
        for f in ids_of(&show, "Back Wall").into_iter().chain(ids_of(&show, "Movers")) {
            assert!(ids.contains(&f));
        }
    }

    #[test]
    fn owner_choices_override_roles() {
        let mut show = crate::demo::demo_show();
        let front = ids_of(&show, "Front Wash");
        let wall = ids_of(&show, "Back Wall");
        // Include the front wash, leave out the back wall, but keep one curtain in.
        show.match_background.groups = vec![GroupFollow { group: "Front Wash".into(), follow: true }, GroupFollow { group: "back wall".into(), follow: false }];
        show.match_background.fixtures = vec![FixtureFollow { fixture: wall[0], follow: true }];
        let (ids, _) = match_fixtures(&show, &[]);
        assert!(front.iter().all(|f| ids.contains(f)));
        assert!(ids.contains(&wall[0]) && !ids.contains(&wall[1]));
        // A role set by hand beats the name.
        show.match_background.groups.clear();
        show.groups.iter_mut().find(|g| g.name == "Front Wash").unwrap().role = Some(GroupRole::Stage);
        assert!(match_fixtures(&show, &[]).0.contains(&front[0]));
        // An action's target override: exactly those groups (aliases work), unknown names reported.
        let (ids, unknown) = match_fixtures(&show, &["curtains".into(), "balcony".into()]);
        assert_eq!(ids, wall);
        assert_eq!(unknown, vec!["balcony".to_string()]);
    }
}
