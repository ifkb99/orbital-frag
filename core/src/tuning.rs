//! Every number we expect to tweak lives here.

use std::ops::RangeInclusive;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub fn plugin(app: &mut App) {
    app.init_resource::<Tuning>();
}

/// How the game plays. In multiplayer these come from the server.
/// Each one is explained in [`Tuning::settings`].
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    pub gravity: f32,
    pub gravity_falloff: f32,
    pub gravity_minimum: f32,
    pub orbit_drag: f32,
    pub run_speed: f32,
    pub run_acceleration: f32,
    pub friction: f32,
    pub stop_speed: f32,
    pub jump_speed: f32,
    pub air_speed: f32,
    pub air_acceleration: f32,
    pub pak_charges: f32,
    pub pak_refill: f32,
    pub pak_push: f32,
    pub pak_length: f32,
    pub pak_item_first: f32,
    pub pak_item_every: f32,
    pub pak_item_refill: f32,
    pub grapple_range: f32,
    pub grapple_delay: f32,
    pub weapon_switch: f32,
    pub rocket_speed: f32,
    pub rocket_delay: f32,
    pub rocket_damage: f32,
    pub rocket_self_damage: f32,
    pub rocket_blast_radius: f32,
    pub rocket_knockback: f32,
    pub rocket_backblast: f32,
    pub rocket_backblast_reach: f32,
    pub rocket_magazine: f32,
    pub rocket_reload: f32,
    pub shotgun_speed: f32,
    pub shotgun_delay: f32,
    pub shotgun_damage: f32,
    pub shotgun_spread: f32,
    pub shotgun_knockback: f32,
    pub shotgun_recoil: f32,
    pub shotgun_magazine: f32,
    pub shotgun_reload: f32,
    pub revolver_speed: f32,
    pub revolver_delay: f32,
    pub revolver_damage: f32,
    pub revolver_knockback: f32,
    pub revolver_recoil: f32,
    pub revolver_magazine: f32,
    pub revolver_reload: f32,
    pub hammer_damage: f32,
    pub hammer_swing: f32,
    pub hammer_knockback: f32,
    pub hammer_reach: f32,
    pub hammer_delay: f32,
    pub health_recovery: f32,
    pub health_for_kill: f32,
    pub health_pack: f32,
    pub health_pack_delay: f32,
    pub armor_pack: f32,
    pub armor_most: f32,
    pub armor_pack_delay: f32,
    pub lives: f32,
    pub life_points: f32,
    pub streak_points: f32,
    pub bots: f32,
    pub bot_mode: f32,
    pub bot_level: f32,
    pub bot_plans: f32,
    pub match_minutes: f32,
    pub countdown: f32,
    pub results_delay: f32,
    pub respawn_delay: f32,
    pub arena_radius: f32,
    pub cover: f32,
    pub tick_rate: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            gravity: 25.0,
            gravity_falloff: 1.0,
            gravity_minimum: 4.0,
            orbit_drag: 0.75,
            run_speed: 9.0,
            run_acceleration: 10.0,
            friction: 5.0,
            stop_speed: 3.0,
            jump_speed: 8.0,
            air_speed: 0.9,
            air_acceleration: 10.0,
            pak_charges: 1.0,
            pak_refill: 8.0,
            pak_push: 10.0,
            pak_length: 0.2,
            pak_item_first: 5.0,
            pak_item_every: 2.5,
            pak_item_refill: 4.0,
            grapple_range: 25.0,
            grapple_delay: 1.0,
            weapon_switch: 0.5,
            rocket_speed: 75.0,
            rocket_delay: 0.8,
            rocket_damage: 90.0,
            rocket_self_damage: 0.3,
            rocket_blast_radius: 5.0,
            rocket_knockback: 18.0,
            rocket_backblast: 40.0,
            rocket_backblast_reach: 4.0,
            rocket_magazine: 4.0,
            rocket_reload: 1.0,
            shotgun_speed: 180.0,
            shotgun_delay: 0.9,
            shotgun_damage: 8.0,
            shotgun_spread: 5.0,
            shotgun_knockback: 0.8,
            shotgun_recoil: 9.0,
            shotgun_magazine: 2.0,
            shotgun_reload: 1.0,
            revolver_speed: 180.0,
            revolver_delay: 0.5,
            revolver_damage: 20.0,
            revolver_knockback: 1.8,
            revolver_recoil: 2.0,
            revolver_magazine: 6.0,
            revolver_reload: 1.33,
            hammer_damage: 2.5,
            hammer_swing: 10.0,
            hammer_knockback: 1.2,
            hammer_reach: 3.0,
            hammer_delay: 0.8,
            health_recovery: 0.0,
            health_for_kill: 50.0,
            health_pack: 50.0,
            health_pack_delay: 30.0,
            armor_pack: 25.0,
            armor_most: 50.0,
            armor_pack_delay: 30.0,
            lives: 20.0,
            life_points: 50.0,
            streak_points: 25.0,
            bots: 4.0,
            bot_mode: 0.0,
            bot_level: 2.0,
            bot_plans: 2.0,
            match_minutes: 10.0,
            countdown: 5.0,
            results_delay: 12.0,
            respawn_delay: 5.0,
            arena_radius: 300.0,
            cover: 2.0,
            tick_rate: 64.0,
        }
    }
}

/// One adjustable number, described once for both the sliders and the config file.
pub struct Setting<'a> {
    pub section: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    /// What the slider covers. Typing a number or editing the file can go further.
    pub range: RangeInclusive<f32>,
    pub value: &'a mut f32,
}

impl Setting<'_> {
    /// Whether someone could get around the map faster or slower because of it.
    pub fn changes_movement(&self) -> bool {
        let is = |endings: &[&str]| endings.iter().any(|it| self.name.ends_with(it));
        match self.section {
            HAMMER | HEALTH | MATCH | NETWORK => false,
            // It only hurts others.
            _ if self.name.contains("backblast") => false,
            // Their recoil pushes whoever fires, but what they do to others doesn't matter.
            SHOTGUN | REVOLVER => is(&["_recoil", "_delay", "_magazine", "_reload"]),
            _ => true,
        }
    }
}

const MAP: &str = "Map";
const MOVEMENT: &str = "Movement";
const PAK: &str = "Jump pak";
const GRAPPLE: &str = "Grapple";
const WEAPONS: &str = "All weapons";
const ROCKETS: &str = "Rocket launcher";
const SHOTGUN: &str = "Shotgun";
const REVOLVER: &str = "Revolver";
const HAMMER: &str = "Sledgehammer";
const HEALTH: &str = "Health";
const MATCH: &str = "Match";
const NETWORK: &str = "Network";

impl Tuning {
    #[rustfmt::skip]
    pub fn settings(&mut self) -> Vec<Setting<'_>> {
        let setting = |section, name, range, value, help| {
            Setting { section, name, help, range, value }
        };
        vec![
            setting(MAP, "cover", 0.0..=3.0, &mut self.cover,
                "How much there is to hide behind. map.toml says what that is.\n\
                 0  nothing but the asteroids\n\
                 1  open\n\
                 2  in between\n\
                 3  crowded"),
            setting(MOVEMENT, "gravity", 0.0..=60.0, &mut self.gravity,
                "How hard the boots pull at ground level, in m/s2."),
            setting(MOVEMENT, "gravity_falloff", 0.0..=4.0, &mut self.gravity_falloff,
                "How quickly the pull fades with height. Any number from 0 up.\n\
                 0.0  constant: the same pull at every height\n\
                 1.0  gentle: a third of the pull, 60 m above a 30 m asteroid\n\
                 2.0  realistic: a ninth of the pull, 60 m above a 30 m asteroid"),
            setting(MOVEMENT, "gravity_minimum", 0.0..=20.0, &mut self.gravity_minimum,
                "The pull never fades below this, in m/s2, so the boots always bring you back."),
            setting(MOVEMENT, "orbit_drag", 0.0..=3.0, &mut self.orbit_drag,
                "Slows sideways drifting high above an asteroid while the boots are on, so you\n\
                 land instead of circling forever. Only while you're moving away from it, so\n\
                 falling past costs no speed: turn the boots off at the closest point for a\n\
                 slingshot. 0 allows orbits."),
            setting(MOVEMENT, "run_speed", 1.0..=30.0, &mut self.run_speed,
                "Top speed on the ground without bunny hopping, in m/s."),
            setting(MOVEMENT, "run_acceleration", 0.0..=30.0, &mut self.run_acceleration,
                "How quickly you reach run_speed."),
            setting(MOVEMENT, "friction", 0.0..=20.0, &mut self.friction,
                "How quickly you slow down on the ground."),
            setting(MOVEMENT, "stop_speed", 0.0..=10.0, &mut self.stop_speed,
                "Below this speed, in m/s, friction stops you briskly instead of gradually."),
            setting(MOVEMENT, "jump_speed", 0.0..=30.0, &mut self.jump_speed,
                "How fast you leave the ground when jumping, in m/s."),
            setting(MOVEMENT, "air_speed", 0.0..=5.0, &mut self.air_speed,
                "How much speed air strafing can add in the direction you steer, in m/s.\n\
                 Small values are what make bunny hopping a skill."),
            setting(MOVEMENT, "air_acceleration", 0.0..=100.0, &mut self.air_acceleration,
                "How sharply you can steer in the air. Fades along with the pull."),
            setting(PAK, "pak_charges", 0.0..=5.0, &mut self.pak_charges,
                "How many bursts you can have saved up. 0 turns the jump pak off."),
            setting(PAK, "pak_refill", 0.5..=15.0, &mut self.pak_refill,
                "Seconds until one of them is back. They come back one after the other."),
            setting(PAK, "pak_push", 0.0..=40.0, &mut self.pak_push,
                "Speed that one burst gives you, in m/s. For comparison: a jump gives 8, the\n\
                 shotgun 9 and a rocket at your feet about 18."),
            setting(PAK, "pak_length", 0.0..=1.0, &mut self.pak_length,
                "Seconds that a burst takes. 0 is a single kick."),
            setting(PAK, "pak_item_first", 0.0..=15.0, &mut self.pak_item_first,
                "Minutes into a match until the two upgrades for the jump pak appear: one more\n\
                 charge, and a faster refill. map.toml says where. You keep them until you die.\n\
                 In a match without an end, and in practice, they're there from the start."),
            setting(PAK, "pak_item_every", 0.0..=10.0, &mut self.pak_item_every,
                "Minutes between the times that new ones appear after that. One that nobody\n\
                 took just stays. 0 means there are no upgrades at all."),
            setting(PAK, "pak_item_refill", 0.5..=15.0, &mut self.pak_item_refill,
                "Seconds until a burst is back for whoever has the faster refill, in place of\n\
                 pak_refill."),
            setting(GRAPPLE, "grapple_range", 0.0..=150.0, &mut self.grapple_range,
                "How far the grapple reaches, in m. Most gaps between the asteroids are about\n\
                 50 m. 0 turns the grapple off."),
            setting(GRAPPLE, "grapple_delay", 0.0..=10.0, &mut self.grapple_delay,
                "Seconds between letting go and the next hook."),
            setting(WEAPONS, "weapon_switch", 0.0..=3.0, &mut self.weapon_switch,
                "Seconds before you can shoot after switching weapons. The first one in a new life\n\
                 is ready at once."),
            setting(ROCKETS, "rocket_speed", 10.0..=150.0, &mut self.rocket_speed,
                "How fast rockets fly, in m/s."),
            setting(ROCKETS, "rocket_delay", 0.1..=3.0, &mut self.rocket_delay,
                "Seconds between rockets."),
            setting(ROCKETS, "rocket_damage", 0.0..=200.0, &mut self.rocket_damage,
                "Damage from a direct hit. Players have 100 health. Fades to nothing at the\n\
                 edge of the blast."),
            setting(ROCKETS, "rocket_self_damage", 0.0..=1.0, &mut self.rocket_self_damage,
                "How much of that you take from your own rockets. 0.3 is 30%."),
            setting(ROCKETS, "rocket_blast_radius", 1.0..=20.0, &mut self.rocket_blast_radius,
                "How far the blast reaches, in m."),
            setting(ROCKETS, "rocket_knockback", 0.0..=60.0, &mut self.rocket_knockback,
                "Speed a direct hit gives, in m/s. This is also your rocket jump."),
            setting(ROCKETS, "rocket_backblast", 0.0..=200.0, &mut self.rocket_backblast,
                "Damage to whoever stands right behind the launcher when it fires. Fades to nothing\n\
                 with distance. That's also why it doesn't push you back."),
            setting(ROCKETS, "rocket_backblast_reach", 0.0..=15.0, &mut self.rocket_backblast_reach,
                "How far the fire out of the back reaches, in m."),
            setting(ROCKETS, "rocket_magazine", 0.0..=20.0, &mut self.rocket_magazine,
                "How many rockets you can fire before you have to reload. 0 never has to."),
            setting(ROCKETS, "rocket_reload", 0.1..=5.0, &mut self.rocket_reload,
                "Seconds that each rocket takes to load. They go in one at a time, and you can\n\
                 shoot before they're all in."),
            setting(SHOTGUN, "shotgun_speed", 0.0..=400.0, &mut self.shotgun_speed,
                "How fast the pellets fly, in m/s. 0 is instant. Then you aim at someone instead of\n\
                 ahead of them."),
            setting(SHOTGUN, "shotgun_delay", 0.1..=3.0, &mut self.shotgun_delay,
                "Seconds between shots."),
            setting(SHOTGUN, "shotgun_damage", 0.0..=30.0, &mut self.shotgun_damage,
                "Damage from each of the 12 pellets."),
            setting(SHOTGUN, "shotgun_spread", 0.0..=30.0, &mut self.shotgun_spread,
                "Angle from the crosshair to the edge of the pattern, in degrees."),
            setting(SHOTGUN, "shotgun_knockback", 0.0..=5.0, &mut self.shotgun_knockback,
                "Speed each pellet gives whoever it hits, in m/s."),
            setting(SHOTGUN, "shotgun_recoil", 0.0..=30.0, &mut self.shotgun_recoil,
                "Speed that firing pushes you back by, in m/s."),
            setting(SHOTGUN, "shotgun_magazine", 0.0..=20.0, &mut self.shotgun_magazine,
                "How many times you can fire before you have to reload. 0 never has to."),
            setting(SHOTGUN, "shotgun_reload", 0.1..=5.0, &mut self.shotgun_reload,
                "Seconds that reloading takes."),
            setting(REVOLVER, "revolver_speed", 0.0..=400.0, &mut self.revolver_speed,
                "How fast bullets fly, in m/s. The slower, the further ahead of someone you have\n\
                 to aim. 0 is instant."),
            setting(REVOLVER, "revolver_delay", 0.05..=1.0, &mut self.revolver_delay,
                "Seconds between bullets."),
            setting(REVOLVER, "revolver_damage", 0.0..=50.0, &mut self.revolver_damage,
                "Damage from each bullet."),
            setting(REVOLVER, "revolver_knockback", 0.0..=5.0, &mut self.revolver_knockback,
                "Speed each bullet gives whoever it hits, in m/s."),
            setting(REVOLVER, "revolver_recoil", 0.0..=5.0, &mut self.revolver_recoil,
                "Speed that each bullet pushes you back by, in m/s. Holding the trigger adds up."),
            setting(REVOLVER, "revolver_magazine", 0.0..=100.0, &mut self.revolver_magazine,
                "How many bullets you can fire before you have to reload. 0 never has to."),
            setting(REVOLVER, "revolver_reload", 0.1..=5.0, &mut self.revolver_reload,
                "Seconds that reloading takes."),
            setting(HAMMER, "hammer_damage", 0.0..=10.0, &mut self.hammer_damage,
                "Damage for each m/s that it hits with: as fast as you and the other pass each\n\
                 other, plus hammer_swing if you hit them during a swing. With 2.5, 40 m/s kills\n\
                 someone with full health."),
            setting(HAMMER, "hammer_swing", 0.0..=40.0, &mut self.hammer_swing,
                "Speed that a swing adds, in m/s. Held out in front of you after that, it adds none."),
            setting(HAMMER, "hammer_knockback", 0.0..=3.0, &mut self.hammer_knockback,
                "How fast it knocks them away, as a part of the speed it hits with. 1 is all of\n\
                 it. Below that, whoever hits runs into them."),
            setting(HAMMER, "hammer_reach", 1.0..=10.0, &mut self.hammer_reach,
                "How far it reaches from your eyes, in m."),
            setting(HAMMER, "hammer_delay", 0.1..=3.0, &mut self.hammer_delay,
                "Seconds between swings."),
            setting(HEALTH, "health_recovery", 0.0..=20.0, &mut self.health_recovery,
                "How much of your 100 health comes back each second while you're alive.\n\
                 0.0  never\n\
                 1.0  slow: the cost of a rocket jump takes half a minute\n\
                 5.0  fast: full again after 20 seconds"),
            setting(HEALTH, "health_for_kill", 0.0..=100.0, &mut self.health_for_kill,
                "How much health you get back for killing someone. Never more than full."),
            setting(HEALTH, "health_pack", 0.0..=100.0, &mut self.health_pack,
                "How much health you get from a health pack. map.toml says where they are. 0 means\n\
                 there are none."),
            setting(HEALTH, "health_pack_delay", 1.0..=120.0, &mut self.health_pack_delay,
                "Seconds until a health pack is back after someone took it."),
            setting(HEALTH, "armor_pack", 0.0..=100.0, &mut self.armor_pack,
                "How much armor you get from an armor pack. Armor takes damage in place of health,\n\
                 until it's used up or you die. map.toml says where they are. 0 means there are\n\
                 none."),
            setting(HEALTH, "armor_most", 0.0..=200.0, &mut self.armor_most,
                "The most armor you can have."),
            setting(HEALTH, "armor_pack_delay", 1.0..=120.0, &mut self.armor_pack_delay,
                "Seconds until an armor pack is back after someone took it."),
            setting(MATCH, "lives", 0.0..=50.0, &mut self.lives,
                "How often you can die before you're out, from the next match on. Once only one is\n\
                 left, it's over, and the most points win. 0 means no matches, just fighting\n\
                 without an end."),
            setting(MATCH, "life_points", 0.0..=100.0, &mut self.life_points,
                "Points for each life you have left. A kill is 100. The more, the more it pays to\n\
                 be careful. 0 means that only kills count."),
            setting(MATCH, "streak_points", 0.0..=100.0, &mut self.streak_points,
                "What each kill since you last died adds to the next one. With 25, they're worth\n\
                 100, 125, 150 and so on. 0 means that streaks don't count."),
            setting(MATCH, "bots", 0.0..=8.0, &mut self.bots,
                "How many bots play on a server without a window, while anyone is there. They\n\
                 all go when nobody is left. 0 means none. Whoever hosts from the game's menu\n\
                 adds bots there instead."),
            setting(MATCH, "bot_mode", 0.0..=1.0, &mut self.bot_mode,
                "How bots counts:\n\
                 0  seeding: bots until there are that many players, so one leaves for each\n\
                 \x20  person who joins\n\
                 1  active: that many bots, who only leave to make room when the server is full"),
            setting(MATCH, "bot_level", 1.0..=3.0, &mut self.bot_level,
                "How good bots are, from the next one that joins on, and at once for those\n\
                 already playing when it changes:\n\
                 1  easy: slow and unsteady, and keeps fighting when hurt\n\
                 2  middle: shoots rockets at your feet, and backs off when hurt\n\
                 3  hard: quicker and steadier, and hides to reload when hurt"),
            setting(MATCH, "bot_plans", 1.0..=8.0, &mut self.bot_plans,
                "How many bots can plan their next moves in the same tick, at most. Planning is\n\
                 what costs a server most. When many bots start at once, more means that they get\n\
                 going sooner, and fewer that a slow computer keeps up. 1 suits the smallest ones."),
            setting(MATCH, "match_minutes", 0.0..=30.0, &mut self.match_minutes,
                "How long a match lasts at most, from the next one on. Then whoever has the most\n\
                 points wins. 0 means no limit."),
            setting(MATCH, "countdown", 0.0..=30.0, &mut self.countdown,
                "Seconds to warm up once there are two players, before the match starts."),
            setting(MATCH, "results_delay", 0.0..=60.0, &mut self.results_delay,
                "Seconds the results stay up before the next match."),
            setting(MATCH, "respawn_delay", 0.0..=10.0, &mut self.respawn_delay,
                "Seconds between dying and coming back."),
            setting(MATCH, "arena_radius", 150.0..=1000.0, &mut self.arena_radius,
                "Drift further than this from the middle of the arena, in m, and you die."),
            setting(NETWORK, "tick_rate", 64.0..=128.0, &mut self.tick_rate,
                "How often a second the game works out what happens: 64, 96 or 128. It's decided\n\
                 when the server starts or you open a match, for everyone who joins. More means\n\
                 that others see what you do a little sooner, and hits are more exact, but every\n\
                 computer has more to do."),
        ]
    }
}
