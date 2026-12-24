//! What players want to do, whether it comes from a keyboard, the network or a test.

use std::f32::consts::FRAC_1_SQRT_2;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::weapons::Weapon;

/// What a player wants to do. Everything here is a state rather than an event, so a
/// lost or repeated network packet does no harm, and quick key presses between
/// simulation ticks aren't missed.
#[derive(Component, Debug, Clone, PartialEq, Serialize, Deserialize, Reflect)]
#[serde(from = "Packed", into = "Packed")]
pub struct PlayerInput {
    /// Where the player is looking, in world space.
    pub look: Quat,
    /// Right and forward, each from -1 to 1, relative to `look`.
    pub movement: Vec2,
    /// Held down: jumps again on every landing.
    pub jump: bool,
    /// Held down, but only the press counts: one burst of the jump pak.
    pub pak: bool,
    /// Held down: hooks on to the asteroid you aim at, until you let go of the key.
    pub grapple: bool,
    /// Whether the mag boots are on.
    pub boots: bool,
    /// Held down: shoots as often as the weapon allows.
    pub fire: bool,
    /// Held down: starts reloading, unless the magazine is full.
    pub reload: bool,
    pub weapon: Weapon,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self {
            look: Quat::IDENTITY,
            movement: Vec2::ZERO,
            jump: false,
            pak: false,
            grapple: false,
            boots: true,
            fire: false,
            reload: false,
            weapon: Weapon::default(),
        }
    }
}

/// What the local player wants right now, updated every frame. Each tick takes a copy as
/// that player's [`PlayerInput`]. They are separate because networking rewinds
/// [`PlayerInput`] to replay old ticks, and that must never move the view.
#[derive(Resource, Debug, Default, Deref, DerefMut)]
pub struct Controls(pub PlayerInput);

impl PlayerInput {
    /// What's left of it after a trip through the network. Whoever sends it has to play by
    /// this too, or they'd aim slightly differently than everyone else thinks.
    pub fn rounded(&self) -> Self {
        Packed::from(self.clone()).into()
    }
}

/// How machines send a [`PlayerInput`]. Everyone gets everyone's several times over, so
/// this is most of what goes through the network. From the lowest bit:
///
/// - three parts of `look`, 15 bits each, and 2 bits for which part is left out
/// - `movement`, 4 bits for each direction
/// - six keys, and 3 bits for the weapon
///
/// As bytes, because a number this large would take ten.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Packed([u8; 8]);

/// The most that the parts of `look` and `movement` can be, as whole numbers.
const LOOK_STEPS: f32 = 16383.0;
pub const MOVEMENT_STEPS: f32 = 7.0;

/// Leaves out one part, which follows from the others because the length is 1. Without the
/// largest, none of them can be more than 1/√2.
pub(crate) fn pack_look(look: Quat, left_out: usize) -> u64 {
    let parts = look.to_array();
    // Turning everything around is the same rotation. So the missing part is never negative.
    let sign = if parts[left_out] < 0.0 { -1.0 } else { 1.0 };
    let others = (0..4).filter(|i| *i != left_out).enumerate();
    others.fold((left_out as u64) << 45, |packed, (place, i)| {
        let steps = (parts[i] * sign / FRAC_1_SQRT_2 * LOOK_STEPS).round();
        let steps = steps.clamp(-LOOK_STEPS, LOOK_STEPS) + LOOK_STEPS;
        packed | (steps as u64) << (15 * place)
    })
}

/// Without the largest part. Something that was rounded before has to stay exactly the same,
/// even if rounding made another part the largest.
pub(crate) fn pack(look: Quat) -> u64 {
    let parts = look.to_array().map(f32::abs);
    let largest = (0..4).fold(0, |best, i| if parts[i] > parts[best] { i } else { best });
    (0..4)
        .map(|left_out| pack_look(look, left_out))
        .find(|packed| unpack_look(*packed) == look)
        .unwrap_or_else(|| pack_look(look, largest))
}

pub(crate) fn unpack_look(packed: u64) -> Quat {
    let left_out = (packed >> 45 & 3) as usize;
    let mut parts = [0.0; 4];
    let mut rest = 1.0;
    for (place, i) in (0..4).filter(|i| *i != left_out).enumerate() {
        let steps = (packed >> (15 * place) & 0x7fff) as f32 - LOOK_STEPS;
        parts[i] = steps / LOOK_STEPS * FRAC_1_SQRT_2;
        rest -= parts[i] * parts[i];
    }
    parts[left_out] = rest.max(0.0).sqrt();
    Quat::from_array(parts).normalize()
}

impl From<PlayerInput> for Packed {
    fn from(input: PlayerInput) -> Self {
        let look = pack(input.look);
        let [right, forward] = input
            .movement
            .to_array()
            .map(|it| ((it.clamp(-1.0, 1.0) * MOVEMENT_STEPS).round() + MOVEMENT_STEPS) as u64);
        let keys = [
            input.jump,
            input.pak,
            input.grapple,
            input.boots,
            input.fire,
            input.reload,
        ];
        let keys = (keys.iter().enumerate()).fold(0, |all, (i, key)| all | u64::from(*key) << i);
        let packed = look | right << 47 | forward << 51 | keys << 55 | (input.weapon as u64) << 61;
        Self(packed.to_le_bytes())
    }
}

/// What these 8 bytes would mean, if anyone sent them. For tests that send nonsense.
#[cfg(test)]
pub(crate) fn unpacked(bytes: [u8; 8]) -> PlayerInput {
    Packed(bytes).into()
}

/// Different every call, the same every run: for tests that try all kinds of numbers.
#[cfg(test)]
pub(crate) fn scrambled(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

impl From<Packed> for PlayerInput {
    /// Whatever anyone sends becomes something a player could do. Packed again, it stays the
    /// same, even when what came was nonsense that our own game never sends: the host passes
    /// on what it understood, and everyone has to simulate the same.
    fn from(packed: Packed) -> Self {
        unpack(Packed::from(unpack(packed)))
    }
}

fn unpack(packed: Packed) -> PlayerInput {
    let packed = u64::from_le_bytes(packed.0);
    let direction = |at: u32| {
        ((packed >> at & 15) as f32 - MOVEMENT_STEPS).min(MOVEMENT_STEPS) / MOVEMENT_STEPS
    };
    let key = |i: u32| packed >> (55 + i) & 1 == 1;
    PlayerInput {
        look: unpack_look(packed),
        movement: Vec2::new(direction(47), direction(51)),
        jump: key(0),
        pak: key(1),
        grapple: key(2),
        boots: key(3),
        fire: key(4),
        reload: key(5),
        weapon: (Weapon::ALL.get((packed >> 61) as usize)).map_or_else(default, |it| *it),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looking in all kinds of directions, also straight along the axes, where parts are
    /// equally large.
    fn looks() -> impl Iterator<Item = Quat> {
        let steps = |n: u32, of: u32| (0..of).map(move |i| i as f32 / of as f32 * n as f32);
        let even = steps(8, 40).flat_map(move |yaw| {
            steps(4, 20).flat_map(move |pitch| steps(4, 16).map(move |roll| [yaw, pitch, roll]))
        });
        let odd = (0..50_000).map(|i| [1.37, 2.71, 0.53].map(|it| i as f32 * it % 8.0));
        (even.chain(odd)).map(|angles| {
            let [yaw, pitch, roll] = angles.map(|it| it * std::f32::consts::FRAC_PI_4);
            Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll)
        })
    }

    #[test]
    fn packing_keeps_the_aim() {
        for look in looks() {
            let input = PlayerInput { look, ..default() };
            let off = (look * Vec3::NEG_Z).distance(input.rounded().look * Vec3::NEG_Z);
            // 2 cm at 100 m.
            assert!(off < 0.0002, "{off} off with {look}");
        }
    }

    /// The sender rounds, packs and sends. If packing changed anything, the others would
    /// see another aim than the sender, and correct it on every tick.
    #[test]
    fn packing_again_changes_nothing() {
        for look in looks() {
            let once = PlayerInput { look, ..default() }.rounded();
            assert_eq!(once.rounded(), once);
        }
    }

    #[test]
    fn packing_keeps_every_key() {
        for i in 0..64 {
            let key = |n: u32| i >> n & 1 == 1;
            for weapon in Weapon::ALL {
                for (x, y) in [(-1.0, 0.0), (0.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                    let input = PlayerInput {
                        look: Quat::IDENTITY,
                        movement: Vec2::new(x, y),
                        jump: key(0),
                        pak: key(1),
                        grapple: key(2),
                        boots: key(3),
                        fire: key(4),
                        reload: key(5),
                        weapon,
                    };
                    assert_eq!(input.rounded(), input);
                }
            }
        }
    }

    #[test]
    fn nonsense_becomes_something_a_player_could_do() {
        for packed in [
            [0; 8],
            [0xff; 8],
            [0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 0, 0xe0],
        ] {
            let input = PlayerInput::from(Packed(packed));
            assert!(input.look.is_normalized() && input.movement.abs().max_element() <= 1.0);
        }
        // And a million more, of every kind.
        let mut state = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..1_000_000 {
            let input = unpacked(scrambled(&mut state).to_le_bytes());
            assert!(
                input.look.is_finite() && input.look.is_normalized(),
                "{input:?}"
            );
            assert!(input.movement.is_finite() && input.movement.abs().max_element() <= 1.0);
            // Passed on, it's the same.
            assert_eq!(input.rounded(), input);
        }
    }
}
