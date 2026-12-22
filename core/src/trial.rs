//! The time trial: touch every checkpoint of the map, in any order, as fast as you can. The
//! clock starts with the first move. For one player on their own.
//!
//! A run is kept as where someone was, not as the keys they pressed. So a ghost still flies
//! the same way after the rules of moving have changed.
//!
//! The runs that come with the game, in `core/ghosts`, are from bots who really played them.
//! They belong to one [`course`]: after a change to the map or to how players move, a test
//! fails until they have run again.
//! `ORBIFRAG_WRITE_GHOSTS=1 cargo test --profile profile -p orbifrag-core bots_run_the_course -- --ignored --nocapture`

use avian3d::prelude::Position;
use bevy::prelude::*;

use crate::{
    combat::{Dead, Referee},
    controls::{PlayerInput, pack_look, unpack_look},
    items::Items,
    map::Map,
    pak::Pak,
    player::{Grounded, Player, RADIUS, SpawnPoint},
    simulation::{CurrentTick, Simulation},
    tuning::Tuning,
    weapons::{Shot, Weapon},
};

/// How close the middle of someone's body has to be, in m. Further than for an item, because
/// people fly past these.
pub const REACH: f32 = RADIUS + 2.1;

pub const MOST_CHECKPOINTS: usize = 12;

/// How many times a second a run notes where someone is.
const MOMENTS: u32 = 32;

/// Seconds after which it no longer does, and the run doesn't count.
pub const LONGEST: f32 = 600.0;

/// The bots whose runs come with the game, fastest first, and their files in `core/ghosts`.
pub const GHOSTS: [(&str, &str); 5] = [
    ("Rocket Bot", "1.run"),
    ("Brawler Bot", "2.run"),
    ("Grudge Bot", "3.run"),
    ("Marksman Bot", "4.run"),
    ("Careful Bot", "5.run"),
];

pub fn plugin(app: &mut App) {
    app.add_systems(
        FixedUpdate,
        get_ready
            .before(Simulation)
            .run_if(resource_exists::<Trial>)
            .run_if(resource_exists::<Referee>),
    )
    .add_systems(FixedLast, watch.run_if(resource_exists::<Trial>));
}

/// Where someone's run stands. While this exists, there's a time trial.
#[derive(Resource, Debug)]
pub struct Trial {
    places: Vec<Vec3>,
    start: Vec3,
    /// Everything begins again in the next tick.
    starting: bool,
    /// Whether the boots have been on since then. Whoever starts again in the middle of a
    /// flight has them off for another moment, and that isn't a move.
    booted: bool,
    /// The clock was at 0 after this tick.
    began: Option<u32>,
    /// Once they have them all.
    pub finished: bool,
    /// Whether they fired anything that the run doesn't know of yet.
    fired: bool,
    pub run: Run,
}

impl Trial {
    pub fn new(map: &Map, tuning: &Tuning) -> Self {
        Self {
            places: map.checkpoints.iter().map(|it| map.standing(it)).collect(),
            start: map.start(0),
            starting: true,
            booted: false,
            began: None,
            finished: false,
            fired: false,
            run: Run::on(course(map, tuning)),
        }
    }

    pub fn restart(&mut self) {
        self.starting = true;
    }

    pub fn is_starting(&self) -> bool {
        self.starting
    }

    pub fn places(&self) -> &[Vec3] {
        &self.places
    }

    pub fn has(&self, checkpoint: usize) -> bool {
        (self.run.splits.iter()).any(|it| usize::from(it.checkpoint) == checkpoint)
    }

    /// The tick after which the clock was at 0, once it runs.
    pub fn began(&self) -> Option<u32> {
        self.began
    }

    /// What the clock shows after this tick, in ms. It stops at the end.
    pub fn clock(&self, tick: CurrentTick) -> u32 {
        match self.began {
            _ if self.finished => self.run.time().unwrap_or_default(),
            Some(began) => milliseconds(tick.0.saturating_sub(began), tick),
            None => 0,
        }
    }
}

fn milliseconds(ticks: u32, tick: CurrentTick) -> u32 {
    (f64::from(ticks) * 1000.0 / tick.1.per_second()).round() as u32
}

/// Asks for a new start after dying, and makes the start the same every time.
/// [`crate::rules::start_afresh`] takes care of the player right after this.
fn get_ready(
    mut trial: ResMut<Trial>,
    mut players: Query<(&mut SpawnPoint, Option<&Dead>), With<Player>>,
    mut items: Query<&mut Items>,
    tick: Res<CurrentTick>,
) {
    let back = |dead: &Dead| dead.until_tick.is_some_and(|until| tick.0 >= until);
    if players.iter().any(|(_, dead)| dead.is_some_and(back)) {
        trial.restart();
    }
    if !trial.starting {
        return;
    }
    for (mut spawn, _) in &mut players {
        spawn.set_if_neq(SpawnPoint(trial.start));
    }
    for mut items in &mut items {
        items.set_if_neq(Items::default());
    }
}

/// After everything else in a tick.
fn watch(
    mut trial: ResMut<Trial>,
    player: Option<Single<(&Position, &PlayerInput, &Grounded, &Pak, Has<Dead>), With<Player>>>,
    mut shots: MessageReader<Shot>,
    tuning: Res<Tuning>,
    tick: Res<CurrentTick>,
) {
    let fired = (shots.read()).any(|it| it.weapon != Weapon::Hammer);
    let Some(player) = player else {
        return;
    };
    let (position, input, grounded, pak, dead) = *player;
    let trial = &mut *trial;
    trial.fired |= fired;
    let moment = Moment {
        position: position.0,
        look: input.look,
        boots: input.boots,
        grounded: grounded.0,
        pak: pak.pushing(*tick, &tuning).is_some(),
        weapon: input.weapon,
        fired: trial.fired,
    };
    if trial.starting {
        trial.fired = false;
        trial.starting = false;
        trial.booted = false;
        trial.began = None;
        trial.finished = false;
        trial.run = Run::on(trial.run.course);
        return;
    }
    if trial.finished || dead {
        return;
    }
    let began = match trial.began {
        Some(began) => began,
        None => {
            trial.booted |= input.boots;
            if !moves(input) && !(trial.booted && !input.boots) {
                return;
            }
            // The clock is at 0 before the first tick with a move in it.
            let began = tick.0.saturating_sub(1);
            trial.began = Some(began);
            trial.run.moments.push(Moment {
                position: trial.start,
                boots: true,
                grounded: true,
                pak: false,
                fired: false,
                ..moment
            });
            began
        }
    };
    let since = tick.0.saturating_sub(began);
    let every = (tick.1.per_second() as u32 / MOMENTS).max(1);
    if since.is_multiple_of(every) && trial.run.moments.len() < (LONGEST * MOMENTS as f32) as usize
    {
        trial.run.moments.push(moment);
        trial.fired = false;
    }
    for (checkpoint, place) in trial.places.iter().enumerate() {
        if position.distance(*place) < REACH && !trial.has(checkpoint) {
            trial.run.splits.push(Split {
                checkpoint: checkpoint as u8,
                at: milliseconds(since, *tick),
            });
            break;
        }
    }
    trial.finished = !trial.places.is_empty() && trial.run.splits.len() == trial.places.len();
}

/// Looking around and choosing a weapon don't start the clock.
fn moves(input: &PlayerInput) -> bool {
    input.movement != Vec2::ZERO || input.jump || input.pak || input.grapple || input.fire
}

/// When someone got to a checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub checkpoint: u8,
    /// In ms.
    pub at: u32,
}

/// How someone was at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    pub position: Vec3,
    pub look: Quat,
    pub boots: bool,
    pub grounded: bool,
    /// Whether the jump pak pushes.
    pub pak: bool,
    pub weapon: Weapon,
    /// Whether they fired that weapon since the moment before.
    pub fired: bool,
}

/// Everything about one try.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Which [`course`] it's from.
    pub course: u64,
    /// In the order they were reached.
    pub splits: Vec<Split>,
    /// From the start on, [`MOMENTS`] of them a second.
    moments: Vec<Moment>,
}

/// In m, for where someone was. Enough for 655 m each way.
const GRAIN: f32 = 0.02;

/// Bytes of a [`Moment`].
const MOMENT: usize = 13;

impl Run {
    pub fn on(course: u64) -> Self {
        Self {
            course,
            splits: Vec::new(),
            moments: Vec::new(),
        }
    }

    /// Of the last checkpoint, in ms.
    pub fn time(&self) -> Option<u32> {
        self.splits.last().map(|it| it.at)
    }

    /// How it was this many seconds in, and how fast they went. Before the start and after the
    /// end they stand still.
    pub fn at(&self, seconds: f32) -> Option<(Moment, Vec3)> {
        let last = self.moments.len().checked_sub(1)?;
        let along = (seconds * MOMENTS as f32).clamp(0.0, last as f32);
        let which = along as usize;
        let part = along - which as f32;
        let before = self.moments[which];
        let after = self.moments[(which + 1).min(last)];
        let moment = Moment {
            position: before.position.lerp(after.position, part),
            look: before.look.slerp(after.look, part),
            ..before
        };
        Some((moment, (after.position - before.position) * MOMENTS as f32))
    }

    /// Every moment with a shot after the first time and up to the second, in seconds.
    pub fn shots(&self, after: f32, until: f32) -> impl Iterator<Item = &Moment> {
        let count = |seconds: f32| (seconds * MOMENTS as f32).max(0.0) as usize + 1;
        let (from, to) = (count(after), count(until));
        let moments = self.moments.iter().take(to).skip(from);
        moments.filter(|it| it.fired)
    }

    /// For a file. 416 bytes a second.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = self.course.to_le_bytes().to_vec();
        bytes.push(self.splits.len() as u8);
        for split in &self.splits {
            bytes.push(split.checkpoint);
            bytes.extend(split.at.to_le_bytes());
        }
        for moment in &self.moments {
            for part in moment.position.to_array() {
                bytes.extend(((part / GRAIN).round() as i16).to_le_bytes());
            }
            let parts = moment.look.to_array().map(f32::abs);
            let largest = (0..4).fold(0, |best, i| if parts[i] > parts[best] { i } else { best });
            bytes.extend(&pack_look(moment.look, largest).to_le_bytes()[..6]);
            let keys = [moment.boots, moment.grounded, moment.pak];
            let keys = (keys.iter().enumerate()).fold(0, |all, (i, key)| all | u8::from(*key) << i);
            let fired = u8::from(moment.fired) << 5;
            bytes.push(keys | (moment.weapon as u8) << 3 | fired);
        }
        bytes
    }

    /// None if that isn't a run. Anything can be in a file.
    pub fn from_bytes(mut bytes: &[u8]) -> Option<Self> {
        let mut run = Self::on(u64::from_le_bytes(*bytes.split_off(..8)?.first_chunk()?));
        for _ in 0..*bytes.split_off_first()? {
            let split = Split {
                checkpoint: *bytes.split_off_first()?,
                at: u32::from_le_bytes(*bytes.split_off(..4)?.first_chunk()?),
            };
            run.splits.push(split);
        }
        if run.splits.len() > MOST_CHECKPOINTS || !bytes.len().is_multiple_of(MOMENT) {
            return None;
        }
        run.moments = (bytes.as_chunks::<MOMENT>().0.iter())
            .map(|moment| {
                let part = |i: usize| {
                    f32::from(i16::from_le_bytes([moment[2 * i], moment[2 * i + 1]])) * GRAIN
                };
                let mut look = [0; 8];
                look[..6].copy_from_slice(&moment[6..12]);
                let keys = moment[12];
                Moment {
                    position: Vec3::new(part(0), part(1), part(2)),
                    look: unpack_look(u64::from_le_bytes(look)),
                    boots: keys & 1 != 0,
                    grounded: keys & 2 != 0,
                    pak: keys & 4 != 0,
                    weapon: (Weapon::ALL.get(usize::from(keys >> 3 & 3)))
                        .map_or_else(default, |it| *it),
                    fired: keys & 32 != 0,
                }
            })
            .collect();
        Some(run)
    }
}

/// A number for everything that a time depends on: where things are, and how players move. Two
/// times can only be compared if theirs is the same.
pub fn course(map: &Map, tuning: &Tuning) -> u64 {
    let mut everything = format!("{:?} {:?}", map.starts.first(), map.checkpoints);
    for asteroid in &map.asteroids {
        let (position, radius) = (asteroid.position, asteroid.radius);
        everything += &format!("{position:?} {radius:?} {:?}", asteroid.stretch);
    }
    everything += &format!("{:?} {:?}", map.structures, map.floating);
    everything += &format!("{:?} {:?}", map.pak_charge, map.pak_refill);
    for setting in tuning.clone().settings() {
        if setting.changes_movement() {
            everything += &format!("{} {:?}", setting.name, setting.value);
        }
    }
    // FNV-1a, because it has to be the same number forever.
    everything
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Health,
        items::{Item, Spot},
        rules::{Phase, Practice},
        simulation::TickRate,
        simulation_tests::Game,
    };

    fn trial() -> Game {
        let map = Map::default();
        let mut game = Game::on_map(map.clone(), map.start(3), Vec3::ZERO);
        let world = game.app.world_mut();
        world.spawn((Phase::Endless, Practice, Items::default()));
        world.insert_resource(Tuning::default());
        world.insert_resource(Trial::new(&map, &Tuning::default()));
        game.run(0.1);
        game
    }

    fn state(game: &Game) -> &Trial {
        game.app.world().resource::<Trial>()
    }

    /// Puts them there for a moment.
    fn visit(game: &mut Game, checkpoint: usize) {
        let place = state(game).places()[checkpoint];
        game.set(Position(place));
        game.run(0.1);
    }

    #[test]
    fn the_clock_starts_with_the_first_move() {
        let mut game = trial();
        assert!(game.position().distance(Map::default().start(0)) < 0.1);
        game.input(|input| input.look = Quat::from_rotation_y(1.0));
        game.run(1.0);
        assert_eq!(state(&game).began(), None, "only looked around");
        game.input(|input| input.movement = Vec2::Y);
        game.run(1.0);
        let tick = *game.app.world().resource::<CurrentTick>();
        assert_eq!(state(&game).clock(tick), 1000);
    }

    #[test]
    fn checkpoints_count_in_any_order_and_only_once() {
        for order in [[0, 1, 2, 3, 4, 5], [4, 2, 5, 0, 3, 1]] {
            let mut game = trial();
            game.input(|input| input.jump = true);
            game.run(0.1);
            for (i, checkpoint) in order.into_iter().enumerate() {
                assert!(!state(&game).finished);
                visit(&mut game, checkpoint);
                visit(&mut game, checkpoint);
                assert_eq!(state(&game).run.splits.len(), i + 1);
            }
            let trial = state(&game);
            assert!(trial.finished);
            let got = trial.run.splits.iter().map(|it| usize::from(it.checkpoint));
            assert!(got.eq(order));
            // The clock stands still now.
            let tick = *game.app.world().resource::<CurrentTick>();
            let time = trial.clock(tick);
            assert_eq!(Some(time), trial.run.time());
            game.run(1.0);
            let tick = *game.app.world().resource::<CurrentTick>();
            assert_eq!(state(&game).clock(tick), time);
        }
    }

    #[test]
    fn every_try_starts_the_same() {
        let mut game = trial();
        game.input(|input| {
            input.jump = true;
            input.boots = false;
        });
        game.run(1.0);
        visit(&mut game, 2);
        game.set(Health(40.0));
        let world = game.app.world_mut();
        let mut items = world.query::<&mut Items>().single_mut(world).unwrap();
        *items = Items::of(
            Item::Charge,
            vec![Spot {
                from: u32::MAX - 1,
                taken: 1,
            }],
        );
        game.app.world_mut().resource_mut::<Trial>().restart();
        // Still off for a moment, as after a flight.
        game.input(|input| input.jump = false);
        game.run(0.05);
        assert!(game.position().distance(Map::default().start(0)) < 0.1);
        assert_eq!(game.velocity(), Vec3::ZERO);
        assert_eq!(game.get::<Health>().0, 100.0);
        let tick = *game.app.world().resource::<CurrentTick>();
        let world = game.app.world_mut();
        let items = world.query::<&Items>().single(world).unwrap();
        assert!(items.is_there(Item::Charge, 0, tick));
        assert_eq!(state(&game).began(), None);
        assert!(state(&game).run.splits.is_empty());
        game.input(|input| input.boots = true);
        game.run(0.1);
        assert_eq!(state(&game).began(), None);
        // From now on, turning them off is a move.
        game.input(|input| input.boots = false);
        game.run(0.1);
        assert!(state(&game).began().is_some());
    }

    #[test]
    fn dying_starts_again() {
        let mut game = trial();
        game.input(|input| input.movement = Vec2::Y);
        game.run(0.5);
        visit(&mut game, 1);
        game.set(Position(Vec3::new(5000.0, 0.0, 0.0)));
        game.run(0.1);
        assert!(!state(&game).run.splits.is_empty());
        game.input(|input| input.movement = Vec2::ZERO);
        game.run(f64::from(Tuning::default().respawn_delay) + 0.2);
        assert!(state(&game).run.splits.is_empty());
        assert_eq!(state(&game).began(), None);
        assert!(game.position().distance(Map::default().start(0)) < 0.1);
    }

    #[test]
    fn runs_come_back_the_same() {
        let mut game = trial();
        game.input(|input| {
            input.movement = Vec2::Y;
            input.jump = true;
            input.look = Quat::from_rotation_y(0.7);
            input.fire = true;
        });
        game.run(1.0);
        game.input(|input| input.fire = false);
        visit(&mut game, 3);
        let run = &state(&game).run;
        let bytes = run.to_bytes();
        let again = Run::from_bytes(&bytes).unwrap();
        assert_eq!((again.course, &again.splits), (run.course, &run.splits));
        assert_eq!(again.moments.len(), run.moments.len());
        for seconds in [0.0, 0.3, 0.71, 100.0] {
            let ((a, _), (b, _)) = (run.at(seconds).unwrap(), again.at(seconds).unwrap());
            assert!(a.position.distance(b.position) < GRAIN);
            assert!(a.look.angle_between(b.look) < 0.001);
            assert_eq!((a.boots, a.weapon), (b.boots, b.weapon));
        }
        let shots = |run: &Run| run.shots(0.0, 1.0).count();
        assert_eq!((shots(run), shots(&again)), (2, 2));
        // One after the other, none is missed and none comes twice.
        let steps = (0..100).map(|i| i as f32 * 0.017);
        let one_by_one: usize = steps.map(|at| run.shots(at, at + 0.017).count()).sum();
        assert_eq!(one_by_one, 2);
        // Whatever else is in a file.
        for length in 0..bytes.len() {
            let _ = Run::from_bytes(&bytes[..length]);
        }
        assert!(Run::from_bytes(&[0xff; 200]).is_none());
        assert_eq!(Run::on(1).at(0.0), None);
    }

    #[test]
    fn only_what_changes_a_run_makes_another_course() {
        let (map, tuning) = (Map::default(), Tuning::default());
        let usual = course(&map, &tuning);
        let with = |change: fn(&mut Tuning)| {
            let mut tuning = tuning.clone();
            change(&mut tuning);
            course(&map, &tuning)
        };
        assert_eq!(with(|it| it.revolver_damage = 25.0), usual);
        assert_eq!(with(|it| it.bots = 2.0), usual);
        assert_ne!(with(|it| it.jump_speed = 9.0), usual);
        assert_ne!(with(|it| it.rocket_knockback = 20.0), usual);
        assert_ne!(with(|it| it.shotgun_recoil = 5.0), usual);
        let mut moved = map.clone();
        moved.checkpoints[0].at[0] += 1.0;
        assert_ne!(course(&moved, &tuning), usual);
    }

    #[test]
    fn the_clock_is_the_same_at_every_tick_rate() {
        for rate in [64.0, 96.0, 128.0].map(TickRate::closest_to) {
            let ticks = rate.per_second() as u32 * 3;
            assert_eq!(milliseconds(ticks, CurrentTick(0, rate)), 3000);
        }
    }
}
