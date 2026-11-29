//! The build label: a small, faint line in the top-left corner, on every
//! screen, saying which build this is ("Early Access v0.1.0 - 4289891 -
//! 2026-11-29"), so a screenshot or a bug report names the build it came
//! from. The commit and its date are stamped by `build.rs`; the look and
//! the wording come from `assets/version.ron`.

use bevy::prelude::*;
use serde::Deserialize;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/version.ron");
const BUILT_IN: &str = include_str!("../assets/version.ron");

/// What gets filled into the label's `format`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("TARBORN_GIT_SHA");
pub const BUILD_DATE: &str = env!("TARBORN_BUILD_DATE");

/// How the label looks, from `assets/version.ron`.
#[derive(Clone, Debug, Deserialize)]
pub struct VersionLook {
    pub show: bool,
    /// The text; `{version}`, `{sha}` and `{date}` are filled in.
    pub format: String,
    pub text_size: f32,
    /// Gaps from the window's left and top edges, in logical pixels.
    pub left: f32,
    pub top: f32,
    /// sRGBA; the alpha keeps it faint.
    pub color: (f32, f32, f32, f32),
}

impl VersionLook {
    fn load() -> Self {
        std::fs::read_to_string(PATH)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str(&text).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| {
                warn!("{PATH}: {e}; using the built-in version label");
                ron::from_str(BUILT_IN).expect("built-in assets/version.ron is valid")
            })
    }

    /// The label's text for this build.
    pub fn text(&self) -> String {
        fill(&self.format, VERSION, GIT_SHA, BUILD_DATE)
    }
}

fn fill(format: &str, version: &str, sha: &str, date: &str) -> String {
    format
        .replace("{version}", version)
        .replace("{sha}", sha)
        .replace("{date}", date)
}

pub struct VersionPlugin;

impl Plugin for VersionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_label);
    }
}

fn spawn_label(mut commands: Commands) {
    let look = VersionLook::load();
    info!("build: {}", look.text());
    if !look.show {
        return;
    }
    let (r, g, b, a) = look.color;
    commands.spawn((
        Text::new(look.text()),
        TextFont {
            font_size: bevy::text::FontSize::Px(look.text_size),
            ..default()
        },
        TextColor(Color::srgba(r, g, b, a)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(look.left),
            top: Val::Px(look.top),
            ..default()
        },
        // Above the menus and their dimmed backdrops, so every screen has it.
        GlobalZIndex(120),
        Pickable::IGNORE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_file_parses() {
        let look: VersionLook = ron::from_str(BUILT_IN).unwrap();
        assert!(look.format.contains("{sha}"));
    }

    #[test]
    fn fills_the_build() {
        let text = fill("v{version} {sha} {date}", "0.1.0", "abc1234", "2026-11-29");
        assert_eq!(text, "v0.1.0 abc1234 2026-11-29");
    }

    #[test]
    fn build_is_stamped() {
        assert!(!GIT_SHA.is_empty() && !BUILD_DATE.is_empty());
    }
}
