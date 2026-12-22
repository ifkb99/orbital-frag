//! What the weapons look like, in your hands and in everyone else's: the same model, in two
//! sizes. Few, flat faces, like the asteroids. Each weapon has a shape and a colour of its own,
//! because you should see from far away what's about to hit you.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use orbifrag_core::weapons::Weapon;

type Color = [f32; 3];

const BLACK: Color = [0.008, 0.008, 0.01];
const DARK: Color = [0.065, 0.07, 0.085];
const STEEL: Color = [0.17, 0.18, 0.21];
const WOOD: Color = [0.35, 0.14, 0.05];
const ORANGE: Color = [0.95, 0.2, 0.03];
const YELLOW: Color = [0.9, 0.6, 0.05];

/// One mesh for each weapon, with its colours in it, so that each is a single thing to draw.
#[derive(Resource)]
pub struct GunModels {
    meshes: [Handle<Mesh>; Weapon::ALL.len()],
    material: Handle<StandardMaterial>,
}

impl FromWorld for GunModels {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let meshes = Weapon::ALL.map(|weapon| meshes.add(model(weapon).mesh()));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let material = materials.add(StandardMaterial {
            perceptual_roughness: 0.5,
            ..default()
        });
        Self { meshes, material }
    }
}

impl GunModels {
    /// The barrel points towards -Z.
    pub fn look(&self, weapon: Weapon) -> (Mesh3d, MeshMaterial3d<StandardMaterial>) {
        let mesh = self.meshes[weapon as usize].clone();
        (Mesh3d(mesh), MeshMaterial3d(self.material.clone()))
    }
}

/// In the size that others see: larger than they would be. In m.
fn model(weapon: Weapon) -> Model {
    let mut it = Model::default();
    match weapon {
        // A thick tube, open at the back, with something orange in it.
        Weapon::RocketLauncher => {
            it.lathe(
                Transform::IDENTITY,
                8,
                (-0.5, 0.085, ORANGE),
                &[
                    (-0.56, 0.145, BLACK),
                    (-0.4, 0.145, ORANGE),
                    (-0.36, 0.11, STEEL),
                    (0.4, 0.11, DARK),
                    (0.55, 0.155, ORANGE),
                    (0.47, 0.08, BLACK),
                ],
                Some(ORANGE),
            );
            it.slab(
                0.0,
                &[(0.13, -0.09), (0.21, -0.09), (0.26, -0.27), (0.18, -0.27)],
                0.035,
                0.0,
                STEEL,
            );
            it.slab(
                0.0,
                &[
                    (-0.27, -0.09),
                    (-0.19, -0.09),
                    (-0.2, -0.22),
                    (-0.26, -0.22),
                ],
                0.03,
                0.0,
                STEEL,
            );
            it.slab(
                -0.12,
                &[(-0.2, 0.05), (-0.17, 0.18), (-0.04, 0.18), (-0.04, 0.05)],
                0.03,
                0.0,
                STEEL,
            );
        }
        // Two barrels side by side, with wood.
        Weapon::Shotgun => {
            for side in [-1.0, 1.0] {
                it.lathe(
                    Transform::from_xyz(side * 0.044, 0.035, 0.0),
                    6,
                    (-0.56, 0.03, BLACK),
                    &[(-0.56, 0.05, STEEL), (0.06, 0.05, DARK)],
                    None,
                );
            }
            it.slab(
                0.0,
                &[(-0.42, 0.01), (-0.42, -0.05), (-0.06, -0.09), (-0.06, 0.01)],
                0.1,
                0.03,
                WOOD,
            );
            it.slab(
                0.0,
                &[
                    (-0.06, 0.05),
                    (0.05, 0.1),
                    (0.22, 0.05),
                    (0.22, -0.08),
                    (-0.06, -0.09),
                ],
                0.08,
                0.0,
                STEEL,
            );
            it.slab(
                0.0,
                &[(0.2, 0.045), (0.2, -0.075), (0.58, -0.22), (0.6, -0.03)],
                0.055,
                0.025,
                WOOD,
            );
            it.slab(
                0.0,
                &[(0.08, -0.08), (0.17, -0.08), (0.12, -0.15)],
                0.012,
                0.0,
                DARK,
            );
            it.slab(
                0.0,
                &[(-0.55, 0.07), (-0.53, 0.11), (-0.49, 0.07)],
                0.012,
                0.0,
                YELLOW,
            );
        }
        // A brass cylinder with a side for each of its six rounds, in an open frame.
        Weapon::Revolver => {
            it.lathe(
                Transform::from_xyz(0.0, 0.075, 0.0),
                6,
                (-0.56, 0.028, BLACK),
                &[(-0.56, 0.058, STEEL), (-0.17, 0.058, DARK)],
                None,
            );
            it.lathe(
                Transform::from_xyz(0.0, 0.015, 0.0),
                6,
                (-0.165, 0.08, YELLOW),
                &[(-0.135, 0.108, YELLOW), (0.04, 0.108, YELLOW)],
                Some(YELLOW),
            );
            // Above and below the cylinder, and behind it.
            it.slab(0.0, &rectangle(-0.19, 0.06, 0.112, 0.15), 0.03, 0.0, DARK);
            it.slab(
                0.0,
                &rectangle(-0.19, 0.06, -0.125, -0.085),
                0.03,
                0.0,
                DARK,
            );
            it.slab(
                0.0,
                &[(0.04, 0.15), (0.04, -0.125), (0.17, -0.125), (0.14, 0.09)],
                0.05,
                0.0,
                STEEL,
            );
            it.slab(
                0.0,
                &[(0.05, -0.11), (0.17, -0.11), (0.27, -0.34), (0.15, -0.37)],
                0.045,
                0.018,
                WOOD,
            );
            // What strikes the round, and the sight.
            it.slab(
                0.0,
                &[(0.09, 0.1), (0.21, 0.18), (0.15, 0.06)],
                0.016,
                0.0,
                STEEL,
            );
            it.slab(
                0.0,
                &[(-0.54, 0.12), (-0.47, 0.175), (-0.43, 0.12)],
                0.012,
                0.0,
                YELLOW,
            );
        }
        // A long handle with a heavy head across it.
        Weapon::Hammer => {
            it.lathe(
                Transform::IDENTITY,
                4,
                (-1.0, 0.045, WOOD),
                &[(0.02, 0.045, WOOD), (0.35, 0.058, DARK)],
                Some(STEEL),
            );
            let head = Transform::from_xyz(0.0, 0.0, -1.05)
                .with_rotation(Quat::from_rotation_x(FRAC_PI_2));
            it.lathe(
                head,
                8,
                (-0.26, 0.1, STEEL),
                &[(-0.2, 0.14, STEEL), (0.2, 0.14, DARK), (0.26, 0.1, STEEL)],
                Some(STEEL),
            );
            it.lathe_open(head, 8, (-0.05, 0.147), &[(0.05, 0.147, YELLOW)]);
        }
    }
    it
}

/// As a [`Model::slab`] wants it: along Z, then Y.
fn rectangle(front: f32, back: f32, bottom: f32, top: f32) -> [(f32, f32); 4] {
    [(front, bottom), (back, bottom), (back, top), (front, top)]
}

/// Triangles that don't share corners, so that every face is flat.
#[derive(Default)]
struct Model {
    positions: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
}

impl Model {
    /// Convex, and counterclockwise as seen from outside.
    fn face(&mut self, corners: &[Vec3], [r, g, b]: Color) {
        for i in 1..corners.len() - 1 {
            self.positions
                .extend([corners[0], corners[i], corners[i + 1]]);
            self.colors.extend([[r, g, b, 1.0]; 3]);
        }
    }

    /// Something round around the Z axis, with so many sides. It begins with a flat face, and
    /// each step then goes to another place along the axis and another radius. The outside is
    /// on the outside for steps towards +Z. A step back goes into the inside of a tube.
    fn lathe(
        &mut self,
        place: Transform,
        sides: usize,
        (z, radius, color): (f32, f32, Color),
        steps: &[(f32, f32, Color)],
        end: Option<Color>,
    ) {
        let mut first = ring(place, sides, z, radius);
        first.reverse();
        self.face(&first, color);
        self.lathe_open(place, sides, (z, radius), steps);
        if let (Some(color), Some(&(z, radius, _))) = (end, steps.last()) {
            self.face(&ring(place, sides, z, radius), color);
        }
    }

    fn lathe_open(
        &mut self,
        place: Transform,
        sides: usize,
        (z, radius): (f32, f32),
        steps: &[(f32, f32, Color)],
    ) {
        let mut from = ring(place, sides, z, radius);
        for &(z, radius, color) in steps {
            let to = ring(place, sides, z, radius);
            for i in 0..sides {
                let next = (i + 1) % sides;
                self.face(&[from[i], from[next], to[next], to[i]], color);
            }
            from = to;
        }
    }

    /// Something flat, by its outline from the side: along Z, then Y. It has to be convex. The
    /// bevel cuts off the edges on both sides.
    fn slab(&mut self, x: f32, outline: &[(f32, f32)], half_width: f32, bevel: f32, color: Color) {
        let mut outline: Vec<Vec3> = (outline.iter()).map(|&(z, y)| Vec3::new(x, y, z)).collect();
        let middle = outline.iter().sum::<Vec3>() / outline.len() as f32;
        // Counterclockwise as seen from +X.
        if (outline[1] - outline[0]).cross(outline[2] - outline[1]).x < 0.0 {
            outline.reverse();
        }
        let level = |out: f32, inset: f32| -> Vec<Vec3> {
            (outline.iter())
                .map(|it| *it + (middle - *it).normalize() * inset + Vec3::X * out)
                .collect()
        };
        let mut levels = vec![level(half_width, bevel), level(-half_width, bevel)];
        if bevel > 0.0 {
            levels.insert(1, level(half_width - bevel, 0.0));
            levels.insert(2, level(bevel - half_width, 0.0));
        }
        self.face(&levels[0], color);
        for pair in levels.windows(2) {
            for i in 0..outline.len() {
                let next = (i + 1) % outline.len();
                let [near, far] = [&pair[0], &pair[1]];
                self.face(&[near[i], far[i], far[next], near[next]], color);
            }
        }
        let mut last = levels.pop().unwrap_or_default();
        last.reverse();
        self.face(&last, color);
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_computed_flat_normals()
    }
}

/// Counterclockwise as seen from +Z.
fn ring(place: Transform, sides: usize, z: f32, radius: f32) -> Vec<Vec3> {
    (0..sides)
        .map(|i| {
            let (sin, cos) = ((i as f32 + 0.5) / sides as f32 * TAU).sin_cos();
            place.transform_point(Vec3::new(cos * radius, sin * radius, z))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There can be eight players, each with one of every weapon.
    #[test]
    fn weapons_stay_simple() {
        for weapon in Weapon::ALL {
            let model = model(weapon);
            let triangles = model.positions.len() / 3;
            println!("{weapon:?}: {triangles} triangles");
            assert!((80..=150).contains(&triangles), "{weapon:?}: {triangles}");
            // A flat one has no normal, and would be drawn black.
            for corner in model.positions.chunks(3) {
                let area = (corner[1] - corner[0]).cross(corner[2] - corner[0]);
                assert!(area.length() > 1e-6, "{weapon:?}: {corner:?}");
            }
        }
    }
}
