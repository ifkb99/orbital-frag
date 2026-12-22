//! Counts what players do in a match, and puts it in the host's log when it's over. After
//! a playtest, it shows what nobody uses.

use avian3d::prelude::*;
use bevy::{platform::collections::HashMap, prelude::*};

use crate::{
    combat::{Dead, Hurt},
    controls::PlayerInput,
    grapple::Grapple,
    pak::Pak,
    player::Player,
    rules::{self, Phase},
    simulation::{CurrentTick, Simulation},
    weapons::{Shot, Weapon},
};

pub fn plugin(app: &mut App) {
    app.init_resource::<Tallies>()
        .add_systems(FixedUpdate, count.after(Simulation).run_if(rules::decides));
}

/// Of the match that's being played, or of the last one. Players who left are still in it.
#[derive(Resource, Default)]
pub struct Tallies(pub HashMap<Entity, Tally>);

#[derive(Debug, Default, Clone)]
pub struct Tally {
    pub name: String,
    /// Seconds alive.
    pub alive: f32,
    pub boots_off: f32,
    /// In m. Divided by the time, it gives the average speed.
    pub travelled: f32,
    pub top_speed: f32,
    /// Of the jump pak.
    pub bursts: u32,
    /// Of the grapple.
    pub hooks: u32,
    /// Seconds.
    pub on_the_rope: f32,
    pub rockets: Used,
    pub shotgun: Used,
    pub machine_gun: Used,
    pub hammer: Used,
    /// Hit by their own rocket, and lived.
    pub rocket_jumps: u32,
    pub blew_themselves_up: u32,
    pub lost_in_space: u32,
    pub killed: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Used {
    pub shots: u32,
    /// Only to others.
    pub damage: f32,
    pub kills: u32,
}

impl Tally {
    fn used(&mut self, weapon: Weapon) -> &mut Used {
        match weapon {
            Weapon::RocketLauncher => &mut self.rockets,
            Weapon::Shotgun => &mut self.shotgun,
            Weapon::MachineGun => &mut self.machine_gun,
            Weapon::Hammer => &mut self.hammer,
        }
    }
}

impl std::fmt::Display for Tally {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let alive = self.alive.max(f32::EPSILON);
        write!(
            f,
            "{}: alive for {:.0} s, boots off {:.0}% of it. Speed: average {:.0} m/s, top {:.0}. \
             Jump pak: {} bursts. Grapple: {} hooks, on the rope {:.0}% of the time",
            self.name,
            self.alive,
            self.boots_off / alive * 100.0,
            self.travelled / alive,
            self.top_speed,
            self.bursts,
            self.hooks,
            self.on_the_rope / alive * 100.0,
        )?;
        for (name, used) in [
            ("Rockets", self.rockets),
            ("Shotgun", self.shotgun),
            ("Machine gun", self.machine_gun),
            ("Sledgehammer", self.hammer),
        ] {
            let Used {
                shots,
                damage,
                kills,
            } = used;
            write!(
                f,
                ". {name}: {shots} shots, {damage:.0} damage, {kills} kills"
            )?;
        }
        write!(
            f,
            ". Rocket jumps: {}. Deaths: {} by others, {} by their own rocket, {} in space",
            self.rocket_jumps, self.killed, self.blew_themselves_up, self.lost_in_space,
        )
    }
}

fn count(
    phase: Option<Single<&Phase>>,
    players: Query<
        (
            Entity,
            &Name,
            &PlayerInput,
            &LinearVelocity,
            &Pak,
            &Grapple,
            Has<Dead>,
        ),
        With<Player>,
    >,
    mut shots: MessageReader<Shot>,
    mut hurt: MessageReader<Hurt>,
    mut tallies: ResMut<Tallies>,
    mut was_playing: Local<bool>,
    tick: Res<CurrentTick>,
    time: Res<Time>,
) {
    let playing = matches!(phase.as_deref(), Some(Phase::Playing { .. }));
    if playing && !*was_playing {
        // Whatever happened on the way here was still the warm-up.
        shots.clear();
        hurt.clear();
        tallies.0.clear();
    }
    if !playing && !*was_playing {
        return;
    }
    let ended = !playing;
    *was_playing = playing;

    let dt = time.delta_secs();
    for (player, name, input, velocity, pak, grapple, dead) in &players {
        let tally = tallies.0.entry(player).or_default();
        if tally.name.is_empty() {
            tally.name = name.to_string();
        }
        if !dead {
            let speed = velocity.length();
            tally.alive += dt;
            tally.travelled += speed * dt;
            tally.top_speed = tally.top_speed.max(speed);
            tally.bursts += u32::from(pak.burst.is_some_and(|burst| burst.began_at == tick.0));
            if let Some(hook) = grapple.hook {
                tally.on_the_rope += dt;
                tally.hooks += u32::from(hook.since == tick.0);
            }
            if !input.boots {
                tally.boots_off += dt;
            }
        }
    }
    for shot in shots.read() {
        if let Some(tally) = tallies.0.get_mut(&shot.shooter) {
            tally.used(shot.weapon).shots += 1;
        }
    }
    for event in hurt.read() {
        let by_themselves = event.attacker == Some(event.victim);
        if let Some(victim) = tallies.0.get_mut(&event.victim) {
            match (event.killed, event.lost, by_themselves) {
                (true, true, _) => victim.lost_in_space += 1,
                (true, false, true) => victim.blew_themselves_up += 1,
                (true, false, false) => victim.killed += 1,
                (false, _, true) => victim.rocket_jumps += 1,
                (false, _, false) => {}
            }
        }
        if let Some(weapon) = event.weapon
            && !by_themselves
            && let Some(attacker) = event.attacker.and_then(|it| tallies.0.get_mut(&it))
        {
            let used = attacker.used(weapon);
            used.damage += event.damage;
            used.kills += u32::from(event.killed);
        }
    }
    if ended {
        let mut all: Vec<_> = tallies.0.values().collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        for tally in all {
            info!("{tally}");
        }
    }
}
