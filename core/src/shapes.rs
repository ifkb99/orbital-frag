//! What structures are made of: a few simple shapes that everything else is put together
//! from. The simulation makes them solid, and the client makes them visible.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Width, height and depth are along X, Y and Z. North is towards -Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Also walls.
    Block,
    /// Round, and as deep as it's wide.
    Pillar,
    /// A roof on four legs.
    Platform,
    /// A platform with a ramp on its south side. The size is the one of the platform.
    Deck,
    /// Rises towards the north.
    Ramp,
    /// To go through from south to north.
    Arch,
}

/// How thick platforms, and the tops of arches, are.
pub const THICKNESS: f32 = 0.5;

/// One simple shape, in the space of the structure.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub shape: Shape,
    /// Of its middle.
    pub at: Vec3,
}

/// Each one is given by its whole size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Block(Vec3),
    Pillar {
        radius: f32,
        height: f32,
    },
    /// Half a block: full height at -Z, none at +Z.
    Wedge(Vec3),
}

impl Kind {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Block => "the block",
            Self::Pillar => "the pillar",
            Self::Platform => "the platform",
            Self::Deck => "the deck",
            Self::Ramp => "the ramp",
            Self::Arch => "the arch",
        }
    }

    /// How far it reaches along the ground from its middle.
    pub fn reach(self, size: Vec3) -> f32 {
        match self {
            Self::Pillar => size.x / 2.0,
            _ => size.xz().length() / 2.0,
        }
    }

    /// The same, with the ramp of a deck, more or less.
    pub fn reach_with_ramp(self, size: Vec3) -> f32 {
        match self {
            Self::Deck => size.z / 2.0 + size.y * 2.0,
            _ => self.reach(size),
        }
    }

    /// Everything starts below the ground, deep enough to have no gap below it where the
    /// ground curves away. That depends on the radius of the asteroid. Nothing does for
    /// things that float.
    pub fn parts(self, size: Vec3, radius: Option<f32>) -> Vec<Part> {
        let drop = |reach: f32| {
            radius.map_or(0.0, |radius| {
                radius - (radius.powi(2) - reach.min(radius * 0.9).powi(2)).sqrt() + 0.3
            })
        };
        let depth = drop(self.reach(size));
        let Vec3 {
            x: width,
            y: height,
            z: length,
        } = size;
        // From the bottom up to this height.
        let block = |x: f32, z: f32, top: f32, width: f32, length: f32| Part {
            shape: Shape::Block(Vec3::new(width, top + depth, length)),
            at: Vec3::new(x, (top - depth) / 2.0, z),
        };
        // From its top at `z` down to `depth`, so that there's no step at its foot. The
        // slope is how far it goes for each metre down.
        let ramp = |width: f32, slope: f32, z: f32, depth: f32| {
            let whole = Vec3::new(width, height + depth, (height + depth) * slope);
            Part {
                shape: Shape::Wedge(whole),
                at: Vec3::new(0.0, (height - depth) / 2.0, z + whole.z / 2.0),
            }
        };
        let thickness = THICKNESS.min(height);
        let roof = Part {
            shape: Shape::Block(Vec3::new(width, thickness, length)),
            at: Vec3::Y * (height - thickness / 2.0),
        };
        match self {
            Self::Block => vec![block(0.0, 0.0, height, width, length)],
            Self::Pillar => vec![Part {
                shape: Shape::Pillar {
                    radius: width / 2.0,
                    height: height + depth,
                },
                at: Vec3::Y * (height - depth) / 2.0,
            }],
            Self::Platform => {
                let leg = 0.6_f32.min(width / 3.0).min(length / 3.0);
                let (x, z) = ((width - leg) / 2.0, (length - leg) / 2.0);
                [(x, z), (-x, z), (x, -z), (-x, -z)]
                    .map(|(x, z)| block(x, z, height - thickness, leg, leg))
                    .into_iter()
                    .chain([roof])
                    .collect()
            }
            Self::Deck => {
                let mut parts = Self::Platform.parts(size, radius);
                let (slope, foot) = deck_slope(size, radius);
                parts.push(ramp(width.min(4.0), slope, length / 2.0, drop(foot)));
                parts
            }
            Self::Ramp => vec![ramp(width, length / height, -length / 2.0, depth)],
            Self::Arch => {
                let post = 1.0_f32.min(width / 4.0);
                let x = (width - post) / 2.0;
                vec![
                    block(x, 0.0, height - thickness, post, length),
                    block(-x, 0.0, height - thickness, post, length),
                    roof,
                ]
            }
        }
    }
}

/// How far the ramp of a deck goes for each metre down, and how far from the middle of the
/// deck it meets the ground.
///
/// The ground curves away below it, so a gentle slope would never get there. This one always
/// arrives at the same angle to the ground, and gets steeper towards the top.
fn deck_slope(size: Vec3, radius: Option<f32>) -> (f32, f32) {
    const AT_THE_FOOT: f32 = 20.0_f32.to_radians();

    let edge = size.z / 2.0;
    let Some(radius) = radius else {
        return (2.0, edge + size.y * 2.0);
    };
    let top = Vec2::new(edge, radius + size.y);
    // A straight line passes the asteroid's middle at the same distance all along.
    let at_the_top = (radius * AT_THE_FOOT.cos() / top.length()).acos();
    let around = top.x.atan2(top.y);
    let slope = 1.0 / (at_the_top + around).tan();
    (slope, radius * (around + at_the_top - AT_THE_FOOT).sin())
}

impl Shape {
    /// The corners of a wedge's side, going around it.
    pub fn wedge_side(size: Vec3) -> [Vec2; 3] {
        let half = size / 2.0;
        // As (z, y).
        [
            Vec2::new(-half.z, half.y),
            Vec2::new(-half.z, -half.y),
            Vec2::new(half.z, -half.y),
        ]
    }

    fn collider(self) -> Collider {
        match self {
            Self::Block(size) => Collider::cuboid(size.x, size.y, size.z),
            Self::Pillar { radius, height } => Collider::cylinder(radius, height),
            Self::Wedge(size) => {
                let corners: Vec<Vec3> = (Self::wedge_side(size).into_iter())
                    .flat_map(|it| [-0.5, 0.5].map(|x| Vec3::new(x * size.x, it.y, it.x)))
                    .collect();
                Collider::convex_hull(&corners)
                    // Only if it's too flat to be anything.
                    .unwrap_or_else(|| Collider::cuboid(size.x, size.y, size.z))
            }
        }
    }
}

pub fn collider(parts: &[Part]) -> Collider {
    match parts {
        // A single block behaves better than a collection of one.
        [only] if only.at == Vec3::ZERO => only.shape.collider(),
        _ => Collider::compound(
            (parts.iter())
                .map(|part| (part.at, Quat::IDENTITY, part.shape.collider()))
                .collect(),
        ),
    }
}
