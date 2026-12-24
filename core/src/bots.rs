//! Opponents without a person behind them. They press the same keys as everyone else, so to
//! the rest of the game they are ordinary players.
//!
//! Every machine works out everyone's movement from the keys they press. A bot has no machine
//! of its own to send them, so the host does that.

#[cfg(test)]
mod course;
#[cfg(test)]
mod duels;
pub mod fighter;
pub mod foresight;
pub mod planner;
#[cfg(test)]
mod points;
#[cfg(test)]
mod report;
pub mod senses;
#[cfg(test)]
mod speed;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;

use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};
use lightyear::{
    input::input_message::{ActionStateSequence, InputMessage, InputTarget, PerTargetData},
    prelude::{
        input::{
            InputChannel,
            native::{ActionState, NativeBuffer, NativeStateSequence},
            server::InputSystems,
        },
        server::NetcodeServer,
        *,
    },
};

use self::{
    fighter::{Fighter, Habit, KilledBy, Skill},
    foresight::Terrain,
    planner::Planner,
    senses::Senses,
};
use crate::{
    combat::Referee,
    controls::PlayerInput,
    net,
    simulation::{CurrentTick, STEPS},
};

/// How many seconds ahead bots decide, as a part of their reaction time. Their keys travel in
/// the meantime, so most people know what a bot does before it does it, and never have to
/// correct it. Measured with a ping of 60 ms: it takes 0.17, because clocks of people who
/// joined run about 0.1 ahead of the host's anyway. Has to be longer than [`net::REPEATED`].
pub const AHEAD: f32 = 0.2;

/// How often everyone hears of each key, in case a message gets lost. Less than what people's
/// own machines send ([`net::REPEATED`]), because bots' keys have more time to arrive. Telling
/// about them only every other step would save as much, but then a lost message is made up for too
/// late, and there were twice as many replays.
const TOLD: u32 = 3;

/// Only the host knows who is one.
#[derive(Component, Debug, Default)]
pub struct Bot {
    /// What it presses from now on. Counts [`AHEAD`] seconds later.
    pub keys: PlayerInput,
    /// What it pressed before and doesn't count yet, for each of the next ticks.
    decided: VecDeque<PlayerInput>,
}

/// Everything that makes a player a bot, of the middle level and with no habit. The seed only
/// makes it different from the others.
pub fn mind(seed: u64) -> impl Bundle {
    mind_of(seed, Skill::MIDDLE, Habit::None)
}

pub fn mind_of(seed: u64, skill: Skill, habit: Habit) -> impl Bundle {
    (
        Bot::default(),
        NativeBuffer::<PlayerInput>::default(),
        Planner::new(seed),
        Senses::new(seed),
        Fighter::new(seed),
        skill,
        habit,
        KilledBy::default(),
    )
}

/// Everything that goes on in their heads, up to the keys they want to press.
fn think() -> ScheduleConfigs<ScheduleSystem> {
    (
        fighter::forget_when_dead,
        fighter::remember_killers,
        senses::notice,
        fighter::choose,
        planner::think,
        fighter::shoot,
    )
        .chain()
}

impl Bot {
    /// Takes note of the newest keys and returns them, as they arrive on other machines.
    fn decide(&mut self, tick: CurrentTick) -> PlayerInput {
        let keys = self.keys.rounded();
        self.decided.push_back(keys.clone());
        while self.decided.len() > tick.count(AHEAD) as usize {
            self.decided.pop_front();
        }
        keys
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Terrain>()
        .add_systems(
            FixedPreUpdate,
            (foresight::survey, think(), press_keys)
                .chain()
                .before(InputSystems::UpdateActionState)
                .run_if(resource_exists::<Referee>),
        )
        .add_systems(Update, follow_level.run_if(resource_exists::<Referee>))
        .add_systems(
            Update,
            tell_everyone
                .run_if(resource_exists::<Referee>)
                .run_if(net::step_began),
        );
}

/// When `bot_level` changes, everyone who plays already changes too.
fn follow_level(
    tuning: Res<crate::tuning::Tuning>,
    mut bots: Query<&mut Skill>,
    mut was: Local<Option<f32>>,
) {
    let level = tuning.bot_level.round();
    if was.replace(level).is_some_and(|it| it != level) {
        let skill = Skill::level(level);
        info!("Bots are {} now", skill.name());
        for mut it in &mut bots {
            *it = skill;
        }
    }
}

/// Into the same place where the keys of people who joined end up.
fn press_keys(
    mut bots: Query<(&mut Bot, &mut NativeBuffer<PlayerInput>)>,
    timeline: Res<LocalTimeline>,
    tick: Res<CurrentTick>,
) {
    for (mut bot, mut pressed) in &mut bots {
        let counts_at = timeline.tick() + Tick(tick.count(AHEAD));
        pressed.set(counts_at, ActionState(bot.decide(*tick)));
    }
}

/// The same message that the host passes on when a person's machine sends it.
fn tell_everyone(
    bots: Query<(Entity, &NativeBuffer<PlayerInput>), With<Bot>>,
    server: Single<&Endpoint, With<NetcodeServer>>,
    mut sender: ServerMultiMessageSender<With<client::Connected>>,
    timeline: Res<LocalTimeline>,
    tick: Res<CurrentTick>,
    mut told: Local<Option<u32>>,
) {
    let step = tick.1.step(tick.0);
    // More than one when the host is slow.
    let new = step.saturating_sub(told.replace(step).unwrap_or(step));
    let steps = new.max(1) + TOLD - 1;
    let mut message = InputMessage::<NativeStateSequence<PlayerInput>>::new(
        timeline.tick() + Tick(tick.count(AHEAD)),
    );
    message.rebroadcast = true;
    let repeated = tick.count((steps as f32 / STEPS as f32).min(AHEAD)) as usize;
    message.inputs = (bots.iter())
        .filter_map(|(bot, pressed)| {
            Some(PerTargetData {
                target: InputTarget::Entity(bot),
                states: ActionStateSequence::build_from_input_buffer(
                    pressed,
                    repeated,
                    message.end_tick,
                )?,
            })
        })
        .collect();
    if message.inputs.is_empty() {
        return;
    }
    if let Err(error) = sender.send::<_, InputChannel>(&message, *server, &NetworkTarget::All) {
        error!("Can't tell the others what the bots do: {error}");
    }
}

/// Chance that comes out the same in every run.
#[derive(Debug, Clone)]
pub struct Random(pub u64);

impl Random {
    /// From 0 up to 1.
    pub fn part(&mut self) -> f32 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) >> 40) as f32 / (1 << 24) as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + self.part() * (high - low)
    }

    pub fn chance(&mut self, chance: f32) -> bool {
        self.part() < chance
    }

    /// Any way in space, each as likely as the others.
    pub fn direction(&mut self) -> Vec3 {
        let y = self.between(-1.0, 1.0);
        let around = self.between(0.0, std::f32::consts::TAU);
        let out = (1.0 - y * y).sqrt();
        Vec3::new(out * around.cos(), y, out * around.sin())
    }
}
