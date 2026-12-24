//! Where players are, how fast they go and which way up they are, in fewer bytes.
//!
//! The host sends these for everyone who moves, 64 times a second. As plain numbers they'd take
//! 40 bytes for each player. Here it's 24.
//!
//! Every machine rounds them at the end of every tick, the host too, so what arrives is exactly
//! what the host has. Rounding only what's sent isn't enough: everyone simulates on from there,
//! small differences grow, and there were twice as many replays.

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_replicon::prelude::{AppRuleExt, RuleFns};
use serde::{Deserialize, Serialize};

use lightyear::prelude::PredictionSystems;

use crate::{controls, player::Player};

/// Whole numbers take fewer bytes, the smaller they are: 3 each up to 512 m from the middle of
/// space, and 4 further out.
type Place = Steps<2048>;

/// 3 bytes each up to 128 m/s. Finer than places, because every tick of pull is rounded too:
/// 10 seconds of drifting end 1 cm from where they would otherwise, instead of 3.
type Speed = Steps<8192>;

/// Instead of the plain numbers that lightyear's plugin for the physics sends. Which is why it
/// has to be added after that, and more important than its rules.
pub fn plugin(app: &mut App) {
    const PRIORITY: usize = 10;

    rounding(app);
    app.replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<Position>::new_as::<Place>(),
    )
    .replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<LinearVelocity>::new_as::<Speed>(),
    )
    .replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<Rotation>::new_as::<Turn>(),
    );
}

fn rounding(app: &mut App) {
    app.add_systems(
        FixedPostUpdate,
        round
            .after(PhysicsSystems::Writeback)
            .before(PredictionSystems::UpdateHistory),
    );
}

type Players = With<Player>;

fn round(mut players: Query<(&mut Position, &mut LinearVelocity, &mut Rotation), Players>) {
    for (mut position, mut velocity, mut rotation) in &mut players {
        position.set_if_neq(Place::from(*position).into());
        velocity.set_if_neq(Speed::from(*velocity).into());
        rotation.set_if_neq(Turn::from(*rotation).into());
    }
}

/// Whole numbers of steps, `IN_ONE` of them in a metre or a metre a second.
#[derive(Serialize, Deserialize)]
struct Steps<const IN_ONE: u32>([i32; 3]);

impl<const IN_ONE: u32> From<Vec3> for Steps<IN_ONE> {
    fn from(exact: Vec3) -> Self {
        Self(
            exact
                .to_array()
                .map(|it| (it * IN_ONE as f32).round() as i32),
        )
    }
}

impl<const IN_ONE: u32> From<Steps<IN_ONE>> for Vec3 {
    fn from(steps: Steps<IN_ONE>) -> Self {
        Self::from_array(steps.0.map(|it| it as f32 / IN_ONE as f32))
    }
}

impl From<Position> for Place {
    fn from(position: Position) -> Self {
        position.0.into()
    }
}

impl From<Place> for Position {
    fn from(steps: Place) -> Self {
        Self(steps.into())
    }
}

impl From<LinearVelocity> for Speed {
    fn from(velocity: LinearVelocity) -> Self {
        velocity.0.into()
    }
}

impl From<Speed> for LinearVelocity {
    fn from(steps: Speed) -> Self {
        Self(steps.into())
    }
}

/// As fine as where people look.
#[derive(Serialize, Deserialize)]
struct Turn([u8; 6]);

impl From<Rotation> for Turn {
    fn from(rotation: Rotation) -> Self {
        let packed = controls::pack(rotation.0).to_le_bytes();
        Self(std::array::from_fn(|i| packed[i]))
    }
}

impl From<Turn> for Rotation {
    fn from(turn: Turn) -> Self {
        let mut packed = [0; 8];
        packed[..6].copy_from_slice(&turn.0);
        Self(controls::unpack_look(u64::from_le_bytes(packed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controls::scrambled,
        map::AsteroidSpec,
        player::{Grounded, RADIUS},
        simulation_tests::{Game, TICK_RATE, test_map},
    };

    fn sent<C: Clone, P>(exact: &C) -> (C, usize)
    where
        P: From<C> + Into<C> + Serialize + for<'a> Deserialize<'a>,
    {
        let mut buffer = [0; 64];
        let bytes = postcard::to_slice(&P::from(exact.clone()), &mut buffer).unwrap();
        let back: P = postcard::from_bytes(bytes).unwrap();
        (back.into(), bytes.len())
    }

    #[test]
    fn what_arrives_is_almost_the_same_in_fewer_bytes() {
        let mut state = 0x6a09_e667_f3bc_c908;
        let mut number = |most: f32| (scrambled(&mut state) as i32 as f32 / i32::MAX as f32) * most;
        for _ in 0..100_000 {
            let place = Position(Vec3::from_array([(); 3].map(|()| number(500.0))));
            let (seen, bytes) = sent::<_, Place>(&place);
            assert!((seen.0 - place.0).abs().max_element() < 0.0003, "{place:?}");
            assert!(bytes <= 9, "{bytes} for {place:?}");

            let speed = LinearVelocity(Vec3::from_array([(); 3].map(|()| number(100.0))));
            let (seen, bytes) = sent::<_, Speed>(&speed);
            assert!((seen.0 - speed.0).abs().max_element() < 0.0003, "{speed:?}");
            assert!(bytes <= 9, "{bytes} for {speed:?}");

            let turn = Vec4::from_array([(); 4].map(|()| number(1.0)));
            let turn = Rotation(Quat::from_vec4(turn.normalize_or(Vec4::W)));
            let (seen, bytes) = sent::<_, Turn>(&turn);
            // Turned around in every part, it's the same.
            let same = if seen.0.dot(turn.0) < 0.0 { -1.0 } else { 1.0 };
            let off = (seen.0 * same - turn.0).length();
            assert!(off < 0.0002, "{off} for {turn:?}");
            assert_eq!(bytes, 6);

            // Once rounded, they stay as they are.
            assert_eq!(
                sent::<_, Place>(&sent::<_, Place>(&place).0).0,
                sent::<_, Place>(&place).0
            );
            assert_eq!(sent::<_, Turn>(&seen).0, seen);
        }
    }

    #[test]
    fn far_away_and_standing_still_arrive_too() {
        for place in [Vec3::ZERO, Vec3::new(-100_000.0, 1000.0, 3.0)] {
            let (seen, _) = sent::<_, Place>(&Position(place));
            assert_eq!(seen.0, place);
        }
        let (seen, _) = sent::<_, Turn>(&Rotation(Quat::IDENTITY));
        assert_eq!(seen.0, Quat::IDENTITY);
    }

    /// Three seconds of flying without touching anything. Rounded, they end up in the same place.
    #[test]
    fn rounded_flights_go_where_exact_ones_do() {
        let map = test_map();
        let mut state = 0x6a09_e667_f3bc_c908;
        let mut number = |most: f32| (scrambled(&mut state) as i32 as f32 / i32::MAX as f32) * most;
        let mut any = |most: f32| Vec3::from_array([(); 3].map(|()| number(most)));
        let mut flights = 0;
        while flights < 20 {
            let (start, velocity) = (any(170.0), any(40.0));
            let free = |it: &AsteroidSpec| it.position.distance(start) > it.radius + 25.0;
            if !map.asteroids.iter().all(free) {
                continue;
            }
            let [exact, rounded] = [false, true].map(|round| {
                let mut game = Game::on_map(map.clone(), start, velocity);
                if round {
                    rounding(&mut game.app);
                }
                game.run(3.0);
                game.position()
            });
            let off = exact.distance(rounded);
            assert!(off < 0.03, "{off} m from {start} with {velocity}");
            flights += 1;
        }
    }

    #[test]
    fn standing_still_stays_still() {
        // Tilted, so that the pull is along none of the axes.
        let up = Vec3::new(-1.0, -2.0, 0.7).normalize();
        let ground = test_map().asteroids[0].radius;
        let mut game = Game::on_map(test_map(), up * (ground + RADIUS), Vec3::ZERO);
        rounding(&mut game.app);
        game.run(2.0);
        let start = game.position();
        for _ in 0..320 {
            game.run(1.001 / TICK_RATE);
            assert!(game.get::<Grounded>().0);
        }
        let moved = game.position().distance(start);
        assert!(moved < 0.01, "{moved} m");
    }
}
