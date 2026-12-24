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

/// Steps in a metre, and in a metre a second. Whole numbers take fewer bytes, the smaller they
/// are: 3 each up to 512 m from the middle of space, and 4 further out.
const STEPS: f32 = 2048.0;

/// Instead of the plain numbers that lightyear's plugin for the physics sends. Which is why it
/// has to be added after that, and more important than its rules.
pub fn plugin(app: &mut App) {
    const PRIORITY: usize = 10;

    app.add_systems(
        FixedPostUpdate,
        round
            .after(PhysicsSystems::Writeback)
            .before(PredictionSystems::UpdateHistory),
    );

    type Players = With<RigidBody>;
    app.replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<Position>::new_as::<Steps>(),
    )
    .replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<LinearVelocity>::new_as::<Steps>(),
    )
    .replicate_with_priority_filtered::<_, Players>(
        PRIORITY,
        RuleFns::<Rotation>::new_as::<Turn>(),
    );
}

fn round(mut players: Query<(&mut Position, &mut LinearVelocity, &mut Rotation), With<Player>>) {
    for (mut position, mut velocity, mut rotation) in &mut players {
        position.set_if_neq(Steps::from(*position).into());
        velocity.set_if_neq(Steps::from(*velocity).into());
        rotation.set_if_neq(Turn::from(*rotation).into());
    }
}

#[derive(Serialize, Deserialize)]
struct Steps([i32; 3]);

impl From<Vec3> for Steps {
    fn from(exact: Vec3) -> Self {
        Self(exact.to_array().map(|it| (it * STEPS).round() as i32))
    }
}

impl From<Steps> for Vec3 {
    fn from(steps: Steps) -> Self {
        Self::from_array(steps.0.map(|it| it as f32 / STEPS))
    }
}

impl From<Position> for Steps {
    fn from(position: Position) -> Self {
        position.0.into()
    }
}

impl From<Steps> for Position {
    fn from(steps: Steps) -> Self {
        Self(steps.into())
    }
}

impl From<LinearVelocity> for Steps {
    fn from(velocity: LinearVelocity) -> Self {
        velocity.0.into()
    }
}

impl From<Steps> for LinearVelocity {
    fn from(steps: Steps) -> Self {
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
    use crate::controls::scrambled;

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
            let (seen, bytes) = sent::<_, Steps>(&place);
            assert!((seen.0 - place.0).abs().max_element() < 0.0003, "{place:?}");
            assert!(bytes <= 9, "{bytes} for {place:?}");

            let speed = LinearVelocity(Vec3::from_array([(); 3].map(|()| number(100.0))));
            let (seen, bytes) = sent::<_, Steps>(&speed);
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
                sent::<_, Steps>(&sent::<_, Steps>(&place).0).0,
                sent::<_, Steps>(&place).0
            );
            assert_eq!(sent::<_, Turn>(&seen).0, seen);
        }
    }

    #[test]
    fn far_away_and_standing_still_arrive_too() {
        for place in [Vec3::ZERO, Vec3::new(-100_000.0, 1000.0, 3.0)] {
            let (seen, _) = sent::<_, Steps>(&Position(place));
            assert_eq!(seen.0, place);
        }
        let (seen, _) = sent::<_, Turn>(&Rotation(Quat::IDENTITY));
        assert_eq!(seen.0, Quat::IDENTITY);
    }
}
