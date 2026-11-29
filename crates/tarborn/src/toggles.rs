//! The toggle menu: 0 opens a see-through panel on the right listing every
//! registered toggle, numbered; pressing a toggle's number flips or cycles
//! it; 0 again closes the panel. The game keeps running underneath.
//!
//! The registry only numbers, draws and routes keys. Each toggle's logic
//! stays in the module that owns it:
//!
//! ```ignore
//! app.add_toggle("dressing", "Dressing");          // in the plugin's build
//!
//! fn cycle(mut toggles: ResMut<Toggles>, ...) {     // in an Update system
//!     if toggles.pressed("dressing") { /* cycle */ }
//!     toggles.show("dressing", &name);              // what it is set to now
//! }
//! ```
//!
//! The menu order comes from `assets/toggles.ron`; toggles it doesn't name
//! follow in the order they were added.

use bevy::input::InputSystems;
use bevy::prelude::*;
use serde::Deserialize;

use crate::flow::Screen;
use crate::screens::RunFlow;

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/toggles.ron");
const BUILT_IN: &str = include_str!("../assets/toggles.ron");

/// The digit keys, 0 to 9; the top row and the numpad both work.
const DIGITS: [[KeyCode; 2]; 10] = [
    [KeyCode::Digit0, KeyCode::Numpad0],
    [KeyCode::Digit1, KeyCode::Numpad1],
    [KeyCode::Digit2, KeyCode::Numpad2],
    [KeyCode::Digit3, KeyCode::Numpad3],
    [KeyCode::Digit4, KeyCode::Numpad4],
    [KeyCode::Digit5, KeyCode::Numpad5],
    [KeyCode::Digit6, KeyCode::Numpad6],
    [KeyCode::Digit7, KeyCode::Numpad7],
    [KeyCode::Digit8, KeyCode::Numpad8],
    [KeyCode::Digit9, KeyCode::Numpad9],
];

/// How the panel looks, from `assets/toggles.ron`.
#[derive(Clone, Debug, Deserialize)]
pub struct ToggleLook {
    /// Toggle ids, in menu order.
    pub order: Vec<String>,
    pub title: String,
    /// The line under the toggles.
    pub help: String,
    pub text_size: f32,
    /// Gap from the window's right edge, and the panel's inner padding, in
    /// logical pixels.
    pub margin: f32,
    pub padding: f32,
    /// The panel's width, in logical pixels.
    pub width: f32,
    /// Space between lines, as a share of the text size.
    pub line_gap: f32,
    /// sRGB colors; the background's alpha makes it see-through.
    pub background: (f32, f32, f32, f32),
    pub number_color: (f32, f32, f32),
    pub name_color: (f32, f32, f32),
    pub value_color: (f32, f32, f32),
}

impl ToggleLook {
    fn load() -> Self {
        std::fs::read_to_string(PATH)
            .map_err(|e| e.to_string())
            .and_then(|text| ron::from_str(&text).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| {
                warn!("{PATH}: {e}; using the built-in toggle menu");
                ron::from_str(BUILT_IN).expect("built-in assets/toggles.ron is valid")
            })
    }
}

struct Toggle {
    id: &'static str,
    name: String,
    value: String,
    pressed: bool,
}

/// Every toggle, in menu order, and whether the menu is open.
#[derive(Resource, Default)]
pub struct Toggles {
    entries: Vec<Toggle>,
    open: bool,
}

impl Toggles {
    /// True in the frame the toggle's number was pressed.
    pub fn pressed(&self, id: &str) -> bool {
        self.entries.iter().any(|t| t.id == id && t.pressed)
    }

    /// Sets what the menu shows as the toggle's current setting.
    pub fn show(&mut self, id: &str, value: &str) {
        if let Some(t) = self.entries.iter_mut().find(|t| t.id == id)
            && t.value != value
        {
            t.value = value.to_string();
        }
    }

    fn add(&mut self, id: &'static str, name: &str) {
        if self.entries.iter().all(|t| t.id != id) {
            self.entries.push(Toggle {
                id,
                name: name.to_string(),
                value: String::new(),
                pressed: false,
            });
        }
    }

    /// Puts the toggles `order` names first, in that order.
    fn sort(&mut self, order: &[String]) {
        let rank = |id: &str| order.iter().position(|o| o == id).unwrap_or(order.len());
        // A stable sort keeps unnamed toggles in the order they were added.
        self.entries.sort_by_key(|t| rank(t.id));
    }
}

/// Adds a toggle to the menu. Adding the same id twice adds it once, so
/// two modules can listen to one toggle.
pub trait AddToggle {
    fn add_toggle(&mut self, id: &'static str, name: &str) -> &mut Self;
}

impl AddToggle for App {
    fn add_toggle(&mut self, id: &'static str, name: &str) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<Toggles>()
            .add(id, name);
        self
    }
}

#[derive(Resource)]
struct Look(ToggleLook);

#[derive(Component)]
struct Panel;

/// The row of the menu's `i`th toggle.
#[derive(Component)]
struct Row(usize);

pub struct TogglesPlugin;

impl Plugin for TogglesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toggles>()
            .insert_resource(Look(ToggleLook::load()))
            .add_systems(Startup, spawn_panel)
            // After Bevy reads the keys, before any Update system asks.
            .add_systems(PreUpdate, read_keys.after(InputSystems))
            .add_systems(Update, draw_panel);
    }
}

fn read_keys(
    keys: Res<ButtonInput<KeyCode>>,
    flow: Option<Res<RunFlow>>,
    mut toggles: ResMut<Toggles>,
) {
    for t in &mut toggles.entries {
        t.pressed = false;
    }
    // The start screen takes digits for the seed, so the menu stays shut there.
    if flow.is_some_and(|f| f.0.screen == Screen::Start) {
        toggles.open = false;
        return;
    }
    let pressed = |n: usize| keys.any_just_pressed(DIGITS[n]);
    if pressed(0) {
        toggles.open = !toggles.open;
        return;
    }
    if !toggles.open {
        return;
    }
    for n in 1..DIGITS.len() {
        if pressed(n)
            && let Some(t) = toggles.entries.get_mut(n - 1)
        {
            t.pressed = true;
            info!("toggle {n}: {}", t.name);
        }
    }
}

fn spawn_panel(mut commands: Commands, look: Res<Look>, mut toggles: ResMut<Toggles>) {
    let look = &look.0;
    toggles.sort(&look.order);
    let rgb = |(r, g, b): (f32, f32, f32)| Color::srgb(r, g, b);
    let (r, g, b, a) = look.background;
    let font = || TextFont {
        font_size: bevy::text::FontSize::Px(look.text_size),
        ..default()
    };
    // Only the first nine toggles get a number key.
    let rows = toggles.entries.len().min(DIGITS.len() - 1);
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(look.margin),
                // Centered on the right edge, whatever its height.
                top: Val::Percent(50.0),
                width: Val::Px(look.width),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(look.text_size * look.line_gap),
                padding: UiRect::all(Val::Px(look.padding)),
                ..default()
            },
            UiTransform::from_translation(Val2::percent(0.0, -50.0)),
            BackgroundColor(Color::srgba(r, g, b, a)),
            GlobalZIndex(110),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(look.title.clone()),
                font(),
                TextColor(rgb(look.name_color)),
                Pickable::IGNORE,
            ));
            for i in 0..rows {
                panel
                    .spawn((
                        Row(i),
                        Text::new(format!("{}  ", i + 1)),
                        font(),
                        TextColor(rgb(look.number_color)),
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        row.spawn((TextSpan::default(), font(), TextColor(rgb(look.name_color))));
                        row.spawn((
                            TextSpan::default(),
                            font(),
                            TextColor(rgb(look.value_color)),
                        ));
                    });
            }
            panel.spawn((
                Text::new(look.help.clone()),
                font(),
                TextColor(rgb(look.name_color)),
                Pickable::IGNORE,
            ));
        });
}

fn draw_panel(
    toggles: Res<Toggles>,
    mut panel: Single<&mut Visibility, With<Panel>>,
    rows: Query<(&Row, &Children)>,
    mut spans: Query<&mut TextSpan>,
) {
    panel.set_if_neq(if toggles.open {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !toggles.open {
        return;
    }
    for (row, children) in &rows {
        let Some(t) = toggles.entries.get(row.0) else {
            continue;
        };
        let texts = [format!("{}: ", t.name), t.value.clone()];
        for (child, new) in children.iter().zip(texts) {
            if let Ok(mut span) = spans.get_mut(child)
                && span.0 != new
            {
                span.0 = new;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_from_the_file_then_as_added() {
        let mut t = Toggles::default();
        for id in ["mute", "extra", "look", "mute", "dressing"] {
            t.add(id, id);
        }
        t.sort(&["dressing".into(), "look".into(), "mute".into()]);
        let ids: Vec<_> = t.entries.iter().map(|e| e.id).collect();
        assert_eq!(ids, ["dressing", "look", "mute", "extra"]);
    }

    #[test]
    fn built_in_file_parses() {
        let look: ToggleLook = ron::from_str(BUILT_IN).unwrap();
        assert!(!look.order.is_empty());
    }
}
