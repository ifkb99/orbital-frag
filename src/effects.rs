//! Shows what happened in the simulation: bodies, guns, rockets, flashes and blasts.
//! Nothing here affects the game.

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    combat::Dead,
    input::PlayerInput,
    player::{LocalPlayer, Player, RADIUS},
    tuning::Tuning,
    weapons::{Exploded, Rocket, Shot, Weapon},
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Looks>().add_systems(
        Update,
        (
            (
                dress_players,
                dress_rockets,
                give_camera_guns,
                turn_visors,
                hide_the_dead,
                show_held_gun,
            ),
            join_flight_path,
            (show_shots, show_explosions, leave_trails),
            fade_puffs,
            fade_blasts,
            fade_flashes,
        )
            .chain()
            .after(crate::view::follow_player),
    );
}

/// Shapes and materials that effects share, so each one is cheap.
#[derive(Resource)]
struct Looks {
    ball: Handle<Mesh>,
    streak: Handle<Mesh>,
    rocket: Handle<Mesh>,
    suit: Handle<StandardMaterial>,
    visor: Handle<StandardMaterial>,
    gun: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
}

impl FromWorld for Looks {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let ball = meshes.add(Sphere::new(1.0).mesh().uv(24, 16));
        // One long and one wide, along the way it points.
        let streak = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let rocket = meshes.add(Cuboid::new(0.12, 0.12, 0.5));

        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut unlit = |r, g, b| {
            materials.add(StandardMaterial {
                base_color: LinearRgba::rgb(r, g, b).into(),
                unlit: true,
                ..default()
            })
        };
        let glow = unlit(1.0, 0.55, 0.15);
        let smoke = unlit(0.28, 0.26, 0.26);
        let spark = unlit(1.0, 0.85, 0.5);
        let mut lit = |r, g, b, roughness| {
            materials.add(StandardMaterial {
                base_color: LinearRgba::rgb(r, g, b).into(),
                perceptual_roughness: roughness,
                ..default()
            })
        };
        Self {
            ball,
            streak,
            rocket,
            // Unlike any asteroid.
            suit: lit(0.25, 0.9, 0.05, 0.6),
            visor: lit(0.02, 0.03, 0.05, 0.15),
            gun: lit(0.12, 0.13, 0.15, 0.5),
            glow,
            smoke,
            spark,
        }
    }
}

// ---- Bodies ----

#[derive(Component)]
struct Visor;

/// Drawn as the ball they really are, so that what you see is what you can hit.
fn dress_players(
    mut commands: Commands,
    new: Query<Entity, (Added<Player>, Without<LocalPlayer>)>,
    looks: Res<Looks>,
) {
    for player in &new {
        commands.entity(player).insert((
            Visibility::default(),
            children![
                (
                    Mesh3d(looks.ball.clone()),
                    MeshMaterial3d(looks.suit.clone()),
                    Transform::from_scale(Vec3::splat(RADIUS)),
                ),
                (
                    Visor,
                    Mesh3d(looks.ball.clone()),
                    MeshMaterial3d(looks.visor.clone()),
                ),
            ],
        ));
    }
}

fn turn_visors(
    players: Query<(&PlayerInput, &Transform), With<Player>>,
    mut visors: Query<(&mut Transform, &ChildOf), (With<Visor>, Without<Player>)>,
) {
    for (mut visor, parent) in &mut visors {
        if let Ok((input, body)) = players.get(parent.parent()) {
            let look = body.rotation.inverse() * input.look;
            *visor = Transform::from_translation(look * Vec3::new(0.0, 0.2, -0.55))
                .with_rotation(look)
                .with_scale(Vec3::new(0.55, 0.35, 0.45));
        }
    }
}

fn hide_the_dead(
    mut players: Query<(&mut Visibility, Has<Dead>), (With<Player>, Without<LocalPlayer>)>,
) {
    for (mut visibility, dead) in &mut players {
        visibility.set_if_neq(if dead {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

// ---- The gun in your hands ----

#[derive(Component)]
struct HeldGun {
    weapon: Weapon,
    /// From 1 right after firing down to 0.
    kick: f32,
}

/// Where the gun sits, seen from the eyes.
const GRIP: Vec3 = Vec3::new(0.24, -0.22, -0.6);
/// The end of the barrel, seen from the eyes.
const MUZZLE: Vec3 = Vec3::new(0.24, -0.2, -0.95);

fn give_camera_guns(
    mut commands: Commands,
    cameras: Query<Entity, Added<Camera3d>>,
    looks: Res<Looks>,
) {
    let part = |position: Vec3, size: Vec3| {
        (
            Mesh3d(looks.streak.clone()),
            MeshMaterial3d(looks.gun.clone()),
            Transform::from_translation(position).with_scale(size),
            NotShadowCaster,
        )
    };
    let held = |weapon| {
        (
            HeldGun { weapon, kick: 0.0 },
            Transform::from_translation(GRIP),
            Visibility::default(),
        )
    };
    for camera in &cameras {
        commands.entity(camera).insert(children![
            (
                held(Weapon::RocketLauncher),
                children![
                    part(Vec3::ZERO, Vec3::new(0.09, 0.09, 0.6)),
                    part(Vec3::new(0.0, 0.0, -0.27), Vec3::new(0.12, 0.12, 0.1)),
                    part(Vec3::new(0.0, -0.09, 0.08), Vec3::new(0.04, 0.12, 0.06)),
                ],
            ),
            (
                held(Weapon::Shotgun),
                children![
                    part(
                        Vec3::new(-0.022, 0.015, -0.08),
                        Vec3::new(0.035, 0.035, 0.5)
                    ),
                    part(Vec3::new(0.022, 0.015, -0.08), Vec3::new(0.035, 0.035, 0.5)),
                    part(Vec3::new(0.0, -0.025, 0.08), Vec3::new(0.06, 0.06, 0.28)),
                ],
            ),
        ]);
    }
}

fn show_held_gun(
    mut guns: Query<(&mut HeldGun, &mut Transform, &mut Visibility)>,
    player: Single<(Entity, &PlayerInput, Has<Dead>), With<LocalPlayer>>,
    mut shots: MessageReader<Shot>,
    time: Res<Time>,
) {
    let (player, input, dead) = *player;
    let fired = shots.read().any(|shot| shot.shooter == player);
    for (mut gun, mut transform, mut visibility) in &mut guns {
        let held = gun.weapon == input.weapon;
        gun.kick = if fired && held {
            1.0
        } else {
            gun.kick * (-9.0 * time.delta_secs()).exp()
        };
        transform.translation = GRIP + Vec3::new(0.0, 0.03, 0.2) * gun.kick;
        transform.rotation = Quat::from_rotation_x(0.35 * gun.kick);
        visibility.set_if_neq(if held && !dead {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

// ---- Shots and blasts ----

/// Shrinks to nothing, then disappears.
#[derive(Component)]
struct Puff {
    age: f32,
    life: f32,
    size: Vec3,
}

/// A fireball that grows and fades.
#[derive(Component)]
struct Blast {
    age: f32,
    radius: f32,
}

const BLAST_LIFE: f32 = 0.35;

/// A light that goes out quickly.
#[derive(Component)]
struct Flash {
    age: f32,
    life: f32,
    intensity: f32,
}

fn flash(at: Vec3, intensity: f32, life: f32, range: f32) -> impl Bundle {
    (
        Flash {
            age: 0.0,
            life,
            intensity,
        },
        PointLight {
            color: Color::srgb(1.0, 0.7, 0.4),
            intensity,
            range,
            ..default()
        },
        Transform::from_translation(at),
    )
}

fn puff(
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    transform: Transform,
    life: f32,
) -> impl Bundle + use<> {
    (
        Puff {
            age: 0.0,
            life,
            size: transform.scale,
        },
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        transform,
        NotShadowCaster,
    )
}

fn show_shots(
    mut commands: Commands,
    mut shots: MessageReader<Shot>,
    players: Query<(&PlayerInput, Has<LocalPlayer>)>,
    camera: Single<&Transform, With<Camera3d>>,
    looks: Res<Looks>,
) {
    for shot in shots.read() {
        let Ok((input, is_local)) = players.get(shot.shooter) else {
            continue;
        };
        // Your own shots should come out of the gun on your screen.
        let (eye, look) = if is_local {
            (camera.translation, camera.rotation)
        } else {
            (shot.from, input.look)
        };
        let muzzle = eye + look * MUZZLE;
        commands.spawn(flash(muzzle, 400_000.0, 0.08, 15.0));
        commands.spawn(puff(
            &looks.ball,
            &looks.spark,
            Transform::from_translation(muzzle).with_scale(Vec3::splat(0.07)),
            0.06,
        ));
        for &end in &shot.pellets {
            let length = muzzle.distance(end);
            let Ok(direction) = Dir3::new(end - muzzle) else {
                continue;
            };
            let streak = Transform::from_translation(muzzle.midpoint(end))
                .looking_to(direction, direction.any_orthonormal_vector())
                .with_scale(Vec3::new(0.012, 0.012, length));
            commands.spawn(puff(&looks.streak, &looks.spark, streak, 0.09));
            let mark = Transform::from_translation(end).with_scale(Vec3::splat(0.12));
            commands.spawn(puff(&looks.ball, &looks.spark, mark, 0.2));
        }
    }
}

/// The visible part of a rocket.
#[derive(Component, Default)]
struct RocketBody {
    age: f32,
}

fn dress_rockets(mut commands: Commands, new: Query<Entity, Added<Rocket>>, looks: Res<Looks>) {
    for rocket in &new {
        commands.entity(rocket).insert((
            Visibility::default(),
            children![(
                RocketBody::default(),
                Mesh3d(looks.rocket.clone()),
                MeshMaterial3d(looks.glow.clone()),
                Transform::from_translation(MUZZLE),
                NotShadowCaster,
            )],
        ));
    }
}

/// Rockets really start at the eyes, so that they hit what you aim at. This makes them
/// look like they leave the gun and then join that path.
fn join_flight_path(mut bodies: Query<(&mut RocketBody, &mut Transform)>, time: Res<Time>) {
    const JOIN_AFTER: f32 = 0.25;
    for (mut body, mut transform) in &mut bodies {
        body.age += time.delta_secs();
        let left = (1.0 - body.age / JOIN_AFTER).max(0.0);
        transform.translation = MUZZLE * left;
    }
}

fn leave_trails(
    mut commands: Commands,
    rockets: Query<(&Transform, &Children), With<Rocket>>,
    bodies: Query<&Transform, With<RocketBody>>,
    looks: Res<Looks>,
    time: Res<Time>,
    mut since_last: Local<f32>,
) {
    const EVERY: f32 = 0.02;
    *since_last += time.delta_secs();
    if *since_last < EVERY {
        return;
    }
    *since_last %= EVERY;
    for (rocket, children) in &rockets {
        for body in bodies.iter_many(children).flatten() {
            let behind = rocket.transform_point(body.translation + Vec3::Z * 0.4);
            let smoke = Transform::from_translation(behind).with_scale(Vec3::splat(0.09));
            commands.spawn(puff(&looks.ball, &looks.smoke, smoke, 0.6));
        }
    }
}

fn show_explosions(
    mut commands: Commands,
    mut explosions: MessageReader<Exploded>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    looks: Res<Looks>,
    tuning: Res<Tuning>,
) {
    for explosion in explosions.read() {
        commands.spawn(flash(explosion.at, 3_000_000.0, 0.3, 40.0));
        commands.spawn((
            Blast {
                age: 0.0,
                // Full size, so you learn how far the damage really reaches.
                radius: tuning.rocket_blast_radius,
            },
            Mesh3d(looks.ball.clone()),
            // Its own material, because each blast fades separately.
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::BLACK,
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                ..default()
            })),
            Transform::from_translation(explosion.at).with_scale(Vec3::ZERO),
            NotShadowCaster,
        ));
        let core = Transform::from_translation(explosion.at).with_scale(Vec3::splat(0.9));
        commands.spawn(puff(&looks.ball, &looks.glow, core, 0.25));
    }
}

fn fade_puffs(
    mut commands: Commands,
    mut puffs: Query<(Entity, &mut Puff, &mut Transform)>,
    time: Res<Time>,
) {
    for (entity, mut puff, mut transform) in &mut puffs {
        puff.age += time.delta_secs();
        if puff.age >= puff.life {
            commands.entity(entity).despawn();
            continue;
        }
        let left = 1.0 - puff.age / puff.life;
        transform.scale = puff.size * left;
        if puff.size.z > 1.0 {
            // Pellet streaks get thinner, not shorter.
            transform.scale.z = puff.size.z;
        }
    }
}

fn fade_blasts(
    mut commands: Commands,
    mut blasts: Query<(
        Entity,
        &mut Blast,
        &mut Transform,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
) {
    for (entity, mut blast, mut transform, material) in &mut blasts {
        blast.age += time.delta_secs();
        let t = blast.age / BLAST_LIFE;
        if t >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        transform.scale = Vec3::splat(blast.radius * (1.0 - (1.0 - t).powi(3)));
        if let Some(mut material) = materials.get_mut(&material.0) {
            let left = (1.0 - t).powi(2);
            material.base_color = (LinearRgba::rgb(0.9, 0.35, 0.08) * left * 0.3).into();
        }
    }
}

fn fade_flashes(
    mut commands: Commands,
    mut flashes: Query<(Entity, &mut Flash, &mut PointLight)>,
    time: Res<Time>,
) {
    for (entity, mut flash, mut light) in &mut flashes {
        flash.age += time.delta_secs();
        if flash.age >= flash.life {
            commands.entity(entity).despawn();
            continue;
        }
        light.intensity = flash.intensity * (1.0 - flash.age / flash.life);
    }
}
