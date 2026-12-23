//! Against motion sickness: a visor that keeps still while everything else turns, edges that go
//! dark in a fast turn, and turning upright without a jolt (`look.rs`). All behind one switch, so
//! that a key can compare the two while flying.
//!
//! What usually makes people sick, the game never had: no shaking, no bobbing, no blur.

use bevy::window::CursorOptions;
use bevy::{prelude::*, window::PrimaryWindow};
use orbifrag_core::player::LocalPlayer;

use crate::{
    input::is_captured,
    keys::{Action, just_pressed},
    look::Unseen,
    settings::LocalSettings,
    view::follow_player,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Unseen>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (toggle, show_visor))
        .add_systems(PostUpdate, darken_edges.after(follow_player));
}

/// One side of the frame around the view.
#[derive(Component)]
struct Visor;

/// Dark at the edges of the screen, where you see things rush by.
#[derive(Component)]
struct Edges;

fn spawn(mut commands: Commands) {
    /// Both under everything else on the screen, and the visor stays bright.
    const EDGES: GlobalZIndex = GlobalZIndex(-2);
    const VISOR: GlobalZIndex = GlobalZIndex(-1);
    const COLOR: Color = Color::srgba(0.55, 0.8, 0.9, 0.4);

    commands.spawn((
        Name::new("Dark edges"),
        Edges,
        EDGES,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            display: Display::None,
            ..default()
        },
        BackgroundGradient::default(),
    ));
    for is_left in [true, false] {
        // Beside the texts in the corners and what's at the bottom, not through them.
        let mut side = Node {
            position_type: PositionType::Absolute,
            top: percent(20),
            height: percent(60),
            width: vmin(12),
            display: Display::None,
            align_items: AlignItems::Center,
            ..default()
        };
        let (line, round) = (px(3), vmin(12));
        if is_left {
            side.left = vmin(4);
            side.border = UiRect::left(line);
            side.border_radius = BorderRadius::left(round);
            side.justify_content = JustifyContent::FlexStart;
        } else {
            side.right = vmin(4);
            side.border = UiRect::right(line);
            side.border_radius = BorderRadius::right(round);
            side.justify_content = JustifyContent::FlexEnd;
        }
        commands.spawn((
            Name::new("Visor"),
            Visor,
            VISOR,
            side,
            BorderColor::all(COLOR),
            // Which way is level.
            children![(
                Node {
                    width: vmin(3),
                    height: line,
                    ..default()
                },
                BackgroundColor(COLOR),
            )],
        ));
    }
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    typing: Option<Res<crate::chat::Typing>>,
    mut settings: ResMut<LocalSettings>,
) {
    if is_captured(&cursor)
        && !typing.is_some_and(|it| it.is_open())
        && just_pressed(&settings.keys, Action::Comfort, &keys, &mouse)
    {
        settings.comfort = !settings.comfort;
    }
}

fn show_visor(
    settings: Res<LocalSettings>,
    playing: Query<(), With<LocalPlayer>>,
    mut visor: Query<&mut Node, With<Visor>>,
) {
    let shown = settings.comfort && settings.visor && !playing.is_empty();
    for mut side in &mut visor {
        show(&mut side, shown);
    }
}

fn show(node: &mut Mut<Node>, shown: bool) {
    let wanted = if shown { Display::Flex } else { Display::None };
    if node.display != wanted {
        node.display = wanted;
    }
}

/// How fast the view has been turning, evened out over a moment.
#[derive(Debug, Default, Clone, Copy)]
struct Turning {
    /// Both in degrees a second.
    rolling: f32,
    looking: f32,
    /// From 0 to 1.
    dark: f32,
}

impl Turning {
    /// `turn` is what the view did in this frame, around its own axes, in radians.
    fn after(self, turn: Vec3, dt: f32) -> Self {
        // Rolling is what the eyes take worst, and nobody rolls to aim. Looking around counts
        // later and only when it lasts, so that a quick flick at someone hides nothing.
        const ROLL: (f32, f32) = (20.0, 80.0);
        const LOOK: (f32, f32) = (200.0, 600.0);
        const ROLL_SECONDS: f32 = 0.1;
        const LOOK_SECONDS: f32 = 0.3;
        const CLEARING_SECONDS: f32 = 0.4;

        if dt <= 0.0 {
            return self;
        }
        let towards = |old: f32, new: f32, seconds: f32| old.lerp(new, 1.0 - (-dt / seconds).exp());
        let speed = |radians: f32| radians.to_degrees() / dt;
        let part =
            |speed: f32, (from, to): (f32, f32)| ((speed - from) / (to - from)).clamp(0.0, 1.0);
        let rolling = towards(self.rolling, speed(turn.z.abs()), ROLL_SECONDS);
        let looking = towards(self.looking, speed(turn.xy().length()), LOOK_SECONDS);
        let wanted = part(rolling, ROLL).max(part(looking, LOOK));
        Self {
            rolling,
            looking,
            // Those have been evened out already. Only clearing up takes its time.
            dark: wanted.max(towards(self.dark, 0.0, CLEARING_SECONDS)),
        }
    }
}

/// How the view turned around its own axes, in radians, other than along with the ground.
fn seen_turn(last: Quat, now: Quat, carried: Quat) -> Vec3 {
    let turn = (carried * last).inverse() * now;
    // The short way around.
    let turn = if turn.w < 0.0 { -turn } else { turn };
    turn.to_scaled_axis()
}

fn darken_edges(
    camera: Single<&Transform, With<Camera3d>>,
    playing: Query<(), With<LocalPlayer>>,
    edges: Single<(&mut Node, &mut BackgroundGradient), With<Edges>>,
    settings: Res<LocalSettings>,
    time: Res<Time>,
    unseen: Res<Unseen>,
    mut last: Local<Option<Quat>>,
    mut turning: Local<Turning>,
) {
    let now = camera.rotation;
    let turn = match last.replace(now) {
        Some(last) if unseen.since_cut > 0.0 => seen_turn(last, now, unseen.carried),
        _ => Vec3::ZERO,
    };
    *turning = turning.after(turn, time.delta_secs());

    let (mut node, mut gradient) = edges.into_inner();
    let dark = if settings.comfort && !playing.is_empty() {
        turning.dark * settings.dark_edges
    } else {
        0.0
    };
    let shown = dark > 0.01;
    show(&mut node, shown);
    if shown {
        *gradient = tunnel(dark);
    }
}

/// Clear in the middle and dark at the edges, closer to the middle the darker it is.
fn tunnel(dark: f32) -> BackgroundGradient {
    // Where it starts and where it's darkest. 100 is the middle of each side of the screen, and
    // the corners are at 141.
    let (start, end) = (100.0.lerp(30.0, dark), 150.0.lerp(85.0, dark));
    let black = |alpha| Color::BLACK.with_alpha(alpha);
    BackgroundGradient::from(RadialGradient {
        shape: RadialGradientShape::ClosestCorner,
        stops: vec![
            ColorStop::percent(black(0.0), start),
            ColorStop::percent(black((1.4 * dark).min(1.0)), end),
        ],
        ..default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How dark it gets at most in this many seconds of turning, in degrees a second.
    fn darkest(turn: Vec3, seconds: f32, fps: f32) -> f32 {
        let dt = 1.0 / fps;
        let frames = (seconds * fps) as usize;
        let step = turn * dt * 1f32.to_radians();
        (0..frames)
            .fold(Turning::default(), |it, _| it.after(step, dt))
            .dark
    }

    #[test]
    fn rolling_darkens_the_edges_and_aiming_does_not() {
        for fps in [30.0, 60.0, 240.0] {
            // Holding a roll key.
            assert!(darkest(Vec3::Z * 86.0, 0.5, fps) > 0.7);
            // A flick at someone beside you, and following someone.
            assert_eq!(darkest(Vec3::Y * 600.0, 0.1, fps), 0.0);
            assert_eq!(darkest(Vec3::Y * 90.0, 3.0, fps), 0.0);
            // Spinning around.
            assert!(darkest(Vec3::Y * 700.0, 1.0, fps) > 0.8);
        }
    }

    #[test]
    fn running_around_a_small_asteroid_is_no_turn() {
        // Sideways at 9 m/s, where the ground curves with a radius of 5 m.
        let dt = 1.0 / 60.0;
        let up = |i: f32| Quat::from_rotation_z(-9.0 / 5.0 * dt * i) * Vec3::Y;
        let (mut look, mut turning) = (Quat::IDENTITY, Turning::default());
        for i in 0..120 {
            let (before, i) = (look, i as f32);
            look = crate::look::carried(before, up(i), up(i + 1.0), 0.0);
            let carried = look * before.inverse();
            turning = turning.after(seen_turn(before, look, carried), dt);
            assert_eq!(turning.dark, 0.0);
            // Without that it would count as rolling fast.
            assert!(seen_turn(before, look, Quat::IDENTITY).z.abs() / dt > 1.5);
        }
    }

    #[test]
    fn it_clears_up_soon_after() {
        let rolling = Turning {
            rolling: 86.0,
            looking: 0.0,
            dark: 0.8,
        };
        let after = (0..90).fold(rolling, |it, _| it.after(Vec3::ZERO, 1.0 / 60.0));
        assert!(after.dark < 0.05, "{after:?}");
    }
}
