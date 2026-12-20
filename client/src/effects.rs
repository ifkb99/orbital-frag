//! Shows what happened in the simulation: bodies, guns, shots, flashes and blasts.
//! Nothing here affects the game.

use bevy::{
    light::NotShadowCaster,
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use orbifrag_core::{
    combat::Dead,
    controls::{Controls, PlayerInput},
    grapple::Grapple,
    pak::Pak,
    player::{LocalPlayer, Player, RADIUS},
    simulation::{CurrentTick, TICK_RATE},
    tuning::Tuning,
    weapons::{Exploded, Gun, InFlight, Shot, Struck, Weapon},
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Looks>().add_systems(
        PostUpdate,
        (
            (
                dress_players,
                show_projectiles,
                give_camera_guns,
                turn_visors,
                hide_bodies,
                show_held_gun,
                show_ropes,
            ),
            (
                show_shots,
                show_strikes,
                show_explosions,
                leave_trails,
                show_bursts,
            ),
            fade_puffs,
            fade_blasts,
            fade_flashes,
        )
            .chain()
            .after(crate::view::follow_player)
            .before(TransformSystems::Propagate),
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
    rope: Handle<StandardMaterial>,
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
        let rope = unlit(0.25, 0.85, 1.0);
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
            rope,
        }
    }
}

// ---- Bodies ----

#[derive(Component)]
struct Visor;

/// Drawn as the ball they really are, so that what you see is what you can hit.
fn dress_players(mut commands: Commands, new: Query<Entity, Added<Player>>, looks: Res<Looks>) {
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

/// You can't see the dead, or yourself from the inside.
fn hide_bodies(mut players: Query<(&mut Visibility, Has<Dead>, Has<LocalPlayer>), With<Player>>) {
    for (mut visibility, dead, is_local) in &mut players {
        visibility.set_if_neq(if dead || is_local {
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
    /// From 0 to 1, where it's held down low to be reloaded.
    lowered: f32,
    /// From 1 right after a rocket went in down to 0.
    nudge: f32,
    /// The reload it was on in the last frame, by the tick it ends on.
    loading: Option<u32>,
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
            HeldGun {
                weapon,
                kick: 0.0,
                lowered: 0.0,
                nudge: 0.0,
                loading: None,
            },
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
            (
                held(Weapon::MachineGun),
                children![
                    part(Vec3::new(0.0, 0.02, -0.12), Vec3::new(0.03, 0.03, 0.5)),
                    part(Vec3::new(0.0, 0.0, 0.1), Vec3::new(0.06, 0.08, 0.34)),
                    part(Vec3::new(-0.05, -0.03, 0.04), Vec3::new(0.06, 0.07, 0.1)),
                ],
            ),
        ]);
    }
}

fn show_held_gun(
    mut guns: Query<(&mut HeldGun, &mut Transform, &mut Visibility)>,
    player: Option<Single<(Entity, &Gun, Has<Dead>), With<LocalPlayer>>>,
    controls: Res<Controls>,
    tick: Res<CurrentTick>,
    mut shots: MessageReader<Shot>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    /// In ticks.
    const LOWERING: u32 = 16;

    let dt = time.delta_secs();
    // There's nobody to hold one in the menu.
    let reload = player.as_ref().and_then(|player| player.1.reload);
    // Whether another one goes in after this. Holding the trigger shoots it right away.
    let goes_on = player.as_ref().is_some_and(|player| {
        let loaded = player.1.loaded(controls.weapon, &tuning);
        controls.weapon.loads_one_by_one()
            && !controls.fire
            && loaded.is_some_and(|(left, fit)| left + 1 < fit)
    });
    // Comes up from below after switching, and arrives when it can shoot.
    let raised = (player.as_ref()).map_or(1.0, |player| player.1.raised(controls.weapon, tick.0));
    let (player, dead) = player.map_or((None, true), |player| (Some(player.0), player.2));
    let fired = shots.read().any(|shot| Some(shot.shooter) == player);
    for (mut gun, mut transform, mut visibility) in &mut guns {
        let held = gun.weapon == controls.weapon;
        gun.kick = if fired && held {
            match gun.weapon {
                Weapon::MachineGun => 0.3,
                Weapon::RocketLauncher | Weapon::Shotgun => 1.0,
            }
        } else {
            gun.kick * (-9.0 * dt).exp()
        };
        // Down at the start of reloading, and up again just in time. A shot in between
        // brings it up at once.
        let reload = reload.filter(|reload| reload.weapon == gun.weapon);
        let down = reload.is_some_and(|it| goes_on || it.done_at > tick.0 + LOWERING);
        let step = dt * TICK_RATE as f32 / LOWERING as f32;
        gun.lowered = match down {
            _ if fired && held => 0.0,
            true => (gun.lowered + step).min(1.0),
            false => (gun.lowered - step).max(0.0),
        };
        gun.nudge *= (-10.0 * dt).exp();
        if reload.is_some_and(|reload| gun.loading == Some(reload.began_at)) {
            gun.nudge = 1.0;
        }
        gun.loading = reload.map(|reload| reload.done_at);
        // Not so low that you can't see the rockets going in.
        let depth = if gun.weapon.loads_one_by_one() {
            0.55
        } else {
            1.0
        };
        let smooth = |part: f32| part * part * (3.0 - 2.0 * part);
        let lowered = (depth * smooth(gun.lowered)).max(smooth(1.0 - raised));
        transform.translation = GRIP
            + Vec3::new(0.0, 0.03, 0.2) * gun.kick
            + Vec3::new(0.0, -0.22, 0.1) * lowered
            + Vec3::new(0.0, 0.06, 0.05) * gun.nudge;
        transform.rotation =
            Quat::from_rotation_x(0.35 * gun.kick - 0.7 * lowered + 0.25 * gun.nudge);
        visibility.set_if_neq(if held && !dead {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

// ---- The grapple ----

/// Shows one player's grapple.
#[derive(Component)]
struct Rope(Entity);

/// Where your own rope starts, seen from the eyes: the hand without the gun.
const HAND: Vec3 = Vec3::new(-0.35, -0.3, -0.6);

/// Keeps one rope for everyone who holds on to something.
fn show_ropes(
    mut commands: Commands,
    players: Query<(Entity, &Grapple, &Transform, Has<LocalPlayer>), Without<Dead>>,
    mut ropes: Query<(Entity, &Rope, &mut Transform), Without<Grapple>>,
    camera: Single<&Transform, (With<Camera3d>, Without<Grapple>, Without<Rope>)>,
    looks: Res<Looks>,
) {
    let shape = |player| {
        let (_, grapple, body, is_local) = players.get(player).ok()?;
        let hook = grapple.hook?.at;
        let direction = Dir3::new(hook - body.translation).ok()?;
        // Others' ropes get thicker with distance, or you'd miss them from far away.
        let away = camera.translation.distance(body.translation);
        let (hand, width) = if is_local {
            (camera.translation + camera.rotation * HAND, 0.015)
        } else {
            (
                body.translation + direction * RADIUS,
                (away * 0.004).clamp(0.06, 0.4),
            )
        };
        let direction = Dir3::new(hook - hand).ok()?;
        Some(
            Transform::from_translation(hand.midpoint(hook))
                .looking_to(direction, direction.any_orthonormal_vector())
                .with_scale(Vec3::new(width, width, hand.distance(hook))),
        )
    };
    let mut shown = HashSet::new();
    for (entity, rope, mut transform) in &mut ropes {
        match shape(rope.0) {
            Some(shape) => {
                *transform = shape;
                shown.insert(rope.0);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for (player, ..) in &players {
        if !shown.contains(&player)
            && let Some(shape) = shape(player)
        {
            commands.spawn((
                Rope(player),
                Mesh3d(looks.streak.clone()),
                MeshMaterial3d(looks.rope.clone()),
                shape,
                NotShadowCaster,
            ));
        }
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
        let brightness = match shot.weapon {
            Weapon::MachineGun => 120_000.0,
            Weapon::RocketLauncher | Weapon::Shotgun => 400_000.0,
        };
        commands.spawn(flash(muzzle, brightness, 0.08, 15.0));
        commands.spawn(puff(
            &looks.ball,
            &looks.spark,
            Transform::from_translation(muzzle).with_scale(Vec3::splat(0.07)),
            0.06,
        ));
        for &end in &shot.ends {
            let length = muzzle.distance(end);
            let Ok(direction) = Dir3::new(end - muzzle) else {
                continue;
            };
            let streak = Transform::from_translation(muzzle.midpoint(end))
                .looking_to(direction, direction.any_orthonormal_vector())
                .with_scale(Vec3::new(0.012, 0.012, length));
            commands.spawn(puff(&looks.streak, &looks.spark, streak, 0.09));
            commands.spawn(mark(&looks, end));
        }
    }
}

fn show_strikes(mut commands: Commands, mut strikes: MessageReader<Struck>, looks: Res<Looks>) {
    for strike in strikes.read() {
        commands.spawn(mark(&looks, strike.at));
    }
}

/// Where a pellet or bullet hit.
fn mark(looks: &Looks, at: Vec3) -> impl Bundle + use<> {
    let shape = Transform::from_translation(at).with_scale(Vec3::splat(0.12));
    puff(&looks.ball, &looks.spark, shape, 0.2)
}

/// Shows one of the projectiles a player has [`InFlight`].
#[derive(Component)]
struct ProjectileModel {
    shooter: Entity,
    fired_at: u32,
    which: usize,
    age: f32,
}

/// Rockets also leave a trail, and can be heard.
#[derive(Component)]
pub struct RocketModel {
    pub shooter: Entity,
}

/// Keeps one model for everything in flight.
fn show_projectiles(
    mut commands: Commands,
    shooters: Query<(Entity, &InFlight)>,
    mut models: Query<(
        Entity,
        &mut ProjectileModel,
        &mut Transform,
        Has<RocketModel>,
    )>,
    camera: Single<&Transform, (With<Camera3d>, Without<ProjectileModel>)>,
    looks: Res<Looks>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
    ticks: Res<Time<Fixed>>,
    time: Res<Time>,
) {
    /// Shots really start at the eyes, so that they hit what you aim at. They are
    /// shown leaving the gun, and joining the real path this many seconds later.
    const JOIN_AFTER: f32 = 0.25;
    const BULLET_LENGTH: f32 = 1.6;

    // Thicker with distance, so that you see them coming, and where your own ones go.
    let bullet = |at: Vec3| {
        let width = (camera.translation.distance(at) * 0.006).clamp(0.04, 0.8);
        Vec3::new(width, width, BULLET_LENGTH.max(width * 4.0))
    };

    let mut gone: HashMap<(Entity, u32, usize), Entity> = (models.iter())
        .map(|(entity, model, ..)| ((model.shooter, model.fired_at, model.which), entity))
        .collect();
    for (shooter, in_flight) in &shooters {
        for volley in &in_flight.0 {
            // Between the last two ticks, like everything else on screen.
            let since = tick.0.saturating_sub(volley.fired_at) as f32 + ticks.overstep_fraction();
            let since = since * ticks.timestep().as_secs_f32();
            for (which, course) in volley.projectiles(&tuning) {
                let place = |age: f32| {
                    let left = (1.0 - age / JOIN_AFTER).max(0.0);
                    volley.position_after(course, since) + volley.aim * MUZZLE * left
                };
                if let Some(entity) = gone.remove(&(shooter, volley.fired_at, which)) {
                    if let Ok((_, mut model, mut transform, is_rocket)) = models.get_mut(entity) {
                        model.age += time.delta_secs();
                        transform.translation = place(model.age);
                        if !is_rocket {
                            transform.scale = bullet(transform.translation);
                        }
                    }
                    continue;
                }
                let Ok(direction) = Dir3::new(course) else {
                    continue;
                };
                let mut model = commands.spawn((
                    ProjectileModel {
                        shooter,
                        fired_at: volley.fired_at,
                        which,
                        age: 0.0,
                    },
                    NotShadowCaster,
                ));
                let shape = Transform::from_translation(place(0.0))
                    .looking_to(direction, volley.aim * Vec3::Y);
                if volley.weapon == Weapon::RocketLauncher {
                    model.insert((
                        RocketModel { shooter },
                        Mesh3d(looks.rocket.clone()),
                        MeshMaterial3d(looks.glow.clone()),
                        shape,
                    ));
                } else {
                    model.insert((
                        Mesh3d(looks.streak.clone()),
                        MeshMaterial3d(looks.spark.clone()),
                        shape.with_scale(bullet(shape.translation)),
                    ));
                }
            }
        }
    }
    for model in gone.into_values() {
        commands.entity(model).despawn();
    }
}

fn leave_trails(
    mut commands: Commands,
    rockets: Query<&Transform, With<RocketModel>>,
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
    for rocket in &rockets {
        let behind = rocket.transform_point(Vec3::Z * 0.4);
        let smoke = Transform::from_translation(behind).with_scale(Vec3::splat(0.09));
        commands.spawn(puff(&looks.ball, &looks.smoke, smoke, 0.6));
    }
}

/// Gas, out of the side of the body that the jump pak pushes away from.
fn show_bursts(
    mut commands: Commands,
    players: Query<(&Pak, &Transform, &Visibility), With<Player>>,
    looks: Res<Looks>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
    mut since_last: Local<f32>,
) {
    const EVERY: f32 = 0.015;
    *since_last += time.delta_secs();
    if *since_last < EVERY {
        return;
    }
    *since_last %= EVERY;
    for (pak, body, visibility) in &players {
        let Some(direction) = pak.pushing(tick.0, &tuning) else {
            continue;
        };
        if *visibility == Visibility::Hidden {
            continue;
        }
        let nozzle = body.translation - direction * (RADIUS + 0.15);
        // It should catch your eye from the next asteroid, too.
        commands.spawn(flash(nozzle, 300_000.0, 0.06, 12.0));
        for (material, size, life) in [(&looks.glow, 0.55, 0.2), (&looks.smoke, 0.4, 0.9)] {
            let gas = Transform::from_translation(nozzle).with_scale(Vec3::splat(size));
            commands.spawn(puff(&looks.ball, material, gas, life));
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
