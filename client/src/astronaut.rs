//! What players look like: an astronaut with the gun they hold, and boots that glow while
//! they're on.
//!
//! Everything but the gun and the hands is inside the [`Hitbox`](orbifrag_core::player::Hitbox),
//! which turns with them a little sooner than they're seen to.

use avian3d::prelude::LinearVelocity;
use bevy::{
    asset::RenderAssetUsages, light::NotShadowCaster, mesh::PrimitiveTopology,
    platform::collections::HashMap, prelude::*,
};
use orbifrag_core::{
    combat::Dead,
    controls::PlayerInput,
    hammer::Hammer,
    items::Item,
    player::{Grounded, LocalPlayer, Player, facing},
    simulation::CurrentTick,
    weapons::Weapon,
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Glows>()
        .init_resource::<Paints>()
        .init_resource::<Wardrobe>()
        .add_systems(
            PostUpdate,
            (
                dress_players,
                repaint,
                hide_bodies,
                move_figures,
                move_limbs,
                glow,
            )
                .chain()
                .after(crate::view::follow_player)
                .before(TransformSystems::Propagate),
        );
}

// ---- Something that glows ----

/// A soft spot of light that always faces you. Its size is in its [`Transform`].
#[derive(Component)]
pub struct Glow {
    pub size: f32,
}

#[derive(Resource)]
pub struct Glows {
    pub spot: Handle<Mesh>,
    pub items: [Handle<StandardMaterial>; 4],
}

impl FromWorld for Glows {
    fn from_world(world: &mut World) -> Self {
        let spot = world.resource_mut::<Assets<Mesh>>().add(spot());
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut light = |color: LinearRgba| {
            materials.add(StandardMaterial {
                base_color: color.into(),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                ..default()
            })
        };
        Self {
            spot,
            items: Item::ALL.map(|it| light(crate::items::color(it) * 0.5)),
        }
    }
}

/// A disc of radius 1 that fades out towards its edge.
fn spot() -> Mesh {
    const SIDES: usize = 24;
    /// How far out each ring is, and how bright.
    const RINGS: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.25, 0.6),
        (0.5, 0.24),
        (0.75, 0.06),
        (1.0, 0.0),
    ];

    let corner = |(out, light): (f32, f32), side: usize| {
        let (sin, cos) = (side as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
        (
            Vec3::new(cos * out, sin * out, 0.0),
            [light, light, light, 1.0],
        )
    };
    let mut corners = Vec::new();
    for rings in RINGS.windows(2) {
        for side in 0..SIDES {
            let [a, b, c, d] = [(0, side), (1, side), (1, side + 1), (0, side + 1)]
                .map(|(ring, side)| corner(rings[ring], side));
            corners.extend([a, b, c, a, c, d]);
        }
    }
    let (positions, colors): (Vec<_>, Vec<_>) = corners.into_iter().unzip();
    let normals = vec![Vec3::Z; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// Turns them towards you. Larger with distance, so that you can tell from the next asteroid.
fn glow(
    mut glows: Query<(&Glow, &mut Transform, &ChildOf)>,
    parents: Query<(&Transform, Option<&ChildOf>), Without<Glow>>,
    camera: Single<&Transform, (With<Camera3d>, Without<Glow>)>,
) {
    for (glow, mut transform, parent) in &mut glows {
        // This runs before anything knows where it is in the world.
        let mut place = Transform::from_translation(transform.translation);
        let mut next = Some(parent.parent());
        while let Some((parent, above)) = next.and_then(|it| parents.get(it).ok()) {
            place = *parent * place;
            next = above.map(ChildOf::parent);
        }
        let away = camera.translation.distance(place.translation);
        transform.rotation = place.rotation.inverse() * camera.rotation;
        transform.scale = Vec3::splat(glow.size.max(away * 0.03));
    }
}

// ---- Colours ----

/// What tells players apart: the colour of the suit's trim and of the boots while they're on.
/// Everything else about the suit stays the same, so that it's always clear what's a player.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    pub trim: LinearRgba,
    pub boots: LinearRgba,
}

impl Paint {
    /// When everyone is on their own. Unlike any asteroid.
    pub const ALONE: Self = Self {
        trim: LinearRgba::rgb(0.25, 0.9, 0.05),
        boots: LinearRgba::rgb(0.1, 0.65, 1.0),
    };

    /// For teams, in this order. Each one far from the others, from the asteroids, and from
    /// the red of health packs.
    pub const TEAMS: [Self; 4] = [
        Self {
            trim: LinearRgba::rgb(0.95, 0.3, 0.02),
            boots: LinearRgba::rgb(1.0, 0.45, 0.05),
        },
        Self {
            trim: LinearRgba::rgb(0.05, 0.3, 0.95),
            boots: LinearRgba::rgb(0.1, 0.65, 1.0),
        },
        Self {
            trim: LinearRgba::rgb(0.9, 0.8, 0.05),
            boots: LinearRgba::rgb(1.0, 0.9, 0.2),
        },
        Self {
            trim: LinearRgba::rgb(0.6, 0.1, 0.9),
            boots: LinearRgba::rgb(0.8, 0.3, 1.0),
        },
    ];
}

impl Default for Paint {
    fn default() -> Self {
        Self::ALONE
    }
}

/// The materials that come from a [`Paint`].
#[derive(Debug, Clone, PartialEq)]
struct Coats {
    trim: Handle<StandardMaterial>,
    /// The soles of boots that are on.
    lit: Handle<StandardMaterial>,
    halo: Handle<StandardMaterial>,
}

/// Which of the [`Coats`] something wears.
#[derive(Component, Debug, Clone, Copy)]
enum Painted {
    Trim,
    Halo,
}

/// Each colour is made only once, however many players wear it.
#[derive(Resource, Default)]
struct Paints(Vec<(Paint, Coats)>);

impl Paints {
    fn coats(&mut self, paint: Paint, materials: &mut Assets<StandardMaterial>) -> Coats {
        if let Some((_, coats)) = self.0.iter().find(|(it, _)| *it == paint) {
            return coats.clone();
        }
        let coats = Coats {
            trim: materials.add(StandardMaterial {
                base_color: paint.trim.into(),
                perceptual_roughness: 0.6,
                ..default()
            }),
            lit: materials.add(StandardMaterial {
                base_color: (paint.boots * 1.5).into(),
                unlit: true,
                ..default()
            }),
            halo: materials.add(StandardMaterial {
                base_color: paint.boots.into(),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                ..default()
            }),
        };
        self.0.push((paint, coats.clone()));
        coats
    }
}

/// When a figure is new, or its player's [`Paint`] changes.
fn repaint(
    players: Query<Ref<Paint>>,
    mut figures: Query<(Entity, &mut Figure, &ChildOf)>,
    mut parts: Query<
        (
            Option<&Painted>,
            Option<&Limb>,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        Or<(With<Painted>, With<Limb>)>,
    >,
    children: Query<&Children>,
    mut paints: ResMut<Paints>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (figure, mut dressed, parent) in &mut figures {
        let Ok(paint) = players.get(parent.parent()) else {
            continue;
        };
        if dressed.coats.is_some() && !paint.is_changed() {
            continue;
        }
        let coats = paints.coats(*paint, &mut materials);
        for part in children.iter_descendants(figure) {
            let Ok((painted, limb, mut material)) = parts.get_mut(part) else {
                continue;
            };
            let wanted = match (painted, limb) {
                (Some(Painted::Halo), _) => &coats.halo,
                (Some(Painted::Trim), _) | (_, Some(Limb::Knee(_))) => &coats.trim,
                _ => continue,
            };
            material.0 = wanted.clone();
        }
        dressed.coats = Some(coats);
    }
}

// ---- The suit ----

/// Shapes and materials that everyone shares.
#[derive(Resource)]
struct Wardrobe {
    ball: Handle<Mesh>,
    /// Reaches 1 up from its middle to its end, and is 1 thick.
    tube: Handle<Mesh>,
    block: Handle<Mesh>,
    suit: Handle<StandardMaterial>,
    visor: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    orange: Handle<StandardMaterial>,
    yellow: Handle<StandardMaterial>,
}

impl FromWorld for Wardrobe {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let ball = meshes.add(Sphere::new(1.0).mesh().uv(20, 14));
        let tube = meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(12));
        let block = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut paint = |r, g, b, roughness| {
            materials.add(StandardMaterial {
                base_color: LinearRgba::rgb(r, g, b).into(),
                perceptual_roughness: roughness,
                ..default()
            })
        };
        Self {
            ball,
            tube,
            block,
            suit: paint(0.78, 0.8, 0.84, 0.7),
            visor: paint(0.02, 0.03, 0.05, 0.15),
            dark: paint(0.06, 0.065, 0.08, 0.5),
            wood: paint(0.35, 0.14, 0.05, 0.7),
            orange: paint(0.95, 0.2, 0.03, 0.5),
            yellow: paint(0.9, 0.6, 0.05, 0.5),
        }
    }
}

/// The astronaut, as a child of the player. Looks towards -Z, and Y goes through the head.
#[derive(Component)]
struct Figure {
    /// How far into two steps they are, in radians.
    stride: f32,
    feet: [Vec3; 2],
    /// How far a hammer's head is raised, in radians.
    tilt: f32,
    pose: Pose,
    /// Once it's painted.
    coats: Option<Coats>,
}

/// Where the parts are that move, seen from the [`Figure`].
#[derive(Debug, Default, Clone, Copy)]
struct Pose {
    look: Quat,
    gun: Vec3,
    /// Which way it points. Only a hammer isn't always where they look.
    grip: Quat,
    /// Left, then right. From where they're attached over the joint to the end.
    arms: [[Vec3; 3]; 2],
    legs: [[Vec3; 3]; 2],
}

#[derive(Component, Debug, Clone, Copy)]
enum Limb {
    Visor,
    Gun(Weapon),
    /// Of the left or right arm, from this joint to the next.
    Arm(usize, usize),
    Leg(usize, usize),
    /// A round joint.
    Elbow(usize),
    Hand(usize),
    Knee(usize),
    Boot(usize),
}

/// The parts of a boot that show whether it's on.
#[derive(Component)]
struct Sole;

/// In the middle between both feet.
#[derive(Component)]
struct Halo;

const HEAD: Vec3 = Vec3::new(0.0, 0.58, 0.0);
/// Where the gun turns around when they look up and down.
const SHOULDER: Vec3 = Vec3::new(0.27, 0.45, -0.1);
/// From there to the middle of the gun.
const REACH: f32 = 0.42;
const ARM: f32 = 0.36;
const LEG: f32 = 0.27;
const ARM_WIDTH: f32 = 0.085;
const LEG_WIDTH: f32 = 0.115;

fn dress_players(
    mut commands: Commands,
    new: Query<Entity, Added<Player>>,
    looks: Res<Wardrobe>,
    glows: Res<Glows>,
) {
    let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3, size: Vec3| {
        (
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(size),
        )
    };
    let v = Vec3::new;
    for player in &new {
        (commands.entity(player))
            .insert(Visibility::default())
            .insert_if_new(Paint::default());
        let figure = Figure {
            stride: 0.0,
            tilt: 0.0,
            feet: [standing_foot(0), standing_foot(1)],
            pose: default(),
            coats: None,
        };
        let mut body = commands.spawn((
            figure,
            Transform::default(),
            Visibility::default(),
            ChildOf(player),
        ));
        body.with_children(|body| {
            let ball = &looks.ball;
            let block = &looks.block;
            // Helmet, chest and hips.
            body.spawn(part(ball, &looks.suit, HEAD, Vec3::splat(0.3)));
            body.spawn(part(
                ball,
                &looks.suit,
                v(0.0, 0.14, 0.0),
                v(0.35, 0.33, 0.27),
            ));
            body.spawn(part(
                ball,
                &looks.suit,
                v(0.0, -0.17, 0.0),
                v(0.27, 0.2, 0.23),
            ));
            body.spawn(part(
                block,
                &looks.dark,
                v(0.0, 0.12, -0.25),
                v(0.24, 0.16, 0.08),
            ));
            // The jump pak, with a tank on each side.
            body.spawn((
                Painted::Trim,
                part(block, &looks.dark, v(0.0, 0.2, 0.36), v(0.46, 0.56, 0.24)),
            ));
            for side in [-1.0, 1.0] {
                body.spawn(part(
                    ball,
                    &looks.dark,
                    v(side * 0.15, -0.1, 0.37),
                    v(0.09, 0.1, 0.09),
                ));
                body.spawn((
                    Painted::Trim,
                    part(
                        ball,
                        &looks.dark,
                        v(side * 0.37, 0.28, 0.0),
                        Vec3::splat(0.15),
                    ),
                ));
            }

            let mut limb = |limb: Limb, mesh, material, size| {
                body.spawn((limb, part(mesh, material, Vec3::ZERO, size)))
                    .id()
            };
            limb(Limb::Visor, ball, &looks.visor, v(0.24, 0.17, 0.15));
            for side in 0..2 {
                for half in 0..2 {
                    limb(Limb::Arm(side, half), &looks.tube, &looks.suit, Vec3::ONE);
                    limb(Limb::Leg(side, half), &looks.tube, &looks.suit, Vec3::ONE);
                }
                limb(Limb::Elbow(side), ball, &looks.suit, Vec3::splat(ARM_WIDTH));
                limb(
                    Limb::Knee(side),
                    ball,
                    &looks.dark,
                    Vec3::splat(LEG_WIDTH * 1.1),
                );
                limb(Limb::Hand(side), ball, &looks.dark, Vec3::splat(0.1));
            }
            for side in 0..2 {
                body.spawn((
                    Limb::Boot(side),
                    Transform::default(),
                    Visibility::default(),
                ))
                .with_children(|boot| {
                    boot.spawn(part(
                        block,
                        &looks.dark,
                        v(0.0, -0.06, -0.04),
                        v(0.22, 0.18, 0.36),
                    ));
                    boot.spawn((
                        Sole,
                        part(
                            block,
                            &looks.dark,
                            v(0.0, -0.15, -0.04),
                            v(0.25, 0.06, 0.39),
                        ),
                    ));
                    boot.spawn((
                        Sole,
                        part(
                            &looks.tube,
                            &looks.dark,
                            v(0.0, 0.07, 0.02),
                            v(0.145, 0.05, 0.145),
                        ),
                    ));
                });
            }
            for weapon in Weapon::ALL {
                body.spawn((
                    Limb::Gun(weapon),
                    Transform::default(),
                    Visibility::default(),
                ))
                .with_children(|gun| {
                    for (mesh, material, at, size) in gun_parts(weapon, &looks) {
                        gun.spawn(part(mesh, material, at, size));
                    }
                });
            }
            body.spawn((
                Halo,
                Painted::Halo,
                Glow { size: 0.75 },
                Mesh3d(glows.spot.clone()),
                MeshMaterial3d::<StandardMaterial>::default(),
                Transform::default(),
                NotShadowCaster,
            ));
        });
    }
}

/// Larger than they would be, and each with a shape and a colour of its own, because you
/// should see from far away what's about to hit you. The barrel points towards -Z.
fn gun_parts(
    weapon: Weapon,
    looks: &Wardrobe,
) -> Vec<(&Handle<Mesh>, &Handle<StandardMaterial>, Vec3, Vec3)> {
    let v = Vec3::new;
    let block = &looks.block;
    match weapon {
        // A thick tube with something orange in it.
        Weapon::RocketLauncher => vec![
            (block, &looks.dark, v(0.0, 0.0, 0.05), v(0.2, 0.2, 1.0)),
            (
                block,
                &looks.orange,
                v(0.0, 0.0, -0.46),
                v(0.27, 0.27, 0.16),
            ),
            (block, &looks.orange, v(0.0, 0.0, 0.52), v(0.25, 0.25, 0.1)),
            (block, &looks.dark, v(-0.13, 0.12, -0.1), v(0.06, 0.1, 0.16)),
        ],
        // Two barrels side by side, with wood.
        Weapon::Shotgun => vec![
            (
                block,
                &looks.dark,
                v(-0.045, 0.03, -0.22),
                v(0.075, 0.075, 0.68),
            ),
            (
                block,
                &looks.dark,
                v(0.045, 0.03, -0.22),
                v(0.075, 0.075, 0.68),
            ),
            (block, &looks.wood, v(0.0, -0.04, -0.2), v(0.19, 0.09, 0.3)),
            (block, &looks.dark, v(0.0, 0.0, 0.15), v(0.14, 0.15, 0.22)),
            (block, &looks.wood, v(0.0, -0.05, 0.36), v(0.1, 0.16, 0.26)),
        ],
        // A thin barrel, and a large box of bullets below.
        Weapon::MachineGun => vec![
            (block, &looks.dark, v(0.0, 0.03, -0.38), v(0.06, 0.06, 0.5)),
            (block, &looks.dark, v(0.0, 0.0, 0.05), v(0.14, 0.19, 0.5)),
            (
                block,
                &looks.yellow,
                v(0.0, -0.2, -0.02),
                v(0.17, 0.24, 0.2),
            ),
            (block, &looks.dark, v(0.0, 0.14, 0.02), v(0.04, 0.06, 0.2)),
        ],
        // A long handle with a heavy head across it.
        Weapon::Hammer => vec![
            (block, &looks.wood, v(0.0, 0.0, -0.35), v(0.07, 0.07, 1.4)),
            (block, &looks.dark, v(0.0, 0.0, -1.05), v(0.24, 0.5, 0.24)),
            (block, &looks.yellow, v(0.0, 0.0, -1.05), v(0.26, 0.1, 0.26)),
        ],
    }
}

/// You can't see the dead, or yourself from the inside.
pub fn hide_bodies(
    mut players: Query<(&mut Visibility, Has<Dead>, Has<LocalPlayer>), With<Player>>,
) {
    for (mut visibility, dead, is_local) in &mut players {
        visibility.set_if_neq(if dead || is_local {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

// ---- How it moves ----

fn left_or_right(side: usize) -> f32 {
    [-1.0, 1.0][side]
}

/// Where the ankle is.
fn standing_foot(side: usize) -> Vec3 {
    Vec3::new(left_or_right(side) * 0.17, -0.72, 0.02)
}

/// Where the feet want to be at this moment.
fn feet(stride: f32, velocity: Vec3, on_ground: bool, boots: bool, seconds: f32) -> [Vec3; 2] {
    let flat = velocity.reject_from(Vec3::Y);
    [0, 1].map(|side| {
        let stand = standing_foot(side);
        if on_ground {
            let (sin, cos) = (stride + side as f32 * std::f32::consts::PI).sin_cos();
            let step = flat / 9.0 * 0.32;
            let step = step.clamp_length_max(0.32);
            stand + step * sin + Vec3::Y * cos.max(0.0) * step.length() * 0.6
        } else if boots {
            // Reaching for the ground.
            stand + Vec3::new(0.0, 0.1, -0.12 + 0.2 * side as f32)
        } else {
            // Nothing pulls at them.
            let sway = (seconds * 1.3 + side as f32 * 2.0).sin() * 0.05;
            stand
                + Vec3::new(
                    left_or_right(side) * 0.05,
                    0.2 + sway,
                    0.3 - 0.12 * side as f32,
                )
        }
    })
}

/// The joint in the middle, for two halves of the same length. Straight if it's too far.
fn bend(from: Vec3, to: Vec3, half: f32, towards: Vec3) -> Vec3 {
    let way = to - from;
    let out = (half * half - way.length_squared() / 4.0).max(0.0).sqrt();
    from.midpoint(to)
        + towards
            .reject_from(way.normalize_or(Vec3::Y))
            .normalize_or_zero()
            * out
}

fn pose(look: Quat, tilt: f32, feet: [Vec3; 2]) -> Pose {
    let grip = look * Quat::from_rotation_x(tilt);
    let gun = SHOULDER + look * Vec3::NEG_Z * REACH;
    let hands = [
        gun + grip * Vec3::new(-0.04, -0.1, -0.22),
        gun + grip * Vec3::new(0.04, -0.12, 0.2),
    ];
    Pose {
        look,
        gun,
        grip,
        arms: [0, 1].map(|side| {
            let shoulder = Vec3::new(left_or_right(side) * 0.37, 0.27, -0.02);
            let towards = Vec3::new(left_or_right(side), -1.2, 0.2);
            [
                shoulder,
                bend(shoulder, hands[side], ARM, towards),
                hands[side],
            ]
        }),
        legs: [0, 1].map(|side| {
            let hip = Vec3::new(left_or_right(side) * 0.15, -0.22, 0.0);
            [hip, bend(hip, feet[side], LEG, Vec3::NEG_Z), feet[side]]
        }),
    }
}

fn move_figures(
    mut figures: Query<(&mut Figure, &mut Transform, &ChildOf)>,
    players: Query<
        (
            &PlayerInput,
            &Transform,
            &LinearVelocity,
            &Grounded,
            &Visibility,
            &Hammer,
        ),
        Without<Figure>,
    >,
    tick: Res<CurrentTick>,
    time: Res<Time>,
) {
    /// How quickly they turn and move their feet. Higher is quicker.
    const EAGER: f32 = 16.0;

    let dt = time.delta_secs();
    let part = 1.0 - (-EAGER * dt).exp();
    for (mut figure, mut transform, parent) in &mut figures {
        let Ok((input, body, velocity, grounded, visibility, hammer)) =
            players.get(parent.parent())
        else {
            continue;
        };
        if *visibility == Visibility::Hidden {
            continue;
        }
        let level = body.rotation.inverse();
        let look = level * input.look;
        // Like their hitbox, a little later.
        transform.rotation = transform.rotation.slerp(facing(look, Vec3::Y), part);
        let turned_back = transform.rotation.inverse();
        let velocity = turned_back * level * velocity.0;
        let speed = velocity.reject_from(Vec3::Y).length();
        figure.stride = (figure.stride + speed * dt * 2.2) % std::f32::consts::TAU;
        let wanted = feet(
            figure.stride,
            velocity,
            grounded.0,
            input.boots,
            time.elapsed_secs(),
        );
        // While running they have to keep up.
        let part = if grounded.0 { part.max(0.6) } else { part };
        for (foot, wanted) in figure.feet.iter_mut().zip(wanted) {
            *foot = foot.lerp(wanted, part);
        }
        let tilt = match input.weapon {
            Weapon::Hammer => hammer.stage(*tick).tilt(),
            _ => 0.0,
        };
        figure.tilt = figure.tilt.lerp(tilt, 1.0 - (-22.0 * dt).exp());
        // Guns are always level, also right after putting a hammer away.
        let tilt = if input.weapon == Weapon::Hammer {
            figure.tilt
        } else {
            0.0
        };
        figure.pose = pose(turned_back * look, tilt, figure.feet);
    }
}

fn move_limbs(
    figures: Query<(Entity, &Figure, &ChildOf)>,
    players: Query<(&PlayerInput, &Visibility), Without<Limb>>,
    mut limbs: Query<
        (&Limb, &mut Transform, &mut Visibility, &ChildOf, &Children),
        Without<Figure>,
    >,
    mut simple: Query<(&Limb, &mut Transform, &ChildOf), (Without<Children>, Without<Figure>)>,
    mut halos: Query<
        (&mut Transform, &mut Visibility, &ChildOf),
        (With<Halo>, Without<Limb>, Without<PlayerInput>),
    >,
    mut soles: Query<&mut MeshMaterial3d<StandardMaterial>, With<Sole>>,
    looks: Res<Wardrobe>,
) {
    let shown: HashMap<Entity, (Pose, &PlayerInput, Option<&Coats>)> = (figures.iter())
        .filter_map(|(figure, it, parent)| {
            let (input, visibility) = players.get(parent.parent()).ok()?;
            let shown = (it.pose, input, it.coats.as_ref());
            (*visibility != Visibility::Hidden).then_some((figure, shown))
        })
        .collect();
    for (limb, mut transform, mut visibility, parent, children) in &mut limbs {
        let Some((pose, input, coats)) = shown.get(&parent.parent()) else {
            continue;
        };
        match *limb {
            Limb::Gun(weapon) => {
                transform.translation = pose.gun;
                transform.rotation = pose.grip;
                visibility.set_if_neq(if weapon == input.weapon {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
            Limb::Boot(side) => {
                transform.translation = pose.legs[side][2];
                let wanted = match coats {
                    Some(coats) if input.boots => &coats.lit,
                    _ => &looks.dark,
                };
                for child in children {
                    if let Ok(mut material) = soles.get_mut(*child)
                        && material.0 != *wanted
                    {
                        material.0 = wanted.clone();
                    }
                }
            }
            _ => {}
        }
    }
    let between = |[from, to]: [Vec3; 2], width: f32| {
        let (way, length) = (to - from).normalize_and_length();
        Transform {
            translation: from.midpoint(to),
            rotation: Quat::from_rotation_arc(Vec3::Y, way),
            scale: Vec3::new(width, length, width),
        }
    };
    for (limb, mut transform, parent) in &mut simple {
        let Some((pose, ..)) = shown.get(&parent.parent()) else {
            continue;
        };
        match *limb {
            Limb::Visor => {
                transform.translation = HEAD + pose.look * Vec3::new(0.0, 0.02, -0.19);
                transform.rotation = pose.look;
            }
            Limb::Arm(side, half) => {
                *transform = between(
                    [pose.arms[side][half], pose.arms[side][half + 1]],
                    ARM_WIDTH,
                );
            }
            Limb::Leg(side, half) => {
                *transform = between(
                    [pose.legs[side][half], pose.legs[side][half + 1]],
                    LEG_WIDTH,
                );
            }
            Limb::Elbow(side) => transform.translation = pose.arms[side][1],
            Limb::Hand(side) => transform.translation = pose.arms[side][2],
            Limb::Knee(side) => transform.translation = pose.legs[side][1],
            Limb::Gun(_) | Limb::Boot(_) => {}
        }
    }
    for (mut transform, mut visibility, parent) in &mut halos {
        let Some((pose, input, _)) = shown.get(&parent.parent()) else {
            continue;
        };
        transform.translation = pose.legs[0][2].midpoint(pose.legs[1][2]) - Vec3::Y * 0.1;
        visibility.set_if_neq(if input.boots {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orbifrag_core::player;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<Glows>()
            .init_resource::<Paints>()
            .init_resource::<Wardrobe>()
            .add_systems(Update, (dress_players, repaint).chain());
        app
    }

    /// What each painted part of someone wears: the trim, the halo, and the soles once lit.
    fn colours(app: &mut App, player: Entity) -> Vec<LinearRgba> {
        let world = app.world_mut();
        let mut parts = world.query::<(
            &MeshMaterial3d<StandardMaterial>,
            Option<&Painted>,
            Option<&Limb>,
        )>();
        let mut figures = world.query::<(Entity, &Figure, &ChildOf)>();
        let (figure, dressed, _) = (figures.iter(world))
            .find(|(_, _, parent)| parent.parent() == player)
            .unwrap();
        let lit = dressed.coats.as_ref().unwrap().lit.clone();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let colour =
            |it: &Handle<StandardMaterial>| materials.get(it).unwrap().base_color.to_linear();
        let mut found = vec![colour(&lit)];
        let descendants: Vec<Entity> = {
            let mut children = world.query::<&Children>();
            let mut all = vec![figure];
            let mut i = 0;
            while i < all.len() {
                if let Ok(it) = children.get(world, all[i]) {
                    all.extend(it.iter());
                }
                i += 1;
            }
            all
        };
        for part in descendants {
            if let Ok((material, painted, limb)) = parts.get(world, part)
                && (painted.is_some() || matches!(limb, Some(Limb::Knee(_))))
            {
                let materials = world.resource::<Assets<StandardMaterial>>();
                found.push(materials.get(&material.0).unwrap().base_color.to_linear());
            }
        }
        found
    }

    fn painted_with(paint: Paint) -> Vec<LinearRgba> {
        let boots = paint.boots;
        let mut wanted = vec![boots * 1.5, paint.trim, paint.trim, paint.trim];
        wanted.extend([paint.trim, paint.trim, boots]);
        wanted
    }

    #[test]
    fn players_wear_their_paint_whenever_they_get_it() {
        let mut app = app();
        // Painted before they're dressed, like the dummies, and after.
        let early = app
            .world_mut()
            .spawn((player::body(Vec3::ZERO), Paint::TEAMS[0]))
            .id();
        let late = app.world_mut().spawn(player::body(Vec3::X * 5.0)).id();
        app.update();
        app.update();
        assert_eq!(colours(&mut app, early), painted_with(Paint::TEAMS[0]));
        assert_eq!(colours(&mut app, late), painted_with(Paint::ALONE));
        app.world_mut().entity_mut(late).insert(Paint::TEAMS[2]);
        app.update();
        assert_eq!(colours(&mut app, late), painted_with(Paint::TEAMS[2]));
        // And the same colours are only made once.
        assert_eq!(app.world().resource::<Paints>().0.len(), 3);
    }
}
