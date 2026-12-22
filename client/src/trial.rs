//! The time trial at this machine: what checkpoints look like, the ghost to race against, and
//! the times that are kept. The rules are in [`orbifrag_core::trial`].

use avian3d::prelude::{LinearVelocity, SpatialQuery, SpatialQueryFilter};
use bevy::{
    light::NotShadowCaster,
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    arena::AsteroidField,
    controls::PlayerInput,
    hammer::Hammer,
    player::{EYE_OFFSET, Grounded, Player},
    simulation::CurrentTick,
    trial::{GHOSTS, LONGEST, REACH, Run, Trial},
    tuning::Tuning,
    weapons::{Exploded, Shot, Weapon},
};
use serde::{Deserialize, Serialize};

use crate::{
    astronaut::{Glow, Glows, Paint},
    input::is_captured,
    items::{BEAM, beam},
    keys::{Action, just_pressed},
    play,
    settings::{LocalSettings, storage},
};

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            open.run_if(resource_exists::<Trial>)
                .run_if(not(resource_exists::<Records>)),
            (
                press_keys,
                keep_time,
                choose_rival,
                fly_ghost,
                show_checkpoints,
            )
                .chain()
                .run_if(resource_exists::<Trial>)
                .run_if(resource_exists::<Records>),
            close
                .run_if(resource_exists::<Records>)
                .run_if(not(resource_exists::<Trial>)),
        )
            .chain()
            // Which would otherwise end the trial while these are at it.
            .after(play::switch),
    );
}

/// The usual ones, whatever is in `server.toml`, so that times can be compared. But nobody
/// wants to wait before they try again.
pub fn tuning() -> Tuning {
    Tuning {
        respawn_delay: 1.5,
        ..default()
    }
}

/// Minutes, seconds and hundredths.
pub fn written(ms: u32) -> String {
    let hundredths = ms / 10;
    format!(
        "{}:{:02}.{:02}",
        hundredths / 6000,
        hundredths / 100 % 60,
        hundredths % 100
    )
}

pub const COLOR: LinearRgba = LinearRgba::rgb(1.0, 0.62, 0.05);

// ---- Times ----

/// How many of your own times are kept.
const KEPT: usize = 5;

/// One of the bots that come with the game.
struct Bot {
    name: &'static str,
    run: Run,
}

/// Who was how fast on this course, at this machine.
#[derive(Resource)]
pub struct Records {
    course: u64,
    /// Fastest first.
    bots: Vec<Bot>,
    /// Your own, fastest first.
    times: Vec<u32>,
    /// The fastest of those.
    best: Option<Run>,
    /// The time you just finished with.
    pub latest: Option<u32>,
}

/// As it's kept for the next time, under a name for each course.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// In ms.
    times: Vec<u32>,
    /// [`Run::to_bytes`], in hexadecimal.
    best: String,
}

/// A line of the leaderboard.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub name: String,
    pub time: u32,
    pub yours: bool,
}

impl Records {
    fn load(course: u64) -> Self {
        let kept = storage::read(&name_of(course));
        Self::with(course, kept.as_deref())
    }

    fn with(course: u64, kept: Option<&str>) -> Self {
        const FILES: [&[u8]; GHOSTS.len()] = [
            include_bytes!("../../core/ghosts/1.run"),
            include_bytes!("../../core/ghosts/2.run"),
            include_bytes!("../../core/ghosts/3.run"),
            include_bytes!("../../core/ghosts/4.run"),
            include_bytes!("../../core/ghosts/5.run"),
        ];
        let bots = (GHOSTS.iter().zip(FILES))
            .filter_map(|((name, _), bytes)| {
                let run = Run::from_bytes(bytes)?;
                Some(Bot { name, run })
            })
            .collect();
        let mut records = Self {
            course,
            bots,
            times: Vec::new(),
            best: None,
            latest: None,
        };
        // Anything can be in a file that was edited by hand. Without the run there's nothing
        // to race, but the times still count.
        if let Some(kept) = kept.and_then(|text| toml::from_str::<Kept>(text).ok()) {
            records.times = kept.times;
            records.times.sort();
            records.times.truncate(KEPT);
            records.best = from_hex(&kept.best)
                .and_then(|bytes| Run::from_bytes(&bytes))
                .filter(|run| run.course == course && run.time().is_some());
        }
        records
    }

    /// Whether it's worth keeping.
    fn add(&mut self, run: &Run) -> bool {
        let Some(time) = run.time().filter(|it| *it < (LONGEST * 1000.0) as u32) else {
            return false;
        };
        self.latest = Some(time);
        let place = self.times.partition_point(|it| *it <= time);
        if place >= KEPT {
            return false;
        }
        if place == 0 {
            self.best = Some(run.clone());
        }
        self.times.insert(place, time);
        self.times.truncate(KEPT);
        true
    }

    fn to_text(&self) -> Result<String, String> {
        let best = self.best.as_ref().map(Run::to_bytes).unwrap_or_default();
        let kept = Kept {
            times: self.times.clone(),
            best: best.iter().map(|byte| format!("{byte:02x}")).collect(),
        };
        toml::to_string(&kept).map_err(|error| error.to_string())
    }

    fn save(&self) {
        let written = self.to_text();
        if let Err(error) = written.and_then(|text| storage::write(&name_of(self.course), &text)) {
            warn!("Can't keep your time: {error}");
        }
    }

    /// Fastest first.
    pub fn lines(&self, you: &str) -> Vec<Line> {
        let you = if you.trim().is_empty() { "You" } else { you };
        let bots = self.bots.iter().filter_map(|bot| {
            Some(Line {
                name: bot.name.into(),
                time: bot.run.time()?,
                yours: false,
            })
        });
        let mine = self.times.iter().map(|time| Line {
            name: you.into(),
            time: *time,
            yours: true,
        });
        let mut lines: Vec<Line> = mine.chain(bots).collect();
        lines.sort_by_key(|it| it.time);
        lines
    }

    pub fn best(&self) -> Option<u32> {
        self.times.first().copied()
    }

    /// Whoever is just ahead of your best, or your own best if that's nobody.
    fn rival(&self) -> Option<Rival> {
        let mine = self.best().unwrap_or(u32::MAX);
        let ahead = (self.bots.iter().rev()).find(|it| it.run.time().is_some_and(|it| it < mine));
        match (ahead, &self.best) {
            (Some(bot), _) => Some(Rival {
                name: bot.name.into(),
                run: bot.run.clone(),
            }),
            (None, Some(best)) => Some(Rival {
                name: YOUR_BEST.into(),
                run: best.clone(),
            }),
            (None, None) => None,
        }
    }
}

fn name_of(course: u64) -> String {
    format!("trial-{course:016x}")
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// The name of a [`Rival`] that's you.
pub const YOUR_BEST: &str = "Your best";

/// The run you race against.
#[derive(Resource)]
pub struct Rival {
    pub name: String,
    pub run: Run,
}

fn open(
    mut commands: Commands,
    trial: Res<Trial>,
    glows: Res<Glows>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(Records::load(trial.run.course));
    commands.spawn(ghost());
    let mut light = |strength: f32| {
        materials.add(StandardMaterial {
            base_color: (COLOR * strength).into(),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        })
    };
    let (bright, soft) = (light(1.0), light(0.5));
    // As wide as you can touch it.
    let ring = meshes.add(Torus::new(REACH - 0.22, REACH - 0.02));
    let gem = meshes.add(Sphere::new(0.55).mesh().ico(0).expect("not too fine"));
    let beam = meshes.add(beam());
    for (which, place) in trial.places().iter().enumerate() {
        let checkpoint = (
            Checkpoint(which),
            Transform::from_translation(*place),
            Visibility::Inherited,
        );
        commands.spawn(checkpoint).with_children(|parts| {
            for turn in [Quat::IDENTITY, Quat::from_rotation_x(90_f32.to_radians())] {
                parts.spawn((
                    Mesh3d(ring.clone()),
                    MeshMaterial3d(bright.clone()),
                    Transform::from_rotation(turn),
                    NotShadowCaster,
                ));
            }
            parts.spawn((
                Mesh3d(gem.clone()),
                MeshMaterial3d(bright.clone()),
                NotShadowCaster,
            ));
            parts.spawn((
                Glow { size: 3.0 },
                Mesh3d(glows.spot.clone()),
                MeshMaterial3d(soft.clone()),
                Transform::default(),
                NotShadowCaster,
            ));
        });
        commands.spawn((
            Beam(which),
            Mesh3d(beam.clone()),
            MeshMaterial3d(soft.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
}

fn close(
    mut commands: Commands,
    ours: Query<Entity, Or<(With<Ghost>, With<Checkpoint>, With<Beam>)>>,
) {
    for entity in &ours {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<Records>();
    commands.remove_resource::<Rival>();
}

fn press_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    typing: Option<Res<crate::chat::Typing>>,
    mut trial: ResMut<Trial>,
    mut settings: ResMut<LocalSettings>,
) {
    if !is_captured(&cursor) || typing.is_some_and(|it| it.is_open()) {
        return;
    }
    let pressed = |action| just_pressed(&settings.keys, action, &keys, &mouse);
    let (restart, toggle) = (pressed(Action::Restart), pressed(Action::Ghost));
    if restart {
        trial.restart();
    }
    if toggle {
        settings.ghost = !settings.ghost;
    }
}

/// Once, when you finish.
fn keep_time(trial: Res<Trial>, mut records: ResMut<Records>, mut was_finished: Local<bool>) {
    let finished = std::mem::replace(&mut *was_finished, trial.finished);
    if trial.finished && !finished && records.add(&trial.run) {
        records.save();
    }
}

/// Before each start, so that it stays the same one on the way and at the finish.
fn choose_rival(
    mut commands: Commands,
    trial: Res<Trial>,
    records: Res<Records>,
    rival: Option<Res<Rival>>,
    mut was_ready: Local<bool>,
) {
    let ready = trial.began().is_none();
    if ready
        && (!*was_ready || rival.is_none())
        && let Some(rival) = records.rival()
    {
        commands.insert_resource(rival);
    }
    *was_ready = ready;
}

// ---- The ghost ----

/// Looks like a player, but the game knows nothing about it.
#[derive(Component)]
pub struct Ghost {
    /// Whether it's on its way, and wanted.
    pub flies: bool,
    /// Seconds into the run, when it was last shown.
    seen: f32,
}

fn ghost() -> impl Bundle {
    (
        Name::new("Ghost"),
        Ghost {
            flies: false,
            seen: 0.0,
        },
        Paint::GHOST,
        Transform::default(),
        Visibility::Hidden,
        PlayerInput::default(),
        LinearVelocity::default(),
        Grounded::default(),
        Hammer::default(),
    )
}

/// Only the ghost of a bot, in a time trial that's on. Shows nothing and keeps no times.
#[cfg(test)]
pub fn with_ghost(app: &mut App) {
    let course = app.world().resource::<Trial>().run.course;
    app.insert_resource(Records::with(course, None))
        .add_systems(
            Update,
            (choose_rival, fly_ghost)
                .chain()
                .run_if(resource_exists::<Trial>)
                .after(play::switch),
        );
    app.world_mut().spawn(ghost());
}

fn fly_ghost(
    ghost: Single<(
        Entity,
        &mut Ghost,
        &mut Transform,
        &mut Visibility,
        &mut PlayerInput,
        &mut LinearVelocity,
        &mut Grounded,
    )>,
    camera: Single<&Transform, (With<Camera3d>, Without<Ghost>)>,
    trial: Res<Trial>,
    rival: Option<Res<Rival>>,
    settings: Res<LocalSettings>,
    field: AsteroidField,
    (space, players): (SpatialQuery, Query<Entity, With<Player>>),
    (mut shots, mut explosions): (MessageWriter<Shot>, MessageWriter<Exploded>),
    tick: Res<CurrentTick>,
    fixed: Res<Time<Fixed>>,
) {
    /// In m. Closer than this it would only be in the way.
    const CLOSE: f32 = 2.5;

    let (entity, mut ghost, mut place, mut visibility, mut input, mut velocity, mut grounded) =
        ghost.into_inner();
    // Everything that moves is shown between the last two ticks.
    let seconds = trial.began().map(|began| {
        let ticks = tick.0.saturating_sub(began) as f32 - 1.0 + fixed.overstep_fraction();
        ticks.max(0.0) / tick.1.per_second() as f32
    });
    let now = (rival.as_ref().filter(|_| settings.ghost).zip(seconds))
        .filter(|(rival, seconds)| {
            // It waits for a moment where it finished.
            (rival.run.time()).is_some_and(|it| *seconds < it as f32 / 1000.0 + 2.0)
        })
        .and_then(|(rival, seconds)| rival.run.at(seconds));
    let Some((moment, speed)) = now else {
        ghost.flies = false;
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    ghost.flies = true;
    let up_at = |place| (field.attraction(place)).map_or(Vec3::Y, |it| it.up);
    // Its shots hurt nobody, but you see and hear them: that's how it jumps so high, and turns
    // in mid-air.
    let seconds = seconds.unwrap_or_default();
    let before = std::mem::replace(&mut ghost.seen, seconds);
    if let Some(rival) = &rival
        && (0.0..0.5).contains(&(seconds - before))
    {
        for fired in rival.run.shots(before, seconds) {
            let eye = fired.position + up_at(fired.position) * EYE_OFFSET;
            let way = Dir3::new(fired.look * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z);
            shots.write(Shot {
                shooter: entity,
                weapon: fired.weapon,
                fired_at: tick.0,
                from: eye,
                ends: Vec::new(),
            });
            if fired.weapon != Weapon::RocketLauncher {
                continue;
            }
            let filter = SpatialQueryFilter::from_excluded_entities(players);
            if let Some(hit) = space.cast_ray(eye, way, 60.0, true, &filter) {
                explosions.write(Exploded {
                    shooter: entity,
                    fired_at: tick.0,
                    at: eye + way * hit.distance,
                });
            }
        }
    }
    let up = up_at(moment.position);
    place.translation = moment.position;
    place.rotation = Quat::from_rotation_arc(Vec3::Y, up);
    let near = camera.translation.distance(moment.position) < CLOSE;
    visibility.set_if_neq(if near {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    input.look = moment.look;
    input.boots = moment.boots;
    input.pak = moment.pak;
    input.weapon = moment.weapon;
    velocity.0 = speed;
    grounded.0 = moment.grounded;
}

// ---- Checkpoints ----

#[derive(Component)]
struct Checkpoint(usize);

/// Over one of them, so that you see from anywhere where it is.
#[derive(Component)]
struct Beam(usize);

/// Only the ones you still need.
fn show_checkpoints(
    trial: Res<Trial>,
    mut checkpoints: Query<(&Checkpoint, &mut Transform, &mut Visibility)>,
    mut beams: Query<(&Beam, &mut Transform, &mut Visibility), Without<Checkpoint>>,
    field: AsteroidField,
    time: Res<Time>,
) {
    let shown = |which| {
        if trial.has(which) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        }
    };
    let up = |which: usize| (field.attraction(trial.places()[which])).map_or(Vec3::Y, |it| it.up);
    for (Checkpoint(which), mut place, mut visibility) in &mut checkpoints {
        visibility.set_if_neq(shown(*which));
        let upright = Quat::from_rotation_arc(Vec3::Y, up(*which));
        place.rotation = upright * Quat::from_rotation_y(time.elapsed_secs() * 0.8);
    }
    for (Beam(which), mut place, mut visibility) in &mut beams {
        visibility.set_if_neq(shown(*which));
        let up = up(*which);
        place.translation = trial.places()[*which] + up * BEAM / 2.0;
        place.rotation = Quat::from_rotation_arc(Vec3::Y, up);
    }
}

#[cfg(test)]
mod tests {
    use orbifrag_core::{
        map::Map,
        trial::{Split, course},
    };

    use super::*;

    fn run_of(time: u32) -> Run {
        let mut run = Run::on(7);
        run.splits.push(Split {
            checkpoint: 0,
            at: time,
        });
        run
    }

    #[test]
    fn times_are_easy_to_read() {
        for (ms, text) in [(0, "0:00.00"), (33_549, "0:33.54"), (125_070, "2:05.07")] {
            assert_eq!(written(ms), text);
        }
    }

    #[test]
    fn the_rival_is_whoever_is_just_ahead() {
        let mut records = Records::with(7, None);
        let bots: Vec<(String, u32)> = (records.bots.iter())
            .map(|it| (it.name.to_owned(), it.run.time().unwrap()))
            .collect();
        assert_eq!(bots.len(), GHOSTS.len());
        let rival = |records: &Records| records.rival().unwrap().name;
        assert_eq!(rival(&records), bots[4].0, "the slowest one first");
        records.add(&run_of(bots[4].1 + 5000));
        assert_eq!(rival(&records), bots[4].0);
        records.add(&run_of(bots[2].1 + 1));
        assert_eq!(rival(&records), bots[2].0);
        records.add(&run_of(bots[0].1 - 1));
        assert_eq!(rival(&records), YOUR_BEST);
        assert_eq!(records.lines("Ana")[0].name, "Ana");
        assert_eq!(records.lines(" ")[0].name, "You");
    }

    #[test]
    fn the_best_times_are_kept() {
        let mut records = Records::with(7, None);
        for time in [50_000, 40_000, 70_000, 60_000, 45_000] {
            assert!(records.add(&run_of(time)));
        }
        assert!(!records.add(&run_of(80_000)));
        assert!(records.add(&run_of(55_000)));
        assert!(!records.add(&run_of(3_600_000)));
        let kept = records.to_text().unwrap();
        let again = Records::with(7, Some(&kept));
        assert_eq!(again.times, [40_000, 45_000, 50_000, 55_000, 60_000]);
        assert_eq!(again.best, Some(run_of(40_000)));
        // The run of another course is no use, and neither is nonsense.
        assert_eq!(Records::with(8, Some(&kept)).best, None);
        for nonsense in [
            "",
            "times = 3",
            "times = [1]\nbest = \"xyz\"",
            "best = \"\u{e9}\"",
        ] {
            assert_eq!(Records::with(7, Some(nonsense)).best, None);
        }
    }

    #[test]
    fn the_bots_ran_the_course_that_people_run() {
        let course = course(&Map::default(), &tuning());
        let records = Records::with(course, None);
        assert!(records.bots.iter().all(|it| it.run.course == course));
    }
}
