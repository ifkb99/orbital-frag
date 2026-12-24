//! Which rooms there are, who gets into which, and when one opens or closes. Only the
//! decisions: `doorman.rs` starts and stops the programs. The time always comes from outside,
//! so that tests don't have to wait.

use std::{
    cmp::Reverse,
    time::{Duration, Instant},
};

use orbifrag_core::{config::RoomLimits, host::MOST_PLAYERS, maps::Label, tokens::EXPIRES_SECONDS};

/// Asteroids. A room keeps its name when it changes its map. There can't be more rooms than
/// names.
pub const NAMES: [&str; 16] = [
    "Ceres", "Vesta", "Pallas", "Juno", "Hygiea", "Psyche", "Iris", "Hebe", "Flora", "Metis",
    "Astraea", "Egeria", "Eunomia", "Thetis", "Fortuna", "Bellona",
];

/// How long a room has to be empty before it closes.
const EMPTY: Duration = Duration::from_secs(5 * 60);

/// How long a place counts as taken after someone got a ticket for it. Friends who click at the
/// same time then fit into the same room. In a browser, the game still has to download.
const HELD: Duration = Duration::from_secs(60);

/// Until then someone may still come with their ticket, so the room stays.
const TICKETS_LAST: Duration = Duration::from_secs(EXPIRES_SECONDS as u64);

/// A room that ran for this long can start again right away. Otherwise something may be wrong
/// that starting again won't fix.
const RAN_WELL: Duration = Duration::from_secs(60);

/// The longest to wait before trying again.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// A room's place in [`NAMES`]. Its ports follow from it too.
pub type Slot = usize;

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// Has to be started, but not before this.
    Down {
        until: Instant,
    },
    /// Started, and hasn't said anything yet.
    Starting,
    Open,
    /// Told to stop.
    Closing,
}

#[derive(Debug)]
pub struct Room {
    state: State,
    /// Which one is on. After a crash, it starts again with this one.
    pub map: Label,
    pub people: usize,
    pub bots: usize,
    started: Instant,
    /// How often it stopped soon after it was started, without a good run since.
    failures: u32,
    empty_since: Instant,
    /// When tickets were given out that nobody has come with yet.
    tickets: Vec<Instant>,
}

impl Room {
    /// People who are there, and those who should come any moment.
    fn expected(&self, now: Instant) -> usize {
        let held = |given: &&Instant| now.duration_since(**given) < HELD;
        self.people + self.tickets.iter().filter(held).count()
    }

    /// Whether someone can go there now, or once it has started.
    fn takes_people(&self, now: Instant) -> bool {
        match self.state {
            State::Starting | State::Open => true,
            State::Down { until } => until <= now,
            State::Closing => false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.state == State::Open
    }
}

/// Why someone can't get in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The room they asked for, or all of them.
    Full,
    /// There's no such room, or not any more.
    Gone,
    /// Something is wrong, and we're trying to fix it.
    Trouble,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Todo {
    Start(Slot),
    Close(Slot),
}

pub struct Rooms {
    limits: RoomLimits,
    /// As many as there can be at most.
    slots: Vec<Option<Room>>,
    /// Those that people vote for, in their order. Never empty.
    maps: Vec<Label>,
    /// The next room to open starts with this one of them, unless another room plays it.
    next_map: usize,
}

impl Rooms {
    /// At least one room can open, whatever the settings say.
    pub fn new(limits: RoomLimits, maps: Vec<Label>) -> Self {
        let max = limits.max.clamp(1, NAMES.len());
        let min = limits.min.min(max);
        Self {
            limits: RoomLimits { min, max },
            slots: (0..max).map(|_| None).collect(),
            maps,
            next_map: 0,
        }
    }

    /// For rooms that open from now on. The others look at the files by themselves.
    pub fn set_maps(&mut self, maps: Vec<Label>) {
        self.maps = maps;
    }

    pub fn limits(&self) -> RoomLimits {
        self.limits
    }

    pub fn get(&self, slot: Slot) -> Option<&Room> {
        self.slots.get(slot)?.as_ref()
    }

    /// Those that people can see and go to.
    pub fn listed(&self, now: Instant) -> impl Iterator<Item = (Slot, &Room)> {
        self.all().filter(move |(_, room)| room.takes_people(now))
    }

    fn all(&self) -> impl Iterator<Item = (Slot, &Room)> {
        (self.slots.iter().enumerate()).filter_map(|(slot, room)| Some((slot, room.as_ref()?)))
    }

    /// Finds a room for someone, the one they asked for or any, and keeps a place there.
    pub fn pick(&mut self, wanted: Option<&str>, now: Instant) -> Result<Slot, Refusal> {
        let slot = match wanted {
            Some(name) => self.find(name, now)?,
            None => self.any(now)?,
        };
        let room = self.slots[slot].as_mut().expect("just found");
        room.tickets.push(now);
        Ok(slot)
    }

    /// A place that's only held doesn't keep out who has the link. Otherwise, asking for tickets
    /// without using them would lock everyone out.
    fn find(&self, name: &str, now: Instant) -> Result<Slot, Refusal> {
        let (slot, room) = self
            .all()
            .find(|(slot, _)| NAMES[*slot].eq_ignore_ascii_case(name))
            .ok_or(Refusal::Gone)?;
        match room.state {
            State::Closing => Err(Refusal::Gone),
            _ if !room.takes_people(now) => Err(Refusal::Trouble),
            _ if room.people >= MOST_PLAYERS => Err(Refusal::Full),
            _ => Ok(slot),
        }
    }

    /// Where the most people are, so that they meet. Another room opens when there's no place.
    fn any(&mut self, now: Instant) -> Result<Slot, Refusal> {
        let best = self
            .listed(now)
            .filter(|(_, room)| room.expected(now) < MOST_PLAYERS)
            .max_by_key(|(slot, room)| (room.expected(now), Reverse(*slot)));
        if let Some((slot, _)) = best {
            return Ok(slot);
        }
        if let Some(slot) = self.open_another(now) {
            return Ok(slot);
        }
        // Not everyone with a ticket comes.
        let least = self
            .listed(now)
            .filter(|(_, room)| room.people < MOST_PLAYERS)
            .min_by_key(|(_, room)| room.expected(now));
        match least {
            Some((slot, _)) => Ok(slot),
            None if self.listed(now).next().is_some() => Err(Refusal::Full),
            None => Err(Refusal::Trouble),
        }
    }

    fn open_another(&mut self, now: Instant) -> Option<Slot> {
        let slot = self.slots.iter().position(Option::is_none)?;
        let mut in_turn = (0..self.maps.len()).map(|it| (self.next_map + it) % self.maps.len());
        let is_free = |map: &usize| self.all().all(|(_, room)| room.map != self.maps[*map]);
        // There may be fewer maps than a moment ago.
        let map = in_turn
            .find(is_free)
            .unwrap_or(self.next_map % self.maps.len());
        self.next_map = map + 1;
        self.slots[slot] = Some(Room {
            state: State::Down { until: now },
            map: self.maps[map].clone(),
            people: 0,
            bots: 0,
            started: now,
            failures: 0,
            empty_since: now,
            tickets: Vec::new(),
        });
        Some(slot)
    }

    /// How many there are, without those that are on their way out.
    fn standing(&self) -> usize {
        (self.all())
            .filter(|(_, room)| room.state != State::Closing)
            .count()
    }

    /// What has to happen now. Has to be asked again and again, and after every change.
    pub fn tend(&mut self, now: Instant) -> Vec<Todo> {
        let mut todo = Vec::new();
        while self.standing() < self.limits.min && self.open_another(now).is_some() {}
        // The last ones first, so that the first room is the one that's always there.
        for slot in (0..self.slots.len()).rev() {
            let spare = self.standing() > self.limits.min;
            let Some(room) = &mut self.slots[slot] else {
                continue;
            };
            room.tickets
                .retain(|given| now.duration_since(*given) < TICKETS_LAST);
            let unused = room.people == 0
                && room.tickets.is_empty()
                && now.duration_since(room.empty_since) >= EMPTY;
            if !(spare && unused) {
                continue;
            }
            match room.state {
                State::Closing => {}
                State::Down { .. } => self.slots[slot] = None,
                State::Starting | State::Open => {
                    room.state = State::Closing;
                    todo.push(Todo::Close(slot));
                }
            }
        }
        for (slot, room) in self.slots.iter_mut().enumerate() {
            if let Some(room) = room
                && let State::Down { until } = room.state
                && until <= now
            {
                room.state = State::Starting;
                room.started = now;
                todo.push(Todo::Start(slot));
            }
        }
        todo
    }

    /// What a room says about itself. That it says anything means that people can go there.
    pub fn heard(&mut self, slot: Slot, people: usize, bots: usize, map: Label, now: Instant) {
        let Some(Some(room)) = self.slots.get_mut(slot) else {
            return;
        };
        if room.state == State::Starting {
            room.state = State::Open;
        }
        // Whoever came had one of the tickets. It doesn't matter which.
        let came = people.saturating_sub(room.people).min(room.tickets.len());
        room.tickets.drain(..came);
        if people == 0 && room.people > 0 {
            room.empty_since = now;
        }
        (room.people, room.bots, room.map) = (people, bots, map);
    }

    /// Its program ended. If it wasn't told to, it starts again, after a pause that this
    /// returns.
    pub fn ended(&mut self, slot: Slot, now: Instant) -> Option<Duration> {
        let place = self.slots.get_mut(slot)?;
        let room = place.as_mut()?;
        if room.state == State::Closing {
            *place = None;
            return None;
        }
        if now.duration_since(room.started) >= RAN_WELL {
            room.failures = 0;
        } else {
            room.failures += 1;
        }
        let pause = match room.failures {
            0 => Duration::ZERO,
            more => Duration::from_secs(1 << (more - 1).min(10)).min(LONGEST_PAUSE),
        };
        if room.people > 0 {
            room.empty_since = now;
        }
        (room.people, room.bots) = (0, 0);
        room.state = State::Down { until: now + pause };
        Some(pause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn maps(count: usize) -> Vec<Label> {
        (0..count)
            .map(|it| Label::new(&format!("map_{it}"), None))
            .collect()
    }

    /// Rooms, and a clock that only moves when it's told to.
    struct Trial {
        rooms: Rooms,
        now: Instant,
    }

    impl Trial {
        fn new(min: usize, max: usize) -> Self {
            let mut trial = Self {
                rooms: Rooms::new(RoomLimits { min, max }, maps(5)),
                now: Instant::now(),
            };
            trial.go_on();
            trial
        }

        /// Does what there is to do, as if every room starts and stops at once.
        fn go_on(&mut self) -> Vec<Todo> {
            let todo = self.rooms.tend(self.now);
            for todo in &todo {
                match *todo {
                    Todo::Start(slot) => self.people(slot, 0),
                    Todo::Close(slot) => assert_eq!(self.rooms.ended(slot, self.now), None),
                }
            }
            todo
        }

        fn wait(&mut self, time: Duration) -> Vec<Todo> {
            self.now += time;
            self.go_on()
        }

        fn people(&mut self, slot: Slot, people: usize) {
            let map = self.rooms.get(slot).unwrap().map.clone();
            self.rooms.heard(slot, people, 0, map, self.now);
        }

        fn play(&mut self) -> Result<Slot, Refusal> {
            let slot = self.rooms.pick(None, self.now);
            self.go_on();
            slot
        }

        /// Someone gets a ticket and joins with it.
        fn join(&mut self) -> Result<Slot, Refusal> {
            let slot = self.play()?;
            self.people(slot, self.rooms.get(slot).unwrap().people + 1);
            Ok(slot)
        }

        fn open(&self) -> Vec<Slot> {
            (self.rooms.listed(self.now))
                .map(|(slot, _)| slot)
                .collect()
        }
    }

    #[test]
    fn another_room_opens_only_when_the_others_are_full() {
        let mut trial = Trial::new(1, 3);
        assert_eq!(trial.open(), [0]);
        for room in 0..3 {
            for _ in 0..MOST_PLAYERS {
                assert_eq!(trial.join(), Ok(room));
            }
        }
        assert_eq!(trial.open(), [0, 1, 2]);
        assert_eq!(trial.join(), Err(Refusal::Full));
        assert_eq!(trial.open(), [0, 1, 2], "never more than the most");
        trial.people(1, 7);
        assert_eq!(trial.join(), Ok(1));
        let on = |trial: &Trial, slot| trial.rooms.get(slot).unwrap().map.name.clone();
        let names = [0, 1, 2].map(|slot| on(&trial, slot));
        assert_eq!(names, ["map_0", "map_1", "map_2"], "each on the next map");
    }

    #[test]
    fn rooms_open_on_the_maps_there_are_by_then() {
        let mut trial = Trial::new(2, 4);
        trial.rooms.set_maps(maps(1));
        for people in [8, 8] {
            trial.people(0, people);
            trial.people(1, people);
        }
        assert_eq!(trial.join(), Ok(2));
        assert_eq!(
            trial.rooms.get(2).unwrap().map.name,
            "map_0",
            "the only one"
        );
        assert_eq!(trial.rooms.get(1).unwrap().map.name, "map_1", "still on");
    }

    #[test]
    fn people_go_where_people_are() {
        let mut trial = Trial::new(3, 3);
        assert_eq!(trial.join(), Ok(0), "the first one when nobody is anywhere");
        trial.people(0, 0);
        trial.people(1, 2);
        trial.people(2, 5);
        assert_eq!(trial.join(), Ok(2));
        trial.people(2, 8);
        assert_eq!(trial.join(), Ok(1));
    }

    /// Before either of them has arrived. And with 7 there, only one of them fits.
    #[test]
    fn two_who_ask_at_once_meet() {
        let mut trial = Trial::new(1, 2);
        assert_eq!((trial.play(), trial.play()), (Ok(0), Ok(0)));
        let mut trial = Trial::new(0, 2);
        assert_eq!(trial.open(), [0; 0]);
        assert_eq!((trial.play(), trial.play()), (Ok(0), Ok(0)));
        let mut trial = Trial::new(1, 2);
        trial.people(0, 7);
        assert_eq!((trial.play(), trial.play()), (Ok(0), Ok(1)));
        // The first one never came, so their place is free again.
        trial.wait(HELD);
        trial.people(1, 0);
        assert_eq!(trial.play(), Ok(0));
    }

    #[test]
    fn tickets_that_nobody_uses_lock_nobody_out() {
        let mut trial = Trial::new(1, 2);
        for _ in 0..100 {
            assert!(trial.play().is_ok());
        }
        assert_eq!(trial.rooms.pick(Some("ceres"), trial.now), Ok(0));
        trial.people(0, 8);
        trial.people(1, 8);
        assert_eq!(trial.play(), Err(Refusal::Full));
    }

    #[test]
    fn a_link_leads_to_its_room_or_nowhere() {
        let mut trial = Trial::new(2, 3);
        trial.people(0, 5);
        let mut ask = |name| trial.rooms.pick(Some(name), trial.now);
        assert_eq!(ask("vesta"), Ok(1));
        assert_eq!(ask("Ceres"), Ok(0));
        for gone in ["juno", "bellona", "", "../../etc", "nowhere"] {
            assert_eq!(ask(gone), Err(Refusal::Gone), "{gone}");
        }
        trial.people(1, 8);
        let full = trial.rooms.pick(Some("vesta"), trial.now);
        assert_eq!(full, Err(Refusal::Full), "even if there's place elsewhere");
    }

    #[test]
    fn an_empty_room_closes_after_a_while() {
        let mut trial = Trial::new(1, 3);
        trial.people(0, 8);
        assert_eq!(trial.join(), Ok(1));
        trial.wait(EMPTY * 3);
        assert_eq!(trial.open(), [0, 1], "never with people in it");
        trial.people(1, 0);
        trial.wait(EMPTY - seconds(1));
        assert_eq!(trial.open(), [0, 1]);
        assert_eq!(trial.wait(seconds(1)), [Todo::Close(1)]);
        assert_eq!(trial.open(), [0]);
        // The last one stays, however long nobody comes.
        trial.people(0, 0);
        assert_eq!(trial.wait(EMPTY * 10), []);
        assert_eq!(trial.open(), [0]);
        // Unless none has to be there.
        let mut trial = Trial::new(0, 3);
        assert_eq!(trial.join(), Ok(0));
        trial.people(0, 0);
        trial.wait(EMPTY);
        assert_eq!(trial.open(), [0; 0]);
    }

    #[test]
    fn a_room_waits_for_who_has_a_ticket() {
        let mut trial = Trial::new(0, 2);
        assert_eq!(trial.play(), Ok(0));
        assert_eq!(trial.wait(TICKETS_LAST - seconds(1)), []);
        assert_eq!(trial.wait(seconds(1)), [Todo::Close(0)]);
    }

    /// Its ports are still taken until its program has ended.
    #[test]
    fn a_closing_room_makes_room_once_it_has_gone() {
        let mut trial = Trial::new(0, 1);
        trial.join().unwrap();
        trial.people(0, 0);
        trial.now += EMPTY;
        assert_eq!(trial.rooms.tend(trial.now), [Todo::Close(0)]);
        assert_eq!(trial.rooms.pick(None, trial.now), Err(Refusal::Trouble));
        let link = trial.rooms.pick(Some("ceres"), trial.now);
        assert_eq!(link, Err(Refusal::Gone));
        assert_eq!(trial.rooms.ended(0, trial.now), None);
        assert_eq!(trial.play(), Ok(0));
    }

    #[test]
    fn a_crashed_room_comes_back_on_its_map() {
        let mut trial = Trial::new(1, 2);
        let fifth = maps(5).remove(4);
        trial.rooms.heard(0, 3, 2, fifth.clone(), trial.now);
        trial.now += RAN_WELL;
        assert_eq!(trial.rooms.ended(0, trial.now), Some(Duration::ZERO));
        assert_eq!(trial.go_on(), [Todo::Start(0)]);
        let room = trial.rooms.get(0).unwrap();
        assert_eq!((room.people, room.is_open()), (0, true));
        assert_eq!(room.map, fifth);

        // One that can't start is tried less and less often, and others take its place.
        let mut pauses = Vec::new();
        for _ in 0..9 {
            let pause = trial.rooms.ended(0, trial.now).unwrap();
            assert_eq!(trial.rooms.tend(trial.now), []);
            pauses.push(pause.as_secs());
            trial.now += pause;
            assert_eq!(trial.rooms.tend(trial.now), [Todo::Start(0)]);
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        trial.rooms.ended(0, trial.now);
        let link = trial.rooms.pick(Some("ceres"), trial.now);
        assert_eq!(link, Err(Refusal::Trouble));
        assert_eq!(trial.play(), Ok(1));
    }

    #[test]
    fn strange_limits_still_make_sense() {
        let limits = |min, max| {
            let RoomLimits { min, max } = Rooms::new(RoomLimits { min, max }, maps(1)).limits();
            (min, max)
        };
        assert_eq!(limits(9, 4), (4, 4));
        assert_eq!(limits(0, 0), (0, 1));
        assert_eq!(limits(1, 500), (1, NAMES.len()));
        for (i, name) in NAMES.iter().enumerate() {
            assert!(name.chars().all(|it| it.is_ascii_alphabetic()), "{name}");
            assert!(!NAMES[..i].contains(name), "{name}");
        }
    }
}
