//! The Bevy side of the run loop in [`crate::flow`]: reads the menu keys,
//! pad and pointer, builds stages off the main thread, and draws the start,
//! loading, pause, transition and run-over screens over the world.

// std's wall clock panics in the browser; this one doesn't.
use web_time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use tarborn_sim::Sim;

use crate::flow::{BUILT_IN, Flow, MAX_SEED, Mode, Order, RunParams, Screen, Signal};
use crate::rooms::{self, Exit};
use crate::{Game, Room};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/run.ron");
/// Pale type on black, as in the Pitch look.
const INK: Color = Color::srgb(0.92, 0.9, 0.86);
const DIM_INK: Color = Color::srgb(0.6, 0.58, 0.55);
const BRIGHT_INK: Color = Color::srgb(1.0, 0.82, 0.4);
/// The most menu lines any screen has.
const MENU_LINES: usize = 10;
/// How far the stick must lean to move a menu cursor.
const STICK_STEP: f32 = 0.6;

#[derive(Resource)]
pub struct RunFlow(pub Flow);

/// Signals for the flow, gathered from input and the simulation.
#[derive(Resource, Default)]
pub struct Signals(pub Vec<Signal>);

#[derive(Resource, Default)]
struct Loading(Option<Task<Built>>);

/// A stage or chunk built off the main thread, or why it couldn't be.
type Built = Result<(Sim, Option<Exit>), String>;

#[derive(Component)]
struct Overlay;

/// The overlay's texts other than the menu lines.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Label {
    Title,
    /// Loading progress, run stats.
    Lines,
    /// What the keys do.
    Help,
}

/// Menu line `i` of the current screen's menu.
#[derive(Component)]
struct MenuLine(usize);

pub struct ScreensPlugin;

impl Plugin for ScreensPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RunFlow(Flow::new(load_params(), random_seed())))
            .init_resource::<Signals>()
            .init_resource::<Loading>()
            .add_systems(Startup, (spawn_ui, spawn_caption))
            .add_systems(
                Update,
                (
                    screen_input,
                    run_flow,
                    poll_loading,
                    update_ui,
                    update_caption,
                )
                    .chain()
                    .before(crate::follow_camera),
            );
    }
}

fn load_params() -> RunParams {
    std::fs::read_to_string(PATH)
        .map_err(|e| e.to_string())
        .and_then(|text| ron::from_str(&text).map_err(|e| e.to_string()))
        .unwrap_or_else(|e| {
            warn!("{PATH}: {e}; using the built-in run parameters");
            ron::from_str(BUILT_IN).expect("built-in run.ron is valid")
        })
}

fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    tarborn_pcg::Rng::new(nanos).next_u64() % 1_000_000
}

fn screen_input(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    flow: Res<RunFlow>,
    mut signals: ResMut<Signals>,
    mut stick: Local<IVec2>,
) {
    let flow = &flow.0;
    let pads = |button: GamepadButton| gamepads.iter().any(|pad| pad.just_pressed(button));
    let back = keys.just_pressed(KeyCode::Escape)
        || pads(GamepadButton::Start)
        || pads(GamepadButton::Select);
    if back {
        signals.0.push(Signal::Back);
    }
    if flow.menu().is_empty() {
        return;
    }
    // The stick moves the cursor once each time it leans past the threshold.
    let lean = gamepads
        .iter()
        .map(|pad| pad.left_stick())
        .fold(
            Vec2::ZERO,
            |a, b| if b.length() > a.length() { b } else { a },
        );
    let now = IVec2::new(
        (lean.x > STICK_STEP) as i32 - (lean.x < -STICK_STEP) as i32,
        (lean.y > STICK_STEP) as i32 - (lean.y < -STICK_STEP) as i32,
    );
    let flick = |axis: i32, before: i32| if axis != before { axis } else { 0 };
    let (dx, dy) = (flick(now.x, stick.x), flick(now.y, stick.y));
    *stick = now;
    let moves = [
        (
            Signal::Up,
            [KeyCode::ArrowUp, KeyCode::KeyW],
            GamepadButton::DPadUp,
            dy > 0,
        ),
        (
            Signal::Down,
            [KeyCode::ArrowDown, KeyCode::KeyS],
            GamepadButton::DPadDown,
            dy < 0,
        ),
        (
            Signal::Left,
            [KeyCode::ArrowLeft, KeyCode::KeyA],
            GamepadButton::DPadLeft,
            dx < 0,
        ),
        (
            Signal::Right,
            [KeyCode::ArrowRight, KeyCode::KeyD],
            GamepadButton::DPadRight,
            dx > 0,
        ),
    ];
    for (signal, keys_for, button, flicked) in moves {
        if keys.any_just_pressed(keys_for) || pads(button) || flicked {
            signals.0.push(signal);
        }
    }
    if keys.any_just_pressed([
        KeyCode::Space,
        KeyCode::KeyJ,
        KeyCode::Enter,
        KeyCode::NumpadEnter,
    ]) || pads(GamepadButton::South)
    {
        signals.0.push(Signal::Confirm);
    }
    // The seed can also be typed.
    if flow.screen == Screen::Start {
        let mut seed = flow.seed;
        let digits = [
            KeyCode::Digit0,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        for (i, key) in digits.into_iter().enumerate() {
            if keys.just_pressed(key) && seed <= MAX_SEED / 10 {
                seed = seed * 10 + i as u64;
            }
        }
        if keys.just_pressed(KeyCode::Backspace) {
            seed /= 10;
        }
        if seed != flow.seed {
            signals.0.push(Signal::Seed(seed));
        }
    }
}

fn run_flow(
    time: Res<Time>,
    mut flow: ResMut<RunFlow>,
    mut signals: ResMut<Signals>,
    mut game: ResMut<Game>,
    mut loading: ResMut<Loading>,
    mut ratings: Option<ResMut<crate::music::Ratings>>,
    mut editing: ResMut<crate::editor::EditSession>,
) {
    let incoming = std::mem::take(&mut signals.0);
    let orders = flow.0.update(time.delta_secs(), &incoming);
    for order in orders {
        match order {
            Order::Load {
                stage,
                seed,
                health,
            } => {
                let params = flow.0.params.clone();
                let id = params.stages[stage].clone();
                info!("loading stage {} ({id}) of seed {seed}", stage + 1);
                // Each stage of a run gets its own seed from the run's.
                let stage_seed = seed
                    .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    .wrapping_add(stage as u64);
                let task = AsyncComputeTaskPool::get().spawn(async move {
                    let (mut sim, exit) = rooms::load_stage(
                        &id,
                        stage_seed,
                        params.exit_depth,
                        params.seal_thickness,
                    )?;
                    if let Some(health) = health {
                        sim.health = health.clamp(1, sim.max_health + sim.combat.overheal_cap);
                    }
                    Ok((sim, Some(exit)))
                });
                loading.0 = Some(task);
            }
            Order::LoadChunk(path) => {
                let params = flow.0.params.clone();
                info!("loading chunk {path}");
                let task = AsyncComputeTaskPool::get().spawn(async move {
                    rooms::load_chunk(&path, params.exit_depth, params.seal_thickness)
                });
                loading.0 = Some(task);
            }
            Order::LoadTutorial => {
                info!("loading the tutorial");
                let params = flow.0.params.clone();
                let task = AsyncComputeTaskPool::get().spawn(async move {
                    let (sim, exit) =
                        rooms::load_tutorial(params.exit_depth, params.seal_thickness)?;
                    Ok((sim, Some(exit)))
                });
                loading.0 = Some(task);
            }
            Order::ScanChunks => flow.0.chunks = rooms::chunk_files(),
            Order::OpenEditor => crate::editor::open(&mut editing),
            Order::OpenRoom(id) => *game = Game::new(Room::from_id(&id)),
            Order::RandomSeed => signals.0.push(Signal::Seed(random_seed())),
            // The telemetry hook: every screen change is logged.
            Order::Entered(screen) => info!("run: {screen:?}"),
            Order::RateMusic { stage, rating } => {
                info!("run: music of stage {} rated {rating:+}", stage + 1);
                if let Some(ratings) = &mut ratings {
                    ratings.0.push((stage, rating));
                }
            }
        }
    }
}

fn poll_loading(
    mut loading: ResMut<Loading>,
    mut game: ResMut<Game>,
    mut signals: ResMut<Signals>,
) {
    let Some(task) = &mut loading.0 else {
        return;
    };
    let Some(result) = block_on(poll_once(task)) else {
        return;
    };
    loading.0 = None;
    match result {
        Ok((sim, exit)) => {
            *game = Game::stage(sim, exit);
            signals.0.push(Signal::Loaded);
        }
        Err(e) => {
            error!("can't load: {e}");
            signals.0.push(Signal::Failed(e));
        }
    }
}

fn spawn_ui(mut commands: Commands, flow: Res<RunFlow>) {
    let p = &flow.0.params;
    let font = |size: f32| TextFont {
        font_size: bevy::text::FontSize::Px(size),
        ..default()
    };
    commands
        .spawn((
            Overlay,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(p.text_size * 0.8),
                ..default()
            },
            BackgroundColor(Color::BLACK.with_alpha(0.0)),
            GlobalZIndex(100),
        ))
        .with_children(|root| {
            // The menu holds still while the texts around it change: the
            // space above and below it is split evenly whatever they hold,
            // the title and lines grow up from the menu, and the help grows
            // down from it. So a help that wraps to two lines moves nothing.
            let around = |justify_content| Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_basis: Val::Px(0.0),
                min_height: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                justify_content,
                align_items: AlignItems::Center,
                row_gap: Val::Px(p.text_size * 0.8),
                ..default()
            };
            root.spawn(around(JustifyContent::End))
                .with_children(|above| {
                    above.spawn((
                        Label::Title,
                        Text::new(""),
                        font(p.title_size),
                        TextColor(INK),
                    ));
                    above.spawn((
                        Label::Lines,
                        Text::new(""),
                        font(p.text_size),
                        TextColor(DIM_INK),
                        TextLayout::justify(Justify::Center),
                    ));
                });
            root.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(p.text_size * 0.4),
                ..default()
            })
            .with_children(|menu| {
                for i in 0..MENU_LINES {
                    menu.spawn((
                        MenuLine(i),
                        Text::new(""),
                        font(p.text_size * 1.25),
                        TextColor(DIM_INK),
                        Node {
                            padding: UiRect::axes(Val::Px(p.text_size), Val::Px(2.0)),
                            ..default()
                        },
                    ))
                    .observe(
                        move |_: On<PointerMove>,
                              flow: Res<RunFlow>,
                              mut signals: ResMut<Signals>| {
                            let first = flow.0.menu_first(MENU_LINES);
                            signals.0.push(Signal::Hover(first + i));
                        },
                    )
                    .observe(
                        move |_: On<PointerClick>,
                              flow: Res<RunFlow>,
                              mut signals: ResMut<Signals>| {
                            let first = flow.0.menu_first(MENU_LINES);
                            signals.0.push(Signal::Pick(first + i));
                        },
                    );
                }
            });
            root.spawn(around(JustifyContent::Start))
                .with_children(|below| {
                    below.spawn((
                        Label::Help,
                        Text::new(""),
                        font(p.text_size * 0.75),
                        TextColor(DIM_INK),
                        TextLayout::justify(Justify::Center),
                    ));
                });
        });
}

fn update_ui(
    flow: Res<RunFlow>,
    mut overlay: Single<&mut BackgroundColor, With<Overlay>>,
    mut labels: Query<(&Label, &mut Text), Without<MenuLine>>,
    mut menu: Query<(&MenuLine, &mut Text, &mut TextColor, &mut Visibility), Without<Label>>,
) {
    let flow = &flow.0;
    let t = &flow.params.texts;
    overlay.0 = Color::BLACK.with_alpha(flow.fade());
    let (head, body) = match flow.screen {
        Screen::Start => (t.title.clone(), flow.error.clone().unwrap_or_default()),
        Screen::Chunks => (t.chunks.clone(), flow.error.clone().unwrap_or_default()),
        Screen::Paused => (t.paused.clone(), String::new()),
        Screen::Loading => (
            String::new(),
            match flow.mode {
                Mode::Chunk(i) => format!(
                    "{} {}",
                    t.loading,
                    flow.chunks.get(i).map_or("", String::as_str)
                ),
                Mode::Tutorial => t.loading_tutorial.clone(),
                _ => format!(
                    "{} {} / {}",
                    t.loading,
                    flow.stage + 1,
                    flow.params.stages.len()
                ),
            },
        ),
        Screen::RunOver => {
            let s = flow.stats;
            let total = s.time as u32;
            (
                if s.won { &t.cleared } else { &t.died }.clone(),
                format!(
                    "{} {}\n{} {}:{:02}\n{} {}\n{} {}",
                    t.seed,
                    flow.seed,
                    t.time,
                    total / 60,
                    total % 60,
                    t.stages,
                    s.cleared,
                    t.best_combo,
                    s.best_combo,
                ),
            )
        }
        Screen::Playing | Screen::Transition | Screen::Editor => (String::new(), String::new()),
    };
    let items = flow.menu();
    let tip = match items.get(flow.cursor) {
        Some(crate::flow::Item::Seed) => format!("{}\n{}", t.seed_help, t.menu_help),
        Some(_) => t.menu_help.clone(),
        None => String::new(),
    };
    for (label, mut text) in &mut labels {
        let new = match label {
            Label::Title => head.clone(),
            Label::Lines => body.clone(),
            Label::Help => tip.clone(),
        };
        set(&mut text, new);
    }
    // A long menu shows the lines around the cursor, with marks for the rest.
    let first = flow.menu_first(MENU_LINES);
    let more_above = first > 0;
    let more_below = first + MENU_LINES < items.len();
    for (line, mut text, mut color, mut shown) in &mut menu {
        let index = first + line.0;
        let Some(&item) = items.get(index) else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        shown.set_if_neq(Visibility::Inherited);
        let chosen = index == flow.cursor;
        let edge = (line.0 == 0 && more_above) || (line.0 == MENU_LINES - 1 && more_below);
        let label = flow.label(item);
        set(
            &mut text,
            match (chosen, edge) {
                (true, _) => format!("> {label} <"),
                (false, true) => "...".to_string(),
                (false, false) => label,
            },
        );
        color.set_if_neq(TextColor(if chosen { BRIGHT_INK } else { DIM_INK }));
    }
}

/// Changes a text only when it differs, so Bevy doesn't re-lay it out.
fn set(text: &mut Mut<Text>, new: String) {
    if text.0 != new {
        text.0 = new;
    }
}

/// True when the game is in a debug room rather than a run.
pub fn in_room(flow: &Flow) -> bool {
    matches!(flow.mode, Mode::Room(_))
}

/// The panel that shows a tutorial sign's words.
#[derive(Component)]
struct CaptionPanel;

/// The panel's title and words.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum CaptionText {
    Title,
    Words,
}

fn spawn_caption(mut commands: Commands, flow: Res<RunFlow>) {
    let c = flow.0.params.caption;
    let (r, g, b) = c.title;
    let (wr, wg, wb) = c.words;
    let (br, bg, bb, ba) = c.background;
    let font = |size: f32| TextFont {
        font_size: bevy::text::FontSize::Px(size),
        ..default()
    };
    commands
        .spawn((
            CaptionPanel,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(c.top),
                left: Val::Percent(50.0),
                max_width: Val::Px(c.max_width),
                // Centered on the middle of the screen.
                margin: UiRect::left(Val::Px(-c.max_width * 0.5)),
                width: Val::Px(c.max_width),
                padding: UiRect::all(Val::Px(c.padding)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(c.padding * 0.5),
                ..default()
            },
            BackgroundColor(Color::srgba(br, bg, bb, 0.0)),
            Visibility::Hidden,
            GlobalZIndex(5),
        ))
        .with_children(|p| {
            p.spawn((
                CaptionText::Title,
                Text::new(""),
                font(c.title_size),
                TextColor(Color::srgb(r, g, b)),
            ));
            p.spawn((
                CaptionText::Words,
                Text::new(""),
                font(c.text_size),
                TextColor(Color::srgb(wr, wg, wb)),
                TextLayout::justify(Justify::Center),
            ));
        });
    let _ = ba;
}

/// Shows the words of the tutorial sign the blob is nearest to, while it is
/// within the sign's reach, and fades the panel out otherwise.
fn update_caption(
    time: Res<Time>,
    flow: Res<RunFlow>,
    game: Res<Game>,
    mut shown: Local<f32>,
    mut last: Local<usize>,
    mut panel: Query<(&mut BackgroundColor, &mut Visibility), With<CaptionPanel>>,
    mut texts: Query<(&CaptionText, &mut Text, &mut TextColor)>,
) {
    let c = flow.0.params.caption;
    let near = (flow.0.screen == Screen::Playing)
        .then(|| {
            let at = game.sim.blob.center();
            game.exit.as_ref().and_then(|exit| {
                exit.notices
                    .iter()
                    .map(|(n, notice)| (*n, notice, notice.at.distance(at)))
                    .filter(|(_, notice, d)| *d <= notice.reach)
                    .min_by(|a, b| a.2.total_cmp(&b.2))
            })
        })
        .flatten();
    if let (Some((number, notice, _)), Some(exit)) = (near, game.exit.as_ref()) {
        *last = number;
        for (kind, mut text, _) in &mut texts {
            let new = match kind {
                CaptionText::Title => format!("{number}. {}", notice.title),
                CaptionText::Words => notice.text.clone(),
            };
            set(&mut text, new);
        }
        let _ = exit;
    }
    let target = if near.is_some() { 1.0 } else { 0.0 };
    let step = time.delta_secs() / c.fade.max(1e-3);
    *shown = if *shown < target {
        (*shown + step).min(target)
    } else {
        (*shown - step).max(target)
    };
    let (br, bg, bb, ba) = c.background;
    for (mut background, mut visibility) in &mut panel {
        background.0 = Color::srgba(br, bg, bb, ba * *shown);
        visibility.set_if_neq(if *shown > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (kind, _, mut color) in &mut texts {
        let (r, g, b) = match kind {
            CaptionText::Title => c.title,
            CaptionText::Words => c.words,
        };
        color.0 = Color::srgba(r, g, b, *shown);
    }
}
