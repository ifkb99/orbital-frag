//! The title: ORBIFRAG in neon tubes, with a black hole for its O. Its disk turns, and specks
//! of light spiral into it.
//!
//! The menu draws it in every frame. The web page shows it before the game has loaded, so
//! the tests write the same shapes, moving the same way, as SVG files: `web/logo.svg`, and
//! the tab's icon `web/icon.svg`. A test fails when those are out of date.

use std::f32::consts::{PI, TAU};
use std::mem::take;

use bevy::math::{Rot2, Vec2, vec2};
use bevy_egui::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Seconds until it all looks the same again.
pub const LOOP: f32 = 3.0;

/// What the drawing covers, glow included: left, top, width and height, where the
/// letters are 10 high.
const VIEW: [f32; 4] = [-6.0, -1.5, 92.0, 13.0];

/// Width for each unit of height.
pub const ASPECT: f32 = VIEW[2] / VIEW[3];

/// Height of the letters.
const HEIGHT: f32 = 10.0;
const GAP: f32 = 3.6;
/// How far the letters lean forward.
const LEAN: f32 = 0.22;

/// A neon colour: the glow around the tube, and the nearly white tube itself.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Neon {
    glow: [u8; 3],
    core: [u8; 3],
}

const fn neon(glow: u32, core: u32) -> Neon {
    const fn rgb(hex: u32) -> [u8; 3] {
        [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
    }
    Neon {
        glow: rgb(glow),
        core: rgb(core),
    }
}

const CYAN: Neon = neon(0x20c8ff, 0xe8fbff);
const PINK: Neon = neon(0xff2e63, 0xffe3ea);
const GOLD: Neon = neon(0xffb020, 0xfff1c8);
const ORANGE: Neon = neon(0xff6a1a, 0xffe2b0);
const WHITE: Neon = neon(0xffffff, 0xffffff);

/// A tube is drawn three times, widest and faintest first: width and opacity, and whether
/// it's the core.
const LAYERS: [(f32, f32, bool); 3] = [(2.5, 0.15, false), (1.6, 0.45, false), (0.7, 1.0, true)];

/// The middle line of each stroke of a letter, upright, from its bottom left corner going up.
type Letter = (f32, &'static [(&'static [[f32; 2]], bool)]);

const R: Letter = (
    8.0,
    &[
        (
            &[
                [0., 10.],
                [0., 0.],
                [6., 0.],
                [8., 2.],
                [8., 3.],
                [6., 5.],
                [0., 5.],
            ],
            false,
        ),
        (&[[4., 5.], [8., 9.], [8., 10.]], false),
    ],
);
const B: Letter = (
    8.0,
    &[
        (
            &[
                [0., 0.],
                [6., 0.],
                [8., 2.],
                [8., 3.],
                [6.5, 5.],
                [8., 7.],
                [8., 8.],
                [6., 10.],
                [0., 10.],
            ],
            true,
        ),
        (&[[0., 5.], [6.5, 5.]], false),
    ],
);
const I: Letter = (0.0, &[(&[[0., 0.], [0., 10.]], false)]);
const F: Letter = (
    7.0,
    &[
        (&[[7.5, 0.], [0., 0.], [0., 10.]], false),
        (&[[0., 5.], [5.5, 5.]], false),
    ],
);
const A: Letter = (
    8.0,
    &[
        (
            &[[0., 10.], [0., 2.], [2., 0.], [6., 0.], [8., 2.], [8., 10.]],
            false,
        ),
        (&[[0., 6.], [8., 6.]], false),
    ],
);
const G: Letter = (
    8.0,
    &[(
        &[
            [8., 2.2],
            [6., 0.],
            [2., 0.],
            [0., 2.],
            [0., 8.],
            [2., 10.],
            [6., 10.],
            [8., 8.],
            [8., 5.],
            [4.5, 5.],
        ],
        false,
    )],
);

/// After the O, which is the black hole.
const WORD: [(Letter, Neon); 7] = [
    (R, CYAN),
    (B, CYAN),
    (I, CYAN),
    (F, PINK),
    (R, PINK),
    (A, PINK),
    (G, PINK),
];

/// Width of the O.
const O: f32 = 10.0;
/// The middle of the black hole, leaning like the letters.
const CENTER: Vec2 = vec2(O / 2.0 + HEIGHT / 2.0 * LEAN, HEIGHT / 2.0);
/// The disk is tipped towards you, and turned this much.
const TILT: f32 = -14.0 * PI / 180.0;

/// A ring of the disk around the hole.
struct Ring {
    across: f32,
    high: f32,
    neon: Neon,
    brightness: f32,
    /// How far its streaks go in a loop, in the space between two streaks.
    speed: f32,
}

const RINGS: [Ring; 2] = [
    Ring {
        across: 9.4,
        high: 2.4,
        neon: ORANGE,
        brightness: 1.0,
        speed: 1.0,
    },
    Ring {
        across: 7.5,
        high: 1.85,
        neon: GOLD,
        brightness: 0.75,
        speed: 2.0,
    },
];

/// Bright patches going around each ring.
const STREAKS: usize = 3;
/// How much of a ring a streak covers.
const STREAK: f32 = 0.09;
/// Points around a ring.
const SAMPLES: usize = 96;
/// How bright the rings are between the streaks.
const DIM: f32 = 0.55;

/// Specks of light that fall in: when in its fall each starts the loop, how far around
/// it starts, and its colour. Each falls for a whole loop.
const SPECKS: [(f32, f32, Neon); 12] = [
    (0.00, 0.30, GOLD),
    (0.47, -0.50, ORANGE),
    (0.81, 0.10, WHITE),
    (0.23, 0.55, GOLD),
    (0.62, -0.20, ORANGE),
    (0.09, -0.45, GOLD),
    (0.35, 0.40, WHITE),
    (0.74, -0.10, ORANGE),
    (0.15, 0.25, GOLD),
    (0.55, -0.35, ORANGE),
    (0.92, 0.05, WHITE),
    (0.29, 0.50, GOLD),
];

/// A point on an ellipse around the hole, in the disk's plane, at an angle from its front
/// right. Angles from 0 to π are in front of the hole.
fn around(across: f32, high: f32, angle: f32) -> Vec2 {
    CENTER + Rot2::radians(TILT) * vec2(across * angle.cos(), high * angle.sin())
}

fn in_front(angle: f32) -> bool {
    angle.rem_euclid(TAU) < PI
}

/// Something to draw, in the units of the letters.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Line {
        points: Vec<Vec2>,
        closed: bool,
        /// Whether its start and its end are rounded. Pieces of a cut line aren't, where
        /// they were cut.
        caps: [bool; 2],
        width: f32,
        color: [u8; 3],
        opacity: f32,
    },
    Disc {
        center: Vec2,
        radius: f32,
        color: [u8; 3],
        opacity: f32,
    },
}

/// A line of neon, before it's drawn in layers.
struct Tube {
    points: Vec<Vec2>,
    closed: bool,
    caps: [bool; 2],
    neon: Neon,
    thickness: f32,
    brightness: f32,
}

impl Tube {
    fn open(points: Vec<Vec2>, neon: Neon, thickness: f32, brightness: f32) -> Self {
        Tube {
            points,
            closed: false,
            caps: [true; 2],
            neon,
            thickness,
            brightness,
        }
    }
}

/// Each layer of all the tubes before the next layer, so that one tube's glow never covers
/// another's core.
fn light(tubes: &[Tube], marks: &mut Vec<Mark>) {
    for (width, opacity, core) in LAYERS {
        for tube in tubes {
            marks.push(Mark::Line {
                points: tube.points.clone(),
                closed: tube.closed,
                caps: tube.caps,
                width: width * tube.thickness,
                color: if core { tube.neon.core } else { tube.neon.glow },
                opacity: (opacity * tube.brightness).min(1.0),
            });
        }
    }
}

fn letters() -> Vec<Tube> {
    let mut tubes = Vec::new();
    let mut left = O + GAP;
    for ((width, strokes), neon) in WORD {
        for (points, closed) in strokes {
            let lean = |[x, y]: [f32; 2]| vec2(left + x + (HEIGHT - y) * LEAN, y);
            tubes.push(Tube {
                points: points.iter().copied().map(lean).collect(),
                closed: *closed,
                ..Tube::open(Vec::new(), neon, 1.0, 1.0)
            });
        }
        left += width + GAP;
    }
    tubes
}

/// Angles from `from` to `to`, in `steps` steps.
fn angles(from: f32, to: f32, steps: usize) -> impl Iterator<Item = f32> {
    (0..=steps).map(move |step| from + (to - from) * step as f32 / steps as f32)
}

fn arc(across: f32, high: f32, from: f32, to: f32) -> Vec<Vec2> {
    angles(from, to, 48)
        .map(|angle| around(across, high, angle))
        .collect()
}

/// Half of each ring, faint: the back half from π to 2π, or the front half.
fn rings(front: bool) -> Vec<Tube> {
    let from = if front { 0.0 } else { PI };
    (RINGS.iter())
        .map(|ring| {
            let points = angles(from, from + PI, SAMPLES / 2)
                .map(|angle| around(ring.across, ring.high, angle))
                .collect();
            Tube {
                caps: [false; 2],
                ..Tube::open(points, ring.neon, 0.75, ring.brightness * DIM)
            }
        })
        .collect()
}

/// The points around a ring, starting at angle 0, and how far along the ring each one is,
/// from 0 to 1.
fn ring_path(ring: &Ring) -> (Vec<Vec2>, Vec<f32>) {
    let points: Vec<_> = angles(0.0, TAU, SAMPLES)
        .map(|angle| around(ring.across, ring.high, angle))
        .collect();
    let mut along = vec![0.0];
    for pair in points.windows(2) {
        along.push(along.last().unwrap() + pair[0].distance(pair[1]));
    }
    let length = *along.last().unwrap();
    (points, along.into_iter().map(|it| it / length).collect())
}

/// Where the streaks of each ring are now, on one half. The SVG makes the same streaks with
/// a dashed line, which goes by distance along the ring, so this does too.
fn streaks(seconds: f32, front: bool) -> Vec<Tube> {
    let mut tubes = Vec::new();
    for ring in &RINGS {
        let (points, along) = ring_path(ring);
        let at = |share: f32| {
            let share = share.rem_euclid(1.0);
            let next = along.partition_point(|it| *it < share).clamp(1, SAMPLES);
            let part = (share - along[next - 1]) / (along[next] - along[next - 1]);
            let angle = (next as f32 - 1.0 + part) / SAMPLES as f32 * TAU;
            (points[next - 1].lerp(points[next], part), angle)
        };
        let moved = ring.speed * (seconds / LOOP) / STREAKS as f32;
        for streak in 0..STREAKS {
            let middle = streak as f32 / STREAKS as f32 + moved;
            let steps = 12;
            let mut piece: Vec<Vec2> = Vec::new();
            let mut cut_before = false;
            let mut last: Option<(Vec2, bool)> = None;
            for step in 0..=steps {
                let share = middle + STREAK * (step as f32 / steps as f32 - 0.5);
                let (point, angle) = at(share);
                let side = in_front(angle);
                if let Some((last_point, last_side)) = last
                    && last_side != side
                {
                    // Crossed from one half to the other, at the side of the ring. Both
                    // pieces reach over the line, so that no gap shows between them.
                    if last_side == front {
                        piece.push(point);
                        tubes.push(Tube {
                            caps: [!cut_before, false],
                            ..Tube::open(take(&mut piece), ring.neon, 0.75, ring.brightness)
                        });
                    } else {
                        piece.push(last_point);
                    }
                    cut_before = true;
                }
                last = Some((point, side));
                if side == front {
                    piece.push(point);
                }
            }
            if piece.len() > 1 {
                tubes.push(Tube {
                    caps: [!cut_before, true],
                    ..Tube::open(piece, ring.neon, 0.75, ring.brightness)
                });
            }
        }
    }
    tubes
}

/// A speck at a time in its fall, from 0 to 1: where it is, how big and how visible, and
/// whether it's in front of the hole.
fn speck(start: f32, turned: f32, fallen: f32) -> (Vec2, f32, f32, bool) {
    let distance = 10.5 - 6.8 * fallen.powf(1.4);
    // It goes around faster the closer it gets.
    let angle = start * TAU + turned + 2.2 * TAU * fallen.powf(1.5);
    let place = around(distance, distance * 0.255, angle);
    let opacity = (fallen * 5.0).min(1.0) * (1.0 - fallen).powf(0.7);
    (place, 0.7 * (1.0 - 0.5 * fallen), opacity, in_front(angle))
}

fn speck_marks(start: f32, turned: f32, neon: Neon, fallen: f32, marks: &mut Vec<Mark>) {
    let (center, radius, opacity, _) = speck(start, turned, fallen);
    marks.push(Mark::Disc {
        center,
        radius: radius * 2.2,
        color: neon.glow,
        opacity: 0.18 * opacity,
    });
    marks.push(Mark::Disc {
        center,
        radius,
        color: neon.core,
        opacity,
    });
}

fn specks(seconds: f32, front: bool, marks: &mut Vec<Mark>) {
    for (start, turned, neon) in SPECKS {
        let fallen = (start + seconds / LOOP).rem_euclid(1.0);
        if speck(start, turned, fallen).3 == front {
            speck_marks(start, turned, neon, fallen, marks);
        }
    }
}

/// The black of the hole.
fn darkness(radius: f32) -> Mark {
    Mark::Disc {
        center: CENTER,
        radius,
        color: [0; 3],
        opacity: 1.0,
    }
}

/// Light bent around the hole, over its top: the O you read. It shimmers.
fn arch(shimmer: f32) -> Vec<Tube> {
    vec![Tube::open(
        arc(5.0, 5.0, 0.98 * PI, 2.02 * PI),
        GOLD,
        0.9,
        shimmer,
    )]
}

/// How bright the arch is, from 0.7 to 1.
fn shimmer(seconds: f32) -> f32 {
    0.85 + 0.15 * (TAU * seconds / LOOP).cos()
}

/// Light bent under the hole, and the thin ring around its edge.
fn rims() -> Vec<Tube> {
    let mut edge = arc(3.45, 3.45, 0.0, TAU);
    // A closed line comes back to its start by itself. Where a point is there twice, egui
    // draws a sliver.
    edge.pop();
    vec![
        Tube::open(arc(4.3, 4.0, 0.05, PI - 0.05), ORANGE, 0.6, 0.7),
        Tube {
            closed: true,
            caps: [false; 2],
            ..Tube::open(edge, WHITE, 0.45, 1.0)
        },
    ]
}

/// Everything, at a time in seconds, from the back to the front.
pub fn marks(seconds: f32) -> Vec<Mark> {
    let mut marks = Vec::new();
    specks(seconds, false, &mut marks);
    light(&rings(false), &mut marks);
    light(&streaks(seconds, false), &mut marks);
    marks.push(darkness(4.7));
    light(&arch(shimmer(seconds)), &mut marks);
    light(&rims(), &mut marks);
    marks.push(darkness(3.25));
    light(&rings(true), &mut marks);
    light(&streaks(seconds, true), &mut marks);
    specks(seconds, true, &mut marks);
    light(&letters(), &mut marks);
    marks
}

/// egui blends faint colours darker than a browser does, so the glow would almost vanish.
/// This makes it look as it does on the web page.
fn color([r, g, b]: [u8; 3], opacity: f32) -> Color32 {
    let opacity = opacity.clamp(0.0, 1.0).powf(GLOW_IN_EGUI);
    Color32::from_rgba_unmultiplied(r, g, b, (opacity * 255.0).round() as u8)
}

const GLOW_IN_EGUI: f32 = 0.75;

/// Draws it as large as fits in `place`, in the middle.
pub fn paint(painter: &Painter, place: Rect, seconds: f32) {
    let [left, top, width, height] = VIEW;
    let scale = (place.width() / width).min(place.height() / height);
    let middle = vec2(left + width / 2.0, top + height / 2.0);
    let on_screen = |point: Vec2| {
        let point = (point - middle) * scale;
        place.center() + egui::vec2(point.x, point.y)
    };
    for mark in marks(seconds) {
        match mark {
            Mark::Disc {
                center,
                radius,
                color: rgb,
                opacity,
            } => {
                painter.circle_filled(on_screen(center), radius * scale, color(rgb, opacity));
            }
            Mark::Line {
                points,
                closed,
                caps,
                width,
                color: rgb,
                opacity,
            } => {
                let color = color(rgb, opacity);
                let stroke = Stroke::new(width * scale, color);
                let points: Vec<Pos2> = points.into_iter().map(on_screen).collect();
                if !closed {
                    let ends = [
                        (points[0], points[1]),
                        (points[points.len() - 1], points[points.len() - 2]),
                    ];
                    for ((end, inside), cap) in ends.into_iter().zip(caps) {
                        if cap {
                            painter.add(round_end(end, inside, width * scale / 2.0, color));
                        }
                    }
                }
                painter.add(if closed {
                    Shape::closed_line(points, stroke)
                } else {
                    Shape::line(points, stroke)
                });
            }
        }
    }
}

/// Half a disc on the end of a line, which egui leaves square.
fn round_end(end: Pos2, inside: Pos2, radius: f32, color: Color32) -> Shape {
    let out = (end - inside).normalized();
    let side = out.rot90();
    let points = angles(0.0, PI, 10)
        .map(|angle| end + (side * angle.cos() + out * angle.sin()) * radius)
        .collect();
    Shape::convex_polygon(points, color, Stroke::NONE)
}

#[cfg(test)]
mod tests;
