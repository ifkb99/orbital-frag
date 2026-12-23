//! Everything that's only there to be seen: asteroid surfaces, sunlight, stars and dust.

use avian3d::prelude::LinearVelocity;
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    transform::TransformSystems,
};
use orbifrag_core::{arena::Asteroid, combat::Dead, ground::Ground, map::Map, player::LocalPlayer};

use crate::settings::LocalSettings;

pub fn plugin(app: &mut App) {
    app.init_resource::<Streaks>()
        .insert_resource(ClearColor(Color::srgb(0.004, 0.005, 0.012)))
        .insert_resource(GlobalAmbientLight {
            // Enough to still tell walls from ramps on the night side.
            color: Color::srgb(0.8, 0.85, 1.0),
            brightness: 260.0,
            ..default()
        })
        .add_systems(Startup, (spawn_sun, spawn_stars, spawn_dust))
        .add_systems(Update, (dress_asteroids, keep_dust_in_the_arena))
        .add_systems(
            PostUpdate,
            (keep_stars_around_camera, stretch_stars)
                .after(crate::view::follow_player)
                .before(TransformSystems::Propagate),
        );
}

/// Gives every asteroid the simulation adds something to look at.
fn dress_asteroids(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    new: Query<(Entity, &Asteroid, &Transform), Added<Asteroid>>,
) {
    for (entity, asteroid, transform) in &new {
        let color = LinearRgba::from_f32_array_no_alpha(asteroid.color);
        let surface = asteroid_mesh(&asteroid.ground, transform.translation, color);
        let material = materials.add(StandardMaterial {
            perceptual_roughness: 0.95,
            ..default()
        });
        commands.entity(entity).insert((
            Mesh3d(meshes.add(surface)),
            MeshMaterial3d(material.clone()),
            children![(
                Name::new("Pebbles"),
                Mesh3d(meshes.add(pebble_mesh(&asteroid.ground, color))),
                MeshMaterial3d(material),
            )],
        ));
    }
}

/// The true shape, so what you see matches the collider, with mottled colour so you
/// can see the ground moving under you.
fn asteroid_mesh(ground: &Ground, center: Vec3, color: LinearRgba) -> Mesh {
    // Roughly one vertex per half metre. Icospheres top out just below 80.
    let detail = (ground.reach() * 2.0).clamp(20.0, 70.0) as u32;
    let mut mesh = Sphere::new(1.0)
        .mesh()
        .ico(detail)
        .expect("detail is within the icosphere limit");
    let (mut points, mut ups) = (Vec::new(), Vec::new());
    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    {
        points.extend(positions.iter().map(|it| ground.point((*it).into())));
        ups.extend(points.iter().map(|it| ground.up_at(*it)));
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, ups);

    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    {
        let colors: Vec<[f32; 4]> = positions
            .iter()
            .map(|&position| {
                // Offset by position in the arena so no two look alike.
                let p = Vec3::from(position) + center;
                let mottle = 0.55 * noise(p / 7.0) + 0.45 * noise(p / 1.8);
                // Noise bunches up around 0.5, so stretch it for contrast.
                let shade = 0.25 + 1.5 * ((mottle - 0.5) * 2.2 + 0.5).clamp(0.0, 1.0);
                (color * shade).with_alpha(1.0).to_f32_array()
            })
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    mesh
}

/// Small flat marks all over the surface. The mottling is too soft to see up close, and
/// these are what make running speed readable.
fn pebble_mesh(ground: &Ground, color: LinearRgba) -> Mesh {
    const PER_SQUARE_METER: f32 = 0.7;
    const WHOLE_BALL: f32 = 2.0 * std::f32::consts::TAU;
    let mut random = Random(ground.radius.to_bits().into());
    // Where it's stretched there's more ground, and so there are more of them. Every direction
    // gets as many as the most stretched one needs, and most of the others are left out.
    let most = [Vec3::X, Vec3::Y, Vec3::Z]
        .map(|it| ground.spread(it))
        .into_iter()
        .fold(0.0, f32::max);
    let tries = (WHOLE_BALL * most * PER_SQUARE_METER) as usize;
    let specks = (0..tries).filter_map(|_| {
        let on_ball = random.direction();
        if !ground.is_ball() && random.unit() * most > ground.spread(on_ball) {
            return None;
        }
        let point = ground.point(on_ball);
        let out = ground.up_at(point);
        // Darker and lighter than the ground around them.
        let shade = if random.unit() < 0.6 { 0.2 } else { 1.9 };
        Some(Speck {
            // Just high enough not to flicker against the ground.
            position: point + out * 0.015,
            facing: out,
            size: 0.06 + 0.2 * random.unit().powi(2),
            color: color * shade,
        })
    });
    speck_mesh(specks)
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        Name::new("Sun"),
        DirectionalLight {
            illuminance: 4_000.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            ..default()
        },
        Transform::from_xyz(0.6, 0.8, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Stars are so far away that they never get closer. But they stretch when you're fast.
#[derive(Component)]
struct Stars {
    stars: Vec<Star>,
    /// How they were last drawn: where you fly, and as long as how much they stretch.
    stretch: Vec3,
}

/// What to try out in the tuning panel. Neither saved nor sent to anyone.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Streaks {
    /// In m/s.
    pub from_speed: f32,
    pub full_speed: f32,
    /// How long they get, in degrees, for stars right beside you.
    pub longest: f32,
}

impl Default for Streaks {
    fn default() -> Self {
        Self {
            from_speed: 30.0,
            full_speed: 90.0,
            longest: 6.0,
        }
    }
}

impl Streaks {
    /// Where the stars stretch away from, and as long as how much, in radians.
    fn stretch(&self, velocity: Vec3) -> Vec3 {
        let part =
            (velocity.length() - self.from_speed) / (self.full_speed - self.from_speed).max(1.0);
        velocity.normalize_or_zero() * part.clamp(0.0, 1.0) * self.longest.to_radians()
    }
}

struct Star {
    direction: Vec3,
    size: f32,
    color: LinearRgba,
}

impl Star {
    const DISTANCE: f32 = 1000.0;

    /// Its corners, and how bright each is. Square, or a streak that fades out.
    fn corners(&self, stretch: Vec3) -> [(Vec3, f32); 4] {
        /// How much of its light it loses as it gets long, so that the sky doesn't get bright.
        const DIMS: f32 = 0.35;

        let (right, up) = (-self.direction).any_orthonormal_pair();
        let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
            .map(|(x, y)| (right * x + up * y) * self.size);
        let center = self.direction * Self::DISTANCE;
        // Along the sky, away from where you fly to. Nothing right ahead and right behind.
        let away = -stretch.reject_from_normalized(self.direction) * Self::DISTANCE;
        let length = away.length();
        if length < 0.01 {
            return corners.map(|corner| (center + corner, 1.0));
        }
        // The two corners on that side move, however the square is turned.
        let mut far = corners.map(|corner| corner.dot(away));
        far.sort_by(f32::total_cmp);
        let stretched = length / (length + self.size);
        corners.map(|corner| {
            if corner.dot(away) >= far[2] {
                (center + corner + away, 1.0 - stretched)
            } else {
                (center + corner, 1.0 - DIMS * stretched)
            }
        })
    }
}

fn spawn_stars(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut random = Random(1);
    let stars: Vec<Star> = (0..1800)
        .map(|_| {
            let direction = random.direction();
            // Mostly faint, with a few bright ones.
            let brightness = 0.15 + 1.2 * random.unit().powi(4);
            let warmth = random.unit();
            Star {
                direction,
                size: 1.2 + 1.4 * brightness,
                color: LinearRgba::rgb(0.75 + 0.25 * warmth, 0.85, 1.0 - 0.25 * warmth)
                    * brightness,
            }
        })
        .collect();
    commands.spawn((
        Name::new("Stars"),
        Mesh3d(meshes.add(star_mesh(&stars, Vec3::ZERO))),
        MeshMaterial3d(materials.add(glowing())),
        Stars {
            stars,
            stretch: Vec3::ZERO,
        },
    ));
}

fn star_mesh(stars: &[Star], stretch: Vec3) -> Mesh {
    let (positions, colors): (Vec<Vec3>, Vec<[f32; 4]>) = (stars.iter())
        .flat_map(|star| {
            (star.corners(stretch))
                .map(|(at, bright)| (at, (star.color * bright).with_alpha(1.0).to_f32_array()))
        })
        .unzip();
    let normals: Vec<Vec3> = (stars.iter())
        .flat_map(|star| [-star.direction; 4])
        .collect();
    let indices = (0..stars.len() as u32)
        .flat_map(|star| [0, 1, 2, 0, 2, 3].map(|corner| star * 4 + corner))
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Away from where you fly to, like in films. Off with the settings against motion sickness, as
/// things that rush by at the edges are what makes people sick.
fn stretch_stars(
    me: Option<Single<&LinearVelocity, (With<LocalPlayer>, Without<Dead>)>>,
    stars: Single<(&mut Stars, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
    streaks: Res<Streaks>,
    settings: Res<LocalSettings>,
    time: Res<Time>,
    mut smooth: Local<Vec3>,
) {
    /// Seconds to follow a change, as a blast changes where you fly at once.
    const SECONDS: f32 = 0.15;
    /// In radians. Smaller changes aren't worth drawing all of them again.
    const VISIBLE: f32 = 0.0005;

    let velocity = me.map_or(Vec3::ZERO, |it| it.0);
    *smooth = smooth.lerp(velocity, 1.0 - (-time.delta_secs() / SECONDS).exp());
    let stretch = if settings.comfort {
        Vec3::ZERO
    } else {
        streaks.stretch(*smooth)
    };
    let (mut stars, mesh) = stars.into_inner();
    let ends = stretch == Vec3::ZERO && stars.stretch != Vec3::ZERO;
    if stars.stretch.distance(stretch) < VISIBLE && !ends {
        return;
    }
    if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
        *mesh = star_mesh(&stars.stars, stretch);
        stars.stretch = stretch;
    }
}

fn keep_stars_around_camera(
    camera: Single<&Transform, (With<Camera3d>, Without<Stars>)>,
    mut stars: Single<&mut Transform, With<Stars>>,
) {
    stars.translation = camera.translation;
}

#[derive(Component)]
struct Dust;

fn keep_dust_in_the_arena(map: Res<Map>, mut dust: Single<&mut Transform, With<Dust>>) {
    dust.set_if_neq(Transform::from_translation(map.middle));
}

/// Specks floating between the asteroids. Stars only show turning; these drift past
/// as you move, which is what makes speed readable in empty space.
fn spawn_dust(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    const RADIUS: f32 = 190.0;
    let mut random = Random(2);
    let specks = (0..2500).map(|_| Speck {
        // The cube root spreads them evenly through the volume.
        position: random.direction() * RADIUS * random.unit().cbrt(),
        facing: random.direction(),
        size: 0.08 + 0.17 * random.unit(),
        color: LinearRgba::rgb(0.35, 0.38, 0.45),
    });
    commands.spawn((
        Name::new("Dust"),
        Dust,
        Mesh3d(meshes.add(speck_mesh(specks))),
        MeshMaterial3d(materials.add(glowing())),
    ));
}

fn glowing() -> StandardMaterial {
    StandardMaterial {
        unlit: true,
        cull_mode: None,
        ..default()
    }
}

struct Speck {
    position: Vec3,
    facing: Vec3,
    size: f32,
    color: LinearRgba,
}

/// All specks in one mesh, so thousands of them are a single draw.
fn speck_mesh(specks: impl Iterator<Item = Speck>) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for speck in specks {
        let (right, up) = speck.facing.any_orthonormal_pair();
        let first = positions.len() as u32;
        for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            positions.push(speck.position + (right * x + up * y) * speck.size);
            normals.push(speck.facing);
            colors.push(speck.color.with_alpha(1.0).to_f32_array());
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Tiny seeded generator, so every player sees the same arena.
pub struct Random(pub u64);

impl Random {
    /// From 0 up to 1.
    pub fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (scramble(self.0) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Evenly spread over the sphere.
    fn direction(&mut self) -> Vec3 {
        let z = self.unit() * 2.0 - 1.0;
        let angle = self.unit() * std::f32::consts::TAU;
        let ring = (1.0 - z * z).sqrt();
        Vec3::new(ring * angle.cos(), ring * angle.sin(), z)
    }
}

/// The SplitMix64 mixing step.
fn scramble(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Smooth random blobs, about one unit across, from 0 to 1.
fn noise(p: Vec3) -> f32 {
    let cell = p.floor().as_ivec3();
    let t = p - p.floor();
    let t = t * t * (3.0 - 2.0 * t);
    let corner = |x, y, z| {
        let c = cell + IVec3::new(x, y, z);
        let key = (c.x as u64 & 0xFFFF) | (c.y as u64 & 0xFFFF) << 16 | (c.z as u64 & 0xFFFF) << 32;
        Random(key).unit()
    };
    let edge = |y, z| corner(0, y, z).lerp(corner(1, y, z), t.x);
    let face = |z| edge(0, z).lerp(edge(1, z), t.y);
    face(0).lerp(face(1), t.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_stays_in_range() {
        let mut random = Random(7);
        for _ in 0..10_000 {
            assert!((0.0..1.0).contains(&random.unit()));
            assert!((random.direction().length() - 1.0).abs() < 1e-4);
        }
    }

    fn star(direction: Vec3) -> Star {
        Star {
            direction,
            size: 2.0,
            color: LinearRgba::WHITE,
        }
    }

    /// From the middle of its two bright corners to the middle of the others.
    fn streak(star: &Star, velocity: Vec3) -> Vec3 {
        let corners = star.corners(Streaks::default().stretch(velocity));
        let brightest = corners.iter().map(|it| it.1).fold(0.0, f32::max);
        let (near, far): (Vec<_>, Vec<_>) = corners.iter().partition(|it| it.1 == brightest);
        let middle = |of: &[(Vec3, f32)]| of.iter().map(|it| it.0).sum::<Vec3>() / of.len() as f32;
        if far.is_empty() {
            Vec3::ZERO
        } else {
            assert_eq!((near.len(), far.len()), (2, 2));
            middle(&far) - middle(&near)
        }
    }

    #[test]
    fn stars_stretch_away_from_where_you_fly() {
        let ahead = Vec3::NEG_Z;
        for velocity in [Vec3::ZERO, ahead * 9.0, ahead * 30.0] {
            assert_eq!(streak(&star(Vec3::X), velocity), Vec3::ZERO);
        }
        let mut random = Random(3);
        for _ in 0..100 {
            let star = star(random.direction());
            let (slow, fast) = (streak(&star, ahead * 45.0), streak(&star, ahead * 90.0));
            assert!(fast.length() > slow.length());
            assert!(fast.normalize().dot(ahead) < 0.1, "{fast}");
            assert!(fast.length() < 6f32.to_radians() * Star::DISTANCE + 3.0);
        }
        // Where you fly to, they stay points.
        assert_eq!(streak(&star(ahead), ahead * 90.0), Vec3::ZERO);
        assert_eq!(streak(&star(-ahead), ahead * 90.0), Vec3::ZERO);
    }
}
