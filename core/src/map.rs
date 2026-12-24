//! What the arena is made of. The host reads it from a file, so that trying something out
//! takes no new version of the game, and sends it to everyone else.

use std::f32::consts::FRAC_PI_2;

use bevy::{platform::collections::HashSet, prelude::*};
use serde::{Deserialize, Serialize};
use toml::Spanned;

use crate::{
    ground::Ground,
    host::MOST_PLAYERS,
    items::Item,
    player::RADIUS,
    rules::FEWEST_PLAYERS,
    shapes::{Kind, Part},
    trial::MOST_CHECKPOINTS,
};

/// Each field is explained in `map.toml`, where the names are the same.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub middle: Vec3,
    pub asteroids: Vec<AsteroidSpec>,
    pub starts: Vec<Place>,
    #[serde(default)]
    pub structures: Vec<Structure>,
    #[serde(default)]
    pub floating: Vec<Floating>,
    #[serde(default)]
    pub health: Vec<Place>,
    #[serde(default)]
    pub armor: Vec<Place>,
    #[serde(default)]
    pub pak_charge: Vec<Place>,
    #[serde(default)]
    pub pak_refill: Vec<Place>,
    /// For the time trial. See [`crate::trial`].
    #[serde(default)]
    pub checkpoints: Vec<Place>,
    #[serde(default)]
    pub dummies: Vec<Place>,
    /// Runs around this point and the one opposite it.
    pub runner: Option<Place>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsteroidSpec {
    pub name: String,
    pub position: Vec3,
    pub radius: f32,
    #[serde(default = "round")]
    pub stretch: Vec3,
    pub color: [f32; 3],
}

fn round() -> Vec3 {
    Vec3::ONE
}

impl AsteroidSpec {
    pub fn ground(&self) -> Ground {
        Ground::stretched(self.radius, self.stretch)
    }
}

/// Somewhere on an asteroid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub on: String,
    /// Latitude and longitude, in degrees.
    pub at: [f32; 2],
    #[serde(default)]
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Structure {
    pub kind: Kind,
    pub on: String,
    pub at: [f32; 2],
    #[serde(default)]
    pub height: f32,
    /// Like on a compass: 0 is north and 90 is east.
    #[serde(default)]
    pub turn: f32,
    pub size: Vec3,
    #[serde(default = "first")]
    pub cover: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Floating {
    pub kind: Kind,
    /// Of its foot, like on an asteroid.
    pub position: Vec3,
    /// Around the vertical axis, then tilting, then rolling.
    #[serde(default)]
    pub turn: [f32; 3],
    pub size: Vec3,
    #[serde(default = "first")]
    pub cover: u8,
}

fn first() -> u8 {
    1
}

/// The most that `cover` goes up to.
pub const MOST_COVER: u8 = 3;

/// The one that comes with the game.
pub const BUILT_IN: &str = include_str!("../../map.toml");

/// What a file says about its map. It's not a part of [`Map`], which decides which ghosts
/// count: they should outlast a new title.
#[derive(Debug, Default, PartialEq)]
pub struct About {
    pub title: Option<String>,
    pub author: Option<String>,
    /// How many people it's made for, if it's fewer than usual, as for duels.
    pub players: Option<usize>,
}

/// A map file, or what's wrong with it.
pub fn read(text: &str) -> Result<(About, Map), String> {
    #[derive(Deserialize)]
    struct Raw {
        title: Option<Spanned<String>>,
        author: Option<Spanned<String>>,
        players: Option<Spanned<usize>>,
    }

    let raw: Raw = toml::from_str(text).map_err(|error| error.to_string())?;
    // Spaces instead of these lines, so that mistakes in others are still where it says.
    let mut rest = text.to_owned();
    let values = [
        raw.title.as_ref().map(Spanned::span),
        raw.author.as_ref().map(Spanned::span),
        raw.players.as_ref().map(Spanned::span),
    ];
    for value in values.into_iter().flatten() {
        let start = text[..value.start].rfind('\n').map_or(0, |it| it + 1);
        let line = start..value.end;
        let blank = |c: char| {
            if c == '\n' {
                "\n".into()
            } else {
                " ".repeat(c.len_utf8())
            }
        };
        let blank: String = text[line.clone()].chars().map(blank).collect();
        rest.replace_range(line, &blank);
    }
    let map: Map = toml::from_str(&rest).map_err(|error| error.to_string())?;
    let about = About {
        title: raw.title.map(Spanned::into_inner),
        author: raw.author.map(Spanned::into_inner),
        players: raw.players.map(Spanned::into_inner),
    };
    let mut problems = map.problems();
    if let Some(players) = about.players
        && !(FEWEST_PLAYERS..=MOST_PLAYERS).contains(&players)
    {
        problems.push(format!(
            "players must be {FEWEST_PLAYERS} to {MOST_PLAYERS}, not {players}"
        ));
    }
    match problems {
        problems if problems.is_empty() => Ok((about, map)),
        problems => Err(problems.join("\n")),
    }
}

impl Default for Map {
    fn default() -> Self {
        Self::read(BUILT_IN).expect("a test reads it too")
    }
}

impl Map {
    /// Or what's wrong with it.
    pub fn read(text: &str) -> Result<Self, String> {
        read(text).map(|(_, map)| map)
    }

    /// Nothing here can be trusted: people make mistakes, and others' maps come from
    /// machines we know nothing about.
    pub fn problems(&self) -> Vec<String> {
        /// Further out than any arena, in m.
        const FAR: f32 = 2000.0;
        const MOST: usize = 500;

        let mut problems = Vec::new();
        let mut check = |fine: bool, problem: String| {
            if !fine {
                problems.push(problem);
            }
        };
        let near = |place: Vec3| place.is_finite() && place.length() < FAR;

        check(near(self.middle), "middle is too far away".into());
        let count = self.asteroids.len();
        check(
            (1..=20).contains(&count),
            format!("there must be 1 to 20 asteroids, not {count}"),
        );
        let mut names = HashSet::new();
        for AsteroidSpec {
            name,
            position,
            radius,
            stretch,
            color,
        } in &self.asteroids
        {
            check(
                names.insert(name.as_str()),
                format!("two asteroids are called {name:?}"),
            );
            check(near(*position), format!("{name:?} is too far away"));
            check(
                (3.0..=200.0).contains(radius),
                format!("the radius of {name:?} must be from 3 to 200, not {radius}"),
            );
            check(
                stretch
                    .to_array()
                    .iter()
                    .all(|it| (0.3..=4.0).contains(it) && (3.0..=200.0).contains(&(it * radius))),
                format!(
                    "{name:?} can be stretched by 0.3 to 4, and to 3 to 200 m from its middle, \
                     not by {stretch}"
                ),
            );
            check(
                color.iter().all(|part| (0.0..=1.0).contains(part)),
                format!("the colour of {name:?} must be three numbers from 0 to 1"),
            );
        }
        let count = self.starts.len();
        check(
            (MOST_PLAYERS..=MOST).contains(&count),
            format!("there must be at least {MOST_PLAYERS} places to start, not {count}"),
        );
        let items: usize = Item::ALL.map(|it| self.places(it).len()).iter().sum();
        let count = self.structures.len() + self.floating.len() + items + self.dummies.len();
        check(
            count <= MOST,
            format!("{count} things are too many, the most is {MOST}"),
        );

        let count = self.checkpoints.len();
        check(
            count <= MOST_CHECKPOINTS,
            format!("{count} checkpoints are too many, the most is {MOST_CHECKPOINTS}"),
        );

        let places = (self.starts.iter())
            .chain(&self.checkpoints)
            .chain(Item::ALL.into_iter().flat_map(|it| self.places(it)))
            .chain(&self.dummies)
            .chain(&self.runner)
            .map(|it| (&it.on, it.at, it.height, "a place"))
            .chain(
                (self.structures.iter()).map(|it| (&it.on, it.at, it.height, it.kind.describe())),
            );
        for (on, at, height, what) in places {
            let which = format!("{what} at {at:?} on {on:?}");
            check(
                names.contains(on.as_str()),
                format!("{which}: there's no such asteroid"),
            );
            check(
                (-90.0..=90.0).contains(&at[0]) && (-360.0..=360.0).contains(&at[1]),
                format!("{which}: needs a latitude from -90 to 90 and a longitude up to 360"),
            );
            check(
                (-50.0..=200.0).contains(&height),
                format!("{which}: the height {height} is out of range"),
            );
        }
        let built = (self.structures.iter())
            .map(|it| {
                (
                    it.kind,
                    it.size,
                    it.cover,
                    vec![it.turn],
                    format!("{:?}", it.at),
                )
            })
            .chain(self.floating.iter().map(|it| {
                let turn = it.turn.to_vec();
                (it.kind, it.size, it.cover, turn, it.position.to_string())
            }));
        for (kind, size, cover, turn, at) in built {
            let which = format!("{} at {at}", kind.describe());
            check(
                size.to_array().iter().all(|it| (0.2..=100.0).contains(it)),
                format!("{which}: each size must be from 0.2 to 100, not {size}"),
            );
            check(
                (1..=MOST_COVER).contains(&cover),
                format!("{which}: cover must be 1, 2 or 3, not {cover}"),
            );
            check(
                turn.iter().all(|it| (-360.0..=360.0).contains(it)),
                format!("{which}: can't be turned by {turn:?}"),
            );
        }
        for piece in &self.floating {
            let at = piece.position;
            check(
                near(at),
                format!("the floating piece at {at} is too far away"),
            );
        }
        problems
    }

    /// Where these lie.
    pub fn places(&self, item: Item) -> &[Place] {
        match item {
            Item::Health => &self.health,
            Item::Armor => &self.armor,
            Item::Charge => &self.pak_charge,
            Item::Refill => &self.pak_refill,
        }
    }

    fn asteroid(&self, name: &str) -> &AsteroidSpec {
        (self.asteroids.iter())
            .find(|it| it.name == name)
            .unwrap_or(&self.asteroids[0])
    }

    /// On the ground there, with Y pointing away from it and -Z to the north.
    fn ground(&self, on: &str, [latitude, longitude]: [f32; 2], height: f32) -> Transform {
        let asteroid = self.asteroid(on);
        let ground = asteroid.ground();
        let rotation = Quat::from_rotation_y(longitude.to_radians())
            * Quat::from_rotation_x(FRAC_PI_2 - latitude.to_radians());
        let out = rotation * Vec3::Y;
        if !ground.is_ball() {
            // As on a globe that was stretched with everything on it. Then things are tipped
            // over until they stand straight up again.
            let point = ground.point(out);
            let (up, _) = ground.above(point);
            return Transform {
                translation: asteroid.position + point + up * height,
                rotation: Quat::from_rotation_arc(out, up) * rotation,
                scale: Vec3::ONE,
            };
        }
        Transform {
            translation: asteroid.position + out * (asteroid.radius + height),
            rotation,
            scale: Vec3::ONE,
        }
    }

    /// Where the body of someone who stands there is.
    pub fn standing(&self, place: &Place) -> Vec3 {
        let ground = self.ground(&place.on, place.at, place.height);
        ground.translation + ground.up() * RADIUS
    }

    /// The middle of the asteroid that it's on, and its shape.
    pub fn asteroid_of(&self, place: &Place) -> (Vec3, Ground) {
        let asteroid = self.asteroid(&place.on);
        (asteroid.position, asteroid.ground())
    }

    /// Which way is up there.
    pub fn up(&self, place: &Place) -> Vec3 {
        self.ground(&place.on, place.at, 0.0).up().into()
    }

    /// There are always enough for everyone, and after the last one comes the first.
    pub fn start(&self, number: usize) -> Vec3 {
        self.standing(&self.starts[number % self.starts.len()])
    }

    /// The other way around: how you would write down this place in the file.
    pub fn describe(&self, position: Vec3) -> Place {
        let height = |it: &AsteroidSpec| it.ground().height(position - it.position);
        let nearest = (self.asteroids.iter())
            .min_by(|a, b| height(a).total_cmp(&height(b)))
            .expect("there's always one");
        let ground = nearest.ground();
        let out = ground.on_ball(ground.nearest(position - nearest.position));
        Place {
            on: nearest.name.clone(),
            at: [
                out.y.clamp(-1.0, 1.0).asin().to_degrees(),
                out.x.atan2(out.z).to_degrees(),
            ],
            height: height(nearest) - RADIUS,
        }
    }

    /// Everything that's there with this much cover.
    pub fn built(&self, cover: u8) -> impl Iterator<Item = Built> {
        let structures = (self.structures.iter())
            .filter(move |it| it.cover <= cover)
            .map(|it| {
                let ground = self.ground(&it.on, it.at, it.height);
                // What's on top of something else has no ground to go into.
                let radius = (it.height == 0.0).then(|| {
                    let asteroid = self.asteroid(&it.on);
                    (asteroid.ground()).curve(
                        ground.translation - asteroid.position,
                        it.kind.reach_with_ramp(it.size),
                    )
                });
                Built {
                    kind: it.kind,
                    floating: false,
                    position: ground.translation,
                    rotation: ground.rotation * Quat::from_rotation_y(-it.turn.to_radians()),
                    parts: it.kind.parts(it.size, radius),
                }
            });
        let floating = (self.floating.iter())
            .filter(move |it| it.cover <= cover)
            .map(|it| {
                let [turn, tilt, roll] = it.turn.map(f32::to_radians);
                Built {
                    kind: it.kind,
                    floating: true,
                    position: it.position,
                    rotation: Quat::from_euler(EulerRot::YXZ, -turn, tilt, roll),
                    parts: it.kind.parts(it.size, None),
                }
            });
        structures.chain(floating)
    }
}

/// Something that people made, where it really is.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Built {
    pub kind: Kind,
    pub floating: bool,
    pub position: Vec3,
    pub rotation: Quat,
    pub parts: Vec<Part>,
}

/// What's wrong with the file, if it couldn't be used the last time it was read.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct MapTrouble(pub String);

/// A map that never changes, so that new ideas for the real one don't break tests of
/// something else.
pub const FOR_TESTS: &str = include_str!("test_map.toml");
