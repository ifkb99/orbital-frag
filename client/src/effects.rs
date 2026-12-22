//! Shows what happened in the simulation: your gun, shots, flashes and blasts.
//! Nothing here affects the game.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    light::NotShadowCaster,
    platform::collections::{HashMap, HashSet},
    prelude::*,
};
use orbifrag_core::{
    combat::Dead,
    controls::{Controls, PlayerInput},
    grapple::Grapple,
    hammer::{Hammer, Stage},
    pak::Pak,
    player::{LocalPlayer, Player, RADIUS},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{BACKBLAST_WIDE, Exploded, Gun, InFlight, Shot, Struck, Weapon},
};

use crate::gun_models::GunModels;

pub fn plugin(app: &mut App) {
    app.init_resource::<Looks>()
        .init_resource::<GunModels>()
        .add_systems(
            PostUpdate,
            (
                (
                    show_projectiles,
                    give_camera_guns,
                    widen_hands,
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
                .after(crate::astronaut::hide_bodies)
                .before(TransformSystems::Propagate),
        );
}

/// Shapes and materials that effects share, so each one is cheap.
#[derive(Resource)]
struct Looks {
    ball: Handle<Mesh>,
    streak: Handle<Mesh>,
    rocket: Handle<Mesh>,
    glow: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
    rope: Handle<StandardMaterial>,
    /// 1 long and as wide as the back blast hurts, from its tip at the middle towards +Z.
    cone: Handle<Mesh>,
    fire: Handle<StandardMaterial>,
    haze: Handle<StandardMaterial>,
}

impl FromWorld for Looks {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let ball = meshes.add(Sphere::new(1.0).mesh().uv(24, 16));
        // One long and one wide, along the way it points.
        let streak = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let rocket = meshes.add(Cuboid::new(0.12, 0.12, 0.5));

        let cone = meshes.add(fire_cone());

        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let fire = materials.add(StandardMaterial {
            base_color: LinearRgba::rgb(1.0, 0.42, 0.1).into(),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        });
        let haze = materials.add(StandardMaterial {
            base_color: Color::srgba(0.62, 0.58, 0.56, 0.22),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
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
        Self {
            ball,
            streak,
            rocket,
            glow,
            smoke,
            spark,
            rope,
            cone,
            fire,
            haze,
        }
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
    /// How far a hammer's head is raised, in radians.
    tilt: f32,
    /// The reload it was on in the last frame, by the tick it ends on.
    loading: Option<u32>,
}

/// Where the gun sits, seen from the eyes.
const GRIP: Vec3 = Vec3::new(0.24, -0.22, -0.6);

/// Others see it larger. In your own hands it can't be in the way. The end that's close to
/// your eyes has to be below the edge of the screen, or it seems to float.
fn in_hand(weapon: Weapon) -> Transform {
    let (size, place) = match weapon {
        Weapon::RocketLauncher => (0.46, Vec3::new(-0.04, -0.03, 0.14)),
        Weapon::Shotgun => (0.55, Vec3::new(0.0, 0.0, -0.01)),
        Weapon::Revolver => (0.55, Vec3::new(0.0, 0.0, -0.02)),
        Weapon::Hammer => (0.62, Vec3::new(0.0, 0.0, -0.05)),
    };
    Transform::from_translation(place).with_scale(Vec3::splat(size))
}

/// The end of the barrel, seen from the eyes.
fn muzzle(weapon: Weapon) -> Vec3 {
    match weapon {
        Weapon::RocketLauncher => Vec3::new(0.2, -0.25, -0.75),
        _ => Vec3::new(0.24, -0.2, -0.95),
    }
}

/// What the gun hangs off, between it and the camera.
#[derive(Component)]
struct Hands;

/// The field of view that the places above are meant for, in degrees.
const HANDS_VIEW: f32 = 75.0;

/// With a wider view, everything on screen moves towards the middle and gets smaller. Making
/// what's in your hands this much wider and higher undoes that, so that it looks the same
/// with every field of view.
fn widening(projection: &Projection) -> Vec3 {
    let Projection::Perspective(view) = projection else {
        return Vec3::ONE;
    };
    let wider = (view.fov / 2.0).tan() / (HANDS_VIEW.to_radians() / 2.0).tan();
    Vec3::new(wider, wider, 1.0)
}

fn widen_hands(
    camera: Single<&Projection, With<Camera3d>>,
    mut hands: Query<&mut Transform, With<Hands>>,
) {
    for mut hands in &mut hands {
        hands.set_if_neq(Transform::from_scale(widening(&camera)));
    }
}

fn give_camera_guns(
    mut commands: Commands,
    cameras: Query<Entity, Added<Camera3d>>,
    models: Res<GunModels>,
) {
    let held = |weapon| {
        (
            HeldGun {
                weapon,
                kick: 0.0,
                lowered: 0.0,
                nudge: 0.0,
                tilt: Stage::Rest.tilt(),
                loading: None,
            },
            Transform::from_translation(GRIP),
            Visibility::default(),
            children![(models.look(weapon), in_hand(weapon), NotShadowCaster,)],
        )
    };
    for camera in &cameras {
        commands.entity(camera).with_children(|camera| {
            let mut hands = camera.spawn((Hands, Transform::default(), Visibility::default()));
            hands.with_children(|hands| {
                for weapon in Weapon::ALL {
                    hands.spawn(held(weapon));
                }
            });
        });
    }
}

fn show_held_gun(
    mut guns: Query<(&mut HeldGun, &mut Transform, &mut Visibility)>,
    player: Option<Single<(Entity, &Gun, Has<Dead>, &Hammer), With<LocalPlayer>>>,
    controls: Res<Controls>,
    tick: Res<CurrentTick>,
    mut shots: MessageReader<Shot>,
    tuning: Res<Tuning>,
    time: Res<Time>,
) {
    /// In seconds.
    const LOWERING: f32 = 0.25;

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
    let stage = (player.as_ref()).map_or(Stage::Rest, |player| player.3.stage(*tick));
    let (player, dead) = player.map_or((None, true), |player| (Some(player.0), player.2));
    let fired = shots.read().any(|shot| Some(shot.shooter) == player);
    for (mut gun, mut transform, mut visibility) in &mut guns {
        let held = gun.weapon == controls.weapon;
        gun.kick = if fired && held {
            match gun.weapon {
                Weapon::Revolver => 0.8,
                Weapon::Hammer => 0.0,
                Weapon::RocketLauncher | Weapon::Shotgun => 1.0,
            }
        } else {
            gun.kick * (-9.0 * dt).exp()
        };
        // Down at the start of reloading, and up again just in time. A shot in between
        // brings it up at once.
        let reload = reload.filter(|reload| reload.weapon == gun.weapon);
        let down = reload.is_some_and(|it| goes_on || it.done_at > tick.after(LOWERING));
        let step = dt / LOWERING;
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
        if gun.weapon == Weapon::Hammer {
            gun.tilt = gun.tilt.lerp(stage.tilt(), 1.0 - (-22.0 * dt).exp());
            let out = 1.0 - (gun.tilt / Stage::Rest.tilt()).clamp(0.0, 1.0);
            // Leaning outwards while it's up, so that it isn't in the way. When it's out, the
            // head is close to where you aim, and the handle still comes from your hands,
            // below the edge of the screen.
            transform.rotation *= Quat::from_rotation_z(-0.45 * gun.tilt.max(0.0))
                * Quat::from_rotation_y(0.25 * out)
                * Quat::from_rotation_x(gun.tilt + 0.4 * out);
            transform.translation +=
                Vec3::new(0.1, -0.16, 0.0).lerp(Vec3::new(0.02, -0.2, -0.1), out);
        }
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
    camera: Single<(&Transform, &Projection), (With<Camera3d>, Without<Grapple>, Without<Rope>)>,
    looks: Res<Looks>,
) {
    let (camera, projection) = *camera;
    let shape = |player| {
        let (_, grapple, body, is_local) = players.get(player).ok()?;
        let hook = grapple.hook?.at;
        let direction = Dir3::new(hook - body.translation).ok()?;
        // Others' ropes get thicker with distance, or you'd miss them from far away.
        let away = camera.translation.distance(body.translation);
        let (hand, width) = if is_local {
            (
                camera.translation + camera.rotation * (HAND * widening(projection)),
                0.015,
            )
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
    camera: Single<(&Transform, &Projection), With<Camera3d>>,
    looks: Res<Looks>,
    (space, bodies): (SpatialQuery, Query<Entity, With<Player>>),
    tuning: Res<Tuning>,
) {
    let (camera, projection) = *camera;
    for shot in shots.read() {
        let Ok((input, is_local)) = players.get(shot.shooter) else {
            continue;
        };
        // Your own shots should come out of the gun on your screen.
        let (eye, look, wider) = if is_local {
            (camera.translation, camera.rotation, widening(projection))
        } else {
            (shot.from, input.look, Vec3::ONE)
        };
        let muzzle = eye + look * (muzzle(shot.weapon) * wider);
        let brightness = match shot.weapon {
            Weapon::Revolver => 300_000.0,
            // Nothing comes out of it.
            Weapon::Hammer => continue,
            Weapon::RocketLauncher | Weapon::Shotgun => 400_000.0,
        };
        commands.spawn(flash(muzzle, brightness, 0.08, 15.0));
        commands.spawn(puff(
            &looks.ball,
            &looks.spark,
            Transform::from_translation(muzzle).with_scale(Vec3::splat(0.07)),
            0.06,
        ));
        if shot.weapon == Weapon::RocketLauncher {
            let tail = muzzle + look * Vec3::Z * LAUNCHER_LENGTH;
            let reach = tuning.rocket_backblast_reach;
            let filter = SpatialQueryFilter::from_excluded_entities(bodies.iter());
            let back = Dir3::new(look * Vec3::Z).unwrap_or(Dir3::Z);
            let hit = space.cast_ray(eye, back, reach, true, &filter);
            let reach = hit.map_or(reach, |it| it.distance);
            commands.spawn(flash(tail + back * 0.5, 500_000.0, 0.12, 12.0));
            // Three in one another: white-hot in the middle, and out to where it hurts.
            let cone = Transform::from_translation(tail).with_rotation(look);
            for (wide, long, life) in [(1.0, 1.0, 0.16), (0.55, 0.85, 0.2), (0.3, 0.6, 0.24)] {
                let shape = cone.with_scale(Vec3::new(wide, wide, long) * reach.min(9.0));
                commands.spawn(puff(&looks.cone, &looks.fire, shape, life));
            }
            for (at, size) in haze(reach) {
                let shape =
                    Transform::from_translation(tail + look * at).with_scale(Vec3::splat(size));
                commands.spawn(puff(&looks.ball, &looks.haze, shape, 0.7));
            }
        }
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

/// How far the back of the rocket launcher is behind its front, in m.
const LAUNCHER_LENGTH: f32 = 1.0;

/// Brightest at the tip, and nothing is left at the far end.
fn fire_cone() -> Mesh {
    let wide = BACKBLAST_WIDE.acos().tan();
    let mut mesh = Cone::new(wide, 1.0)
        .mesh()
        .resolution(20)
        .build()
        .translated_by(Vec3::NEG_Y * 0.5)
        .rotated_by(Quat::from_rotation_arc(Vec3::NEG_Y, Vec3::Z));
    let colors: Vec<[f32; 4]> = (mesh.attribute(Mesh::ATTRIBUTE_POSITION))
        .and_then(|it| it.as_float3())
        .into_iter()
        .flatten()
        .map(|at| [1.0 - at[2], 1.0 - at[2], 1.0 - at[2], 1.0])
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh
}

/// The smoke that hangs in the back blast for a moment: where, and how large. Thicker further
/// back.
fn haze(reach: f32) -> Vec<(Vec3, f32)> {
    const PUFFS: usize = 9;

    let long = (reach - 0.3).max(0.1);
    (0..PUFFS)
        .map(|i| {
            let part = (i as f32 + 0.5) / PUFFS as f32;
            // By the golden angle, so that they don't line up.
            let out = Quat::from_rotation_z(i as f32 * 2.4) * Vec3::X * 0.22 * part;
            ((Vec3::Z * part + out) * long, (0.08 + 0.17 * part) * long)
        })
        .collect()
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
    shooters: Query<(Entity, &InFlight, Has<LocalPlayer>)>,
    mut models: Query<(
        Entity,
        &mut ProjectileModel,
        &mut Transform,
        Has<RocketModel>,
    )>,
    camera: Single<(&Transform, &Projection), (With<Camera3d>, Without<ProjectileModel>)>,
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

    let (camera, projection) = *camera;
    // Thicker with distance, so that you see them coming, and where your own ones go.
    let bullet = |at: Vec3| {
        let width = (camera.translation.distance(at) * 0.006).clamp(0.04, 0.8);
        Vec3::new(width, width, BULLET_LENGTH.max(width * 4.0))
    };

    let mut gone: HashMap<(Entity, u32, usize), Entity> = (models.iter())
        .map(|(entity, model, ..)| ((model.shooter, model.fired_at, model.which), entity))
        .collect();
    for (shooter, in_flight, is_local) in &shooters {
        let wider = if is_local {
            widening(projection)
        } else {
            Vec3::ONE
        };
        for volley in &in_flight.0 {
            // Between the last two ticks, like everything else on screen.
            let since = tick.0.saturating_sub(volley.fired_at) as f32 + ticks.overstep_fraction();
            let since = since * ticks.timestep().as_secs_f32();
            let muzzle = volley.aim * (muzzle(volley.weapon) * wider);
            for (which, course) in volley.projectiles(&tuning) {
                let place = |age: f32| {
                    let left = (1.0 - age / JOIN_AFTER).max(0.0);
                    volley.position_after(course, since) + muzzle * left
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
        let Some(direction) = pak.pushing(*tick, &tuning) else {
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
