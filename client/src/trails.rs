//! A thin ribbon of light behind everyone fast, so that you can tell from far away where someone
//! is going, and how they got there. Walking leaves none.
//!
//! Your own isn't shown: it would only be in the way when you look back.

use std::collections::VecDeque;

use avian3d::prelude::LinearVelocity;
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    platform::collections::HashMap,
    prelude::*,
};
use orbifrag_core::{
    combat::Dead,
    player::{LocalPlayer, Player},
};

use crate::{astronaut::Paint, play::Mode, trial::Ghost};

pub fn plugin(app: &mut App) {
    app.init_resource::<Trails>()
        .add_systems(Startup, spawn)
        .add_systems(
            PostUpdate,
            leave
                .after(crate::view::follow_player)
                .before(TransformSystems::Propagate),
        );
}

/// What to try out in the tuning panel. Neither saved nor sent to anyone.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Trails {
    /// How long each point of a trail stays, so that faster means longer.
    pub seconds: f32,
    /// In m/s. Slower than this leaves none, and twice as fast is as bright as it gets.
    pub from_speed: f32,
}

impl Default for Trails {
    fn default() -> Self {
        Self {
            seconds: 0.8,
            from_speed: 12.0,
        }
    }
}

impl Trails {
    /// From 0 to 1.
    fn brightness(&self, speed: f32) -> f32 {
        ((speed - self.from_speed) / self.from_speed.max(1.0)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    at: Vec3,
    /// When they were there, in seconds.
    time: f32,
    /// By how fast they were, from 0 to 1.
    bright: f32,
    /// They didn't come here from the point before: they respawned, for example.
    is_start: bool,
}

/// Where someone was, from the oldest to the newest point.
#[derive(Debug, Default)]
struct Trail {
    color: LinearRgba,
    points: VecDeque<Point>,
    /// Where they are now, until that's worth a point of its own.
    head: Option<Point>,
}

impl Trail {
    /// Seconds from one point to the next, so that the frame rate doesn't matter much.
    const EVERY: f32 = 0.02;

    fn follow(&mut self, at: Vec3, speed: f32, now: f32, trails: &Trails) {
        /// Seconds without anything new, after which it isn't the same flight any more.
        const PAUSE: f32 = 0.3;

        let is_start = self.points.back().is_none_or(|last| {
            let since = now - last.time;
            // Far more than they can have flown. Being hit changes speeds at once.
            let reach = 5.0 + 2.0 * speed * since;
            since > PAUSE || last.at.distance(at) > reach
        });
        let point = Point {
            at,
            time: now,
            bright: trails.brightness(speed),
            is_start,
        };
        self.head = Some(point);
        if is_start || (self.points.back()).is_some_and(|last| now - last.time >= Self::EVERY) {
            self.points.push_back(point);
        }
    }

    /// Forgets what's too old to see.
    fn age(&mut self, now: f32, trails: &Trails) {
        // One more than that, as the ribbon goes on until there.
        while (self.points.get(1)).is_some_and(|next| now - next.time >= trails.seconds) {
            self.points.pop_front();
        }
        if (self.points.back()).is_some_and(|last| now - last.time >= trails.seconds) {
            self.points.clear();
        }
    }
}

/// All the trails, in one mesh.
#[derive(Component)]
struct Ribbons;

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Name::new("Trails"),
        Ribbons,
        // Nothing yet, but Bevy warns about meshes that are empty.
        Mesh3d(meshes.add(Triangle3d::default())),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
        // It's somewhere else in every frame.
        NoFrustumCulling,
    ));
}

fn leave(
    movers: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            Option<&Paint>,
            Option<&Ghost>,
        ),
        (
            Or<(With<Player>, With<Ghost>)>,
            Without<LocalPlayer>,
            Without<Dead>,
        ),
    >,
    camera: Single<&Transform, With<Camera3d>>,
    ribbons: Single<(&Mesh3d, &mut Visibility), With<Ribbons>>,
    mut meshes: ResMut<Assets<Mesh>>,
    (trails, mode): (Res<Trails>, Res<Mode>),
    time: Res<Time>,
    mut all: Local<HashMap<Entity, Trail>>,
) {
    // Longer ones would help to find people, so whoever joins gets the usual ones.
    let trails = if mode.decides() { *trails } else { default() };
    let now = time.elapsed_secs();
    for trail in all.values_mut() {
        trail.head = None;
    }
    for (entity, place, velocity, paint, ghost) in &movers {
        if ghost.is_some_and(|it| !it.flies) {
            continue;
        }
        let trail = all.entry(entity).or_default();
        trail.color = paint.copied().unwrap_or_default().trim;
        trail.follow(place.translation, velocity.length(), now, &trails);
    }
    // Whoever is gone leaves theirs behind until it has faded.
    all.retain(|_, trail| {
        trail.age(now, &trails);
        !trail.points.is_empty()
    });

    let mut strip = Strip::default();
    for trail in all.values() {
        strip.add(trail, camera.translation, now, &trails);
    }
    let (mesh, mut visibility) = ribbons.into_inner();
    if strip.indices.is_empty() {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    visibility.set_if_neq(Visibility::Inherited);
    if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
        *mesh = strip.mesh();
    }
}

/// Flat pieces that always face the camera.
#[derive(Default)]
struct Strip {
    positions: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Strip {
    fn add(&mut self, trail: &Trail, eye: Vec3, now: f32, trails: &Trails) {
        /// In m. It gets dark towards its edges, so what you see is about as wide as an arm.
        const WIDTH: f32 = 0.3;
        /// For each m that it's away: a few pixels, as that's when you need it most.
        const LEAST: f32 = 0.005;
        /// It's light, so it's brighter than the suit's paint, and whiter in the middle.
        const LIGHT: f32 = 2.0;
        const WHITE: f32 = 0.25;
        /// Seconds until it shows, so that it starts behind the body, not in it.
        const APPEARS: f32 = 0.05;
        /// In m. Nobody wants to fly through a wall of light.
        const CLOSE: (f32, f32) = (1.0, 4.0);

        let points: Vec<Point> = (trail.points.iter().copied())
            // The newest point can be from this very frame.
            .chain(
                trail
                    .head
                    .filter(|head| (trail.points.back()).is_some_and(|last| last.time < head.time)),
            )
            .collect();
        let mut side = Vec3::ZERO;
        for (i, point) in points.iter().enumerate() {
            let before = (i > 0 && !point.is_start).then(|| points[i - 1]);
            let after = points.get(i + 1).filter(|next| !next.is_start);
            let along = after.map_or(point.at, |it| it.at) - before.map_or(point.at, |it| it.at);
            let away = point.at.distance(eye);
            // Straight towards you it has no side, so it keeps the one it had.
            side = (along.cross(point.at - eye).try_normalize()).unwrap_or(side);

            let age = now - point.time;
            let left = (1.0 - age / trails.seconds.max(0.01)).clamp(0.0, 1.0);
            let near = ((away - CLOSE.0) / (CLOSE.1 - CLOSE.0)).clamp(0.0, 1.0);
            let bright = point.bright * left * near * (age / APPEARS).min(1.0);
            let color = trail.color.mix(&LinearRgba::WHITE, WHITE) * (LIGHT * bright);
            let half = side * WIDTH.max(away * LEAST) * left / 2.0;

            let first = self.positions.len() as u32;
            self.positions
                .extend([point.at - half, point.at, point.at + half]);
            self.colors.extend(
                [LinearRgba::BLACK, color, LinearRgba::BLACK]
                    .map(|it| it.with_alpha(1.0).to_f32_array()),
            );
            // Nothing to draw between two points where they were slow.
            if before.is_some_and(|before| before.bright > 0.0 || point.bright > 0.0) {
                let corners = [0, 1, 3, 3, 1, 4, 1, 2, 4, 4, 2, 5];
                self.indices.extend(corners.map(|it| first - 3 + it));
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone who flies straight ahead, and when that ends.
    fn flight(speed: f32, seconds: f32, fps: f32) -> (Trail, f32) {
        let trails = Trails::default();
        let mut trail = Trail::default();
        let mut now = 0.0;
        for frame in 0..=(seconds * fps) as usize {
            now = frame as f32 / fps;
            trail.follow(Vec3::X * speed * now, speed, now, &trails);
            trail.age(now, &trails);
        }
        (trail, now)
    }

    fn drawn(trail: &Trail, now: f32) -> Strip {
        let mut strip = Strip::default();
        strip.add(trail, Vec3::Y * 50.0, now, &Trails::default());
        strip
    }

    #[test]
    fn faster_is_longer_whatever_the_frame_rate() {
        for fps in [30.0, 60.0, 144.0, 500.0] {
            for speed in [20.0, 40.0, 80.0] {
                let (trail, _) = flight(speed, 3.0, fps);
                let length = trail.head.unwrap().at.x - trail.points[0].at.x;
                let wanted = speed * Trails::default().seconds;
                assert!(
                    (wanted..wanted + speed * 0.06).contains(&length),
                    "{length} m at {speed} m/s and {fps} fps"
                );
                assert!(trail.points.len() <= 42);
            }
        }
    }

    #[test]
    fn walking_leaves_none() {
        let (trail, now) = flight(9.0, 2.0, 60.0);
        assert!(drawn(&trail, now).indices.is_empty());
        let (trail, now) = flight(20.0, 2.0, 60.0);
        assert!(!drawn(&trail, now).indices.is_empty());
        assert_eq!(Trails::default().brightness(12.0), 0.0);
        assert_eq!(Trails::default().brightness(40.0), 1.0);
    }

    #[test]
    fn respawning_draws_no_line_across_the_map() {
        let trails = Trails::default();
        let (mut trail, now) = flight(40.0, 1.0, 60.0);
        let pieces = drawn(&trail, now).indices.len();
        let now = now + 1.0 / 60.0;
        trail.follow(Vec3::NEG_X * 100.0, 40.0, now, &trails);
        trail.follow(Vec3::NEG_X * 101.0, 40.0, now + 0.025, &trails);
        let strip = drawn(&trail, now + 0.025);
        // Only the short piece on the other side is new.
        assert!(strip.indices.len() <= pieces + 12);
        for piece in strip.indices.chunks(12) {
            let ends = [piece[0], piece[2]].map(|it| strip.positions[it as usize]);
            assert!(ends[0].distance(ends[1]) < 3.0);
        }
    }

    #[test]
    fn a_rocket_jump_does_not_cut_it() {
        let trails = Trails::default();
        let (mut trail, now) = flight(9.0, 1.0, 30.0);
        let at = trail.head.unwrap().at;
        trail.follow(at + Vec3::Y * 60.0 / 30.0, 60.0, now + 1.0 / 30.0, &trails);
        assert!(!trail.head.unwrap().is_start);
    }

    #[test]
    fn it_fades_after_they_are_gone() {
        let (mut trail, now) = flight(40.0, 1.0, 60.0);
        trail.head = None;
        trail.age(now + 0.4, &Trails::default());
        assert!(!drawn(&trail, now + 0.4).indices.is_empty());
        trail.age(now + 0.81, &Trails::default());
        assert!(trail.points.is_empty());
    }

    #[test]
    fn it_is_sound_from_every_side() {
        let (trail, now) = flight(40.0, 1.0, 60.0);
        let head = trail.head.unwrap().at;
        // Also from right in the line of flight, and from inside it.
        for eye in [Vec3::Y, Vec3::X * 90.0, Vec3::NEG_X * 9.0, head] {
            let mut strip = Strip::default();
            strip.add(&trail, eye, now, &Trails::default());
            assert!(strip.positions.iter().all(|it| it.is_finite()));
            assert!(strip.colors.iter().flatten().all(|it| it.is_finite()));
        }
    }
}
