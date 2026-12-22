//! The sledgehammer: hits as hard as you're fast.
//!
//! One press swings it, which adds a little speed. For as long as the key stays down after
//! that, it stays out in front of you, and only your own speed counts. Either way it hits
//! once, and the next hit takes a new press.
//!
//! It isn't a thing of its own that moves and bumps into walls, because then every machine
//! would have to rewind and replay one more body for everyone. It's a reach and an angle, and
//! whatever is solid stops it.

use avian3d::prelude::*;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    combat::{Dead, Hit, Hits},
    controls::PlayerInput,
    player::{EYE_OFFSET, Hitbox, Player},
    simulation::CurrentTick,
    tuning::Tuning,
    weapons::{Announced, Gun, Shot, Targets, Weapon},
};

/// Seconds that a swing takes. It can hit from the first moment on.
const SWING: f32 = 0.3;
/// How far beside your aim someone can be, as the cosine: 45 degrees while it swings, and 35
/// when you only hold it out: enough that flying into someone always counts.
const SWINGS_WIDE: f32 = 0.707;
const HOLDS_WIDE: f32 = 0.819;
/// Held out, it does nothing to anyone slower than this, in m/s. Or else leaning it against
/// someone would use up the hit.
pub const LEAST_HELD: f32 = 10.0;

/// What a player's hammer is doing. Follows from their inputs and whom they hit.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hammer {
    swing: Option<Swing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Swing {
    began_at: u32,
    /// It hit someone. Until the next press it's only for show.
    landed: bool,
}

/// Where the hammer is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// On your shoulder.
    Rest,
    /// How much of the swing is done, from 0 to 1.
    Swinging(f32),
    /// Held out in front of you.
    Out,
}

impl Hammer {
    pub fn stage(&self, now: CurrentTick) -> Stage {
        let Some(swing) = self.swing else {
            return Stage::Rest;
        };
        let part = now.0.saturating_sub(swing.began_at) as f32 / now.count(SWING).max(1) as f32;
        match part {
            part if part < 1.0 => Stage::Swinging(part),
            // It bounced off.
            _ if swing.landed => Stage::Rest,
            _ => Stage::Out,
        }
    }

    /// What becomes of it in this tick, before it hits anyone.
    fn after(self, in_hand: bool, fire: bool, ready: bool, now: CurrentTick) -> Self {
        let mut next = self;
        let swinging = matches!(self.stage(now), Stage::Swinging(_));
        if !in_hand || (!fire && !swinging) {
            next.swing = None;
        }
        if in_hand && fire && next.swing.is_none() && ready {
            next.swing = Some(Swing {
                began_at: now.0,
                landed: false,
            });
        }
        next
    }
}

impl Stage {
    /// How far the head is raised above where they look, in radians. For showing it.
    pub fn tilt(self) -> f32 {
        match self {
            Self::Rest => 1.1,
            // Down hard, and back up a little.
            Self::Swinging(part) if part < 0.6 => -0.3,
            Self::Swinging(_) | Self::Out => 0.05,
        }
    }
}

/// How fast the hammer hits someone, in m/s: as fast as you pass each other, whoever of you
/// is moving, and a swing adds to that. Less if you're already on your way apart.
fn impact(passing: Vec3, towards: Vec3, swing: f32) -> f32 {
    let speed = passing.length();
    let apart = (-passing.normalize_or_zero().dot(towards)).max(0.0);
    speed * (1.0 - apart) + swing
}

/// Damage of a hit at this speed.
pub fn damage(speed: f32, tuning: &Tuning) -> f32 {
    speed * tuning.hammer_damage
}

pub fn swing(
    mut players: Query<
        (
            Entity,
            &PlayerInput,
            &Position,
            &Rotation,
            &LinearVelocity,
            &mut Gun,
            &mut Hammer,
        ),
        (With<Player>, Without<Dead>),
    >,
    speeds: Query<&LinearVelocity>,
    targets: Targets,
    mut hits: ResMut<Hits>,
    mut shots: MessageWriter<Shot>,
    mut announced: ResMut<Announced>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    let mut hitboxes: Option<Vec<(Entity, Hitbox)>> = None;
    for (attacker, input, position, rotation, velocity, mut gun, mut hammer) in &mut players {
        let in_hand = input.weapon == Weapon::Hammer && gun.raised(Weapon::Hammer, tick.0) >= 1.0;
        let mut next = hammer.after(in_hand, input.fire, gun.is_ready(tick.0), *tick);
        // All weapons share the wait, so switching is never a way around it.
        let ready_again = tick.after(tuning.hammer_delay).max(tick.0 + 1);
        let eye = position.0 + rotation.0 * Vec3::Y * EYE_OFFSET;
        if next.swing.is_some_and(|it| it.began_at == tick.0) {
            gun.wait_until(ready_again);
            let shot = Shot {
                shooter: attacker,
                weapon: Weapon::Hammer,
                fired_at: tick.0,
                from: eye,
                ends: Vec::new(),
            };
            if announced.is_new_shot(&shot, tick.0) {
                shots.write(shot);
            }
        }
        let swings = match next.stage(*tick) {
            Stage::Rest => None,
            Stage::Swinging(_) => Some(true),
            Stage::Out => Some(false),
        };
        if let (Some(swings), Some(swing)) = (swings, &mut next.swing)
            && !swing.landed
        {
            let aim = input.look * Vec3::NEG_Z;
            let (wide, extra, least) = match swings {
                true => (SWINGS_WIDE, tuning.hammer_swing, 0.0),
                false => (HOLDS_WIDE, 0.0, LEAST_HELD),
            };
            let struck = (hitboxes.get_or_insert_with(|| targets.hitboxes()).iter())
                .filter(|(victim, _)| *victim != attacker)
                .filter_map(|(victim, hitbox)| {
                    let at = hitbox.closest(eye);
                    let (towards, distance) = (at - eye).normalize_and_length();
                    if distance > tuning.hammer_reach || aim.dot(towards) < wide {
                        return None;
                    }
                    let passing = velocity.0 - speeds.get(*victim).map_or(Vec3::ZERO, |it| it.0);
                    let speed = impact(passing, towards, extra);
                    (speed >= least && targets.is_open(eye, at)).then(|| {
                        let push = (passing + aim * extra).normalize_or(aim) * speed;
                        (*victim, distance, speed, push)
                    })
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((victim, _, speed, push)) = struck {
                swing.landed = true;
                // Again from here, or holding it out for long would make the next hit free.
                gun.wait_until(ready_again);
                hits.0.push(Hit {
                    victim,
                    attacker: Some(attacker),
                    weapon: Some(Weapon::Hammer),
                    damage: damage(speed, &tuning),
                    push: push * tuning.hammer_knockback,
                });
            }
        }
        hammer.set_if_neq(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_hits_as_fast_as_you_pass_each_other() {
        let ahead = Vec3::NEG_Z;
        assert_eq!(impact(ahead * 30.0, ahead, 10.0), 40.0);
        // Past them, with the hammer out to the side.
        assert_eq!(impact(ahead * 30.0, Vec3::X, 10.0), 40.0);
        // Flying away backwards, only the swing is left.
        assert_eq!(impact(ahead * 30.0, -ahead, 10.0), 10.0);
        assert_eq!(impact(Vec3::ZERO, ahead, 10.0), 10.0);
    }

    #[test]
    fn a_press_swings_once_and_holding_on_keeps_it_out() {
        let mut now = CurrentTick(1000, default());
        let mut hammer = Hammer::default();
        let mut step = |fire, ready| {
            hammer = hammer.after(true, fire, ready, now);
            let stage = hammer.stage(now);
            now.0 += 1;
            stage
        };
        // A click goes all the way.
        assert_eq!(step(true, true), Stage::Swinging(0.0));
        let swings = (0..100)
            .take_while(|_| step(false, true) != Stage::Rest)
            .count();
        assert!((17..=19).contains(&swings), "{swings} ticks");
        assert_eq!(step(true, false), Stage::Rest, "not ready");
        // Held down, it swings once and stays out.
        assert_eq!(step(true, true), Stage::Swinging(0.0));
        assert!((0..30).any(|_| step(true, true) == Stage::Out));
        assert!((0..200).all(|_| step(true, true) == Stage::Out));
        assert_eq!(step(false, true), Stage::Rest);
    }
}
