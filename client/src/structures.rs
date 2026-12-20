//! How the things on the map look: walls, roofs, ramps and what floats between them.

use std::f32::consts::TAU;

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use orbifrag_core::{map::Built, shapes::Shape};

use crate::scenery::Random;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, dress_structures);
}

const WALL: LinearRgba = LinearRgba::rgb(0.30, 0.33, 0.38);
/// Wherever you can stand.
const FLOOR: LinearRgba = LinearRgba::rgb(0.62, 0.43, 0.20);
/// Walls of what floats, because the boots don't pull towards it.
const FLOATING: LinearRgba = LinearRgba::rgb(0.16, 0.42, 0.44);

fn dress_structures(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut metal: Local<Option<Handle<StandardMaterial>>>,
    new: Query<(Entity, &Built), Added<Built>>,
) {
    for (entity, built) in &new {
        let metal = metal.get_or_insert_with(|| {
            materials.add(StandardMaterial {
                perceptual_roughness: 0.7,
                ..default()
            })
        });
        commands.entity(entity).insert((
            Mesh3d(meshes.add(mesh(built))),
            MeshMaterial3d(metal.clone()),
        ));
    }
}

fn mesh(built: &Built) -> Mesh {
    let wall = if built.floating { FLOATING } else { WALL };
    let mut panels = Panels::new(wall, built.position);
    for part in &built.parts {
        panels.middle = part.at;
        match part.shape {
            Shape::Block(size) => {
                let half = size / 2.0;
                for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                    for out in [axis, -axis] {
                        // Two directions along the face, so that they and `out` are right-handed.
                        let right = Vec3::new(axis.z, axis.x, axis.y);
                        let up = out.cross(right);
                        panels.face((out - right - up) * half, right * size, up * size, out);
                    }
                }
            }
            Shape::Pillar { radius, height } => {
                const SIDES: usize = 20;
                let edge = |i: usize| {
                    let (sin, cos) = (i as f32 / SIDES as f32 * TAU).sin_cos();
                    Vec3::new(sin, 0.0, cos) * radius
                };
                let half = Vec3::Y * height / 2.0;
                for i in 0..SIDES {
                    let (a, b) = (edge(i), edge(i + 1));
                    panels.face(a - half, b - a, half * 2.0, a + b);
                    panels.triangle([half, a + half, b + half], Vec3::Y);
                    panels.triangle([-half, b - half, a - half], Vec3::NEG_Y);
                }
            }
            Shape::Wedge(size) => {
                let [top, back, tip] = Shape::wedge_side(size);
                let corner = |side: f32, it: Vec2| Vec3::new(side * size.x / 2.0, it.y, it.x);
                let across = Vec3::X * size.x;
                let slope = corner(-1.0, top) - corner(-1.0, tip);
                panels.face(corner(-1.0, tip), across, slope, across.cross(slope));
                let rise = corner(1.0, top) - corner(1.0, back);
                panels.face(corner(1.0, back), -across, rise, Vec3::NEG_Z);
                panels.triangle([tip, back, top].map(|it| corner(1.0, it)), Vec3::X);
                panels.triangle([back, tip, top].map(|it| corner(-1.0, it)), Vec3::NEG_X);
            }
        }
    }
    panels.finish()
}

/// Everything is covered in panels of about a metre, each a little lighter or darker than
/// the next. They show how big something is, and how fast you run past it.
struct Panels {
    wall: LinearRgba,
    middle: Vec3,
    random: Random,
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
}

impl Panels {
    fn new(wall: LinearRgba, place: Vec3) -> Self {
        Self {
            wall,
            middle: Vec3::ZERO,
            // So that no two look alike.
            random: Random(u64::from(
                (place.x * 7.0 + place.y * 13.0 + place.z * 31.0).to_bits(),
            )),
            positions: vec![],
            normals: vec![],
            colors: vec![],
        }
    }

    /// The corners go around counterclockwise, seen from outside.
    fn triangle(&mut self, corners: [Vec3; 3], out: Vec3) {
        let out = out.normalize();
        let color = if out.y > 0.6 { FLOOR } else { self.wall };
        let shade = 0.8 + 0.4 * self.random.unit();
        self.add(corners, out, color * shade);
    }

    fn add(&mut self, corners: [Vec3; 3], out: Vec3, color: LinearRgba) {
        for corner in corners {
            self.positions.push(self.middle + corner);
            self.normals.push(out);
            self.colors.push(color.with_alpha(1.0).to_f32_array());
        }
    }

    /// Seen from outside, it goes to the right and up from its first corner.
    fn face(&mut self, corner: Vec3, right: Vec3, up: Vec3, out: Vec3) {
        let out = out.normalize();
        let color = if out.y > 0.6 { FLOOR } else { self.wall };
        let count = |side: Vec3| (side.length().round() as usize).max(1);
        let (columns, rows) = (count(right), count(up));
        let (right, up) = (right / columns as f32, up / rows as f32);
        for column in 0..columns {
            for row in 0..rows {
                let a = corner + right * column as f32 + up * row as f32;
                let (b, c, d) = (a + right, a + right + up, a + up);
                let shade = 0.72 + 0.56 * self.random.unit();
                self.add([a, b, c], out, color * shade);
                self.add([a, c, d], out, color * shade);
            }
        }
    }

    fn finish(self) -> Mesh {
        let count = self.positions.len() as u32;
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32((0..count).collect()))
    }
}

#[cfg(test)]
mod tests {
    use orbifrag_core::map::{MOST_COVER, Map};

    use super::*;

    /// Otherwise, you would look through it from outside.
    #[test]
    fn every_panel_faces_outwards() {
        for built in Map::default().built(MOST_COVER) {
            let mesh = mesh(&built);
            let get = |attribute| mesh.attribute(attribute).unwrap().as_float3().unwrap();
            let corners = get(Mesh::ATTRIBUTE_POSITION).as_chunks::<3>().0;
            let normals = get(Mesh::ATTRIBUTE_NORMAL).as_chunks::<3>().0;
            for (triangle, normal) in corners.iter().zip(normals) {
                let [a, b, c] = triangle.map(Vec3::from);
                let normal = Vec3::from(normal[0]);
                let facing = (b - a).cross(c - a).normalize();
                assert!(facing.dot(normal) > 0.99, "{:?}: {a} {b} {c}", built.kind);
                // Away from the middle of one of the parts.
                let outside = (built.parts.iter()).any(|part| (a - part.at).dot(normal) > 0.0);
                assert!(outside, "{:?}", built.kind);
            }
        }
    }
}
