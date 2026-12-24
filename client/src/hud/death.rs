//! What you see while you wait to come back: who got you and how, how they're doing, and
//! when you're back.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    combat::{Armor, Dead, Health, Hurt},
    player::LocalPlayer,
    rules::{Phase, Score},
    simulation::CurrentTick,
};

use super::seconds_until;
use crate::input::is_captured;

pub fn plugin(app: &mut App) {
    app.init_resource::<LastDeath>()
        .add_systems(Startup, spawn)
        .add_systems(Update, (remember, show).chain());
}

/// Out of lives, the card stays this long, and then you watch the others.
const OUT_SECONDS: f32 = 4.0;

const RED: Color = Color::srgb(1.0, 0.18, 0.39);
const CYAN: Color = Color::srgb(0.13, 0.78, 1.0);
const PALE: Color = Color::srgb(0.8, 0.83, 0.88);

/// How you died the last time.
#[derive(Resource, Default)]
struct LastDeath {
    headline: &'static str,
    cause: String,
    /// What the one who got you has left, if it wasn't you.
    detail: String,
    /// Seconds since the game started.
    at: f32,
}

#[derive(Component)]
struct Card;

#[derive(Component, Clone, Copy)]
enum Line {
    Headline,
    Cause,
    Detail,
    Countdown,
}

fn spawn(mut commands: Commands) {
    let line = |line, size, color| {
        (
            line,
            Text::default(),
            TextFont::from_font_size(size),
            TextColor(color),
            TextShadow::default(),
            TextLayout::justify(Justify::Center),
        )
    };
    commands.spawn((
        Card,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: percent(28),
            padding: UiRect::vertical(px(20)),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(10),
            ..default()
        },
        // A dark band across the screen, over the red tint, so that red text stays clear.
        BackgroundColor(Color::srgba(0.0, 0.0, 0.02, 0.6)),
        GlobalZIndex(1),
        children![
            line(Line::Headline, 60.0, RED),
            line(Line::Cause, 26.0, Color::WHITE),
            line(Line::Detail, 18.0, PALE),
            (
                Node {
                    margin: UiRect::top(px(18)),
                    ..default()
                },
                children![line(Line::Countdown, 30.0, CYAN)],
            ),
        ],
    ));
}

/// What a death says, for the one who died: headline, cause and detail. `name` and
/// `health`, with their armor, are for whoever got you.
fn describe(
    event: &Hurt,
    me: Entity,
    name: impl Fn(Entity) -> String,
    health: impl Fn(Entity) -> Option<(f32, f32)>,
) -> (&'static str, String, String) {
    let detail = |attacker| {
        health(attacker).map_or_else(String::new, |(health, armor)| {
            let health = health.ceil().max(1.0);
            let armor = match armor.ceil() {
                0.0 => String::new(),
                armor => format!(" and {armor} armor"),
            };
            format!("{} has {health} health{armor} left", name(attacker))
        })
    };
    match (event.attacker, event.weapon) {
        (Some(attacker), _) if attacker == me && event.lost => {
            ("LOST IN SPACE", "You drifted off".into(), String::new())
        }
        (Some(attacker), _) if attacker == me => {
            ("DESTROYED", "You blew yourself up".into(), String::new())
        }
        (Some(attacker), _) if event.lost => (
            "LOST IN SPACE",
            format!("{} knocked you into space", name(attacker)),
            detail(attacker),
        ),
        (Some(attacker), Some(weapon)) => (
            "DESTROYED",
            format!(
                "{} got you with the {}",
                name(attacker),
                weapon.name().to_lowercase()
            ),
            detail(attacker),
        ),
        (Some(attacker), None) => (
            "DESTROYED",
            format!("{} got you", name(attacker)),
            detail(attacker),
        ),
        (None, _) => ("LOST IN SPACE", "You drifted too far".into(), String::new()),
    }
}

fn remember(
    mut hurt: MessageReader<Hurt>,
    me: Option<Single<(Entity, Has<Dead>), With<LocalPlayer>>>,
    names: Query<&Name>,
    alive: Query<(&Health, &Armor), Without<Dead>>,
    mut last: ResMut<LastDeath>,
    time: Res<Time<Real>>,
    mut was_dead: Local<bool>,
) {
    let Some((me, dead)) = me.map(|it| *it) else {
        hurt.clear();
        return;
    };
    // Back again. A player who joined can learn that they're dead before they learn how,
    // and shouldn't see how they died the time before.
    if *was_dead && !dead {
        *last = LastDeath::default();
    }
    *was_dead = dead;
    let name = |who| names.get(who).map_or("Someone".into(), Name::to_string);
    let health = |who| alive.get(who).ok().map(|it| (it.0.0, it.1.0));
    for event in hurt.read() {
        if event.killed && event.victim == me {
            let (headline, cause, detail) = describe(event, me, name, health);
            *last = LastDeath {
                headline,
                cause,
                detail,
                at: time.elapsed_secs(),
            };
        }
    }
}

fn show(
    card: Single<&mut Visibility, With<Card>>,
    mut lines: Query<(&Line, &mut Text)>,
    me: Option<Single<(&Dead, &Score), With<LocalPlayer>>>,
    phase: Option<Single<&Phase>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    actions: crate::keys::Actions,
    typing: Option<Res<crate::chat::Typing>>,
    last: Res<LastDeath>,
    now: Res<CurrentTick>,
    time: Res<Time<Real>>,
) {
    let mut card = card.into_inner();
    let playing = !matches!(phase.as_deref(), Some(Phase::Results { .. }));
    let countdown = match me.as_deref() {
        // The menu is in the way, the scores are, or the match is over.
        _ if !is_captured(&cursor)
            || (actions.pressed(crate::keys::Action::Scores)
                && !typing.is_some_and(|it| it.is_open()))
            || !playing =>
        {
            None
        }
        Some((
            Dead {
                until_tick: Some(back),
            },
            score,
        )) => {
            let back = format!("Back in {}", seconds_until(*back, *now));
            let lives = match phase.as_deref() {
                Some(Phase::Playing { .. }) if score.lives == 1 => ", last life".into(),
                Some(Phase::Playing { .. }) => format!(", {} lives left", score.lives),
                _ => String::new(),
            };
            Some(back + &lives)
        }
        Some((Dead { until_tick: None }, _)) if time.elapsed_secs() - last.at < OUT_SECONDS => {
            Some("You're out of lives".into())
        }
        _ => None,
    };
    let Some(countdown) = countdown else {
        card.set_if_neq(Visibility::Hidden);
        return;
    };
    card.set_if_neq(Visibility::Inherited);
    for (line, mut text) in &mut lines {
        let wanted = match line {
            // Until the game hears how.
            Line::Headline if last.headline.is_empty() => "DESTROYED",
            Line::Headline => last.headline,
            Line::Cause => &last.cause,
            Line::Detail => &last.detail,
            Line::Countdown => &countdown,
        };
        if text.0 != wanted {
            text.0 = wanted.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use orbifrag_core::weapons::Weapon;

    use super::*;

    #[test]
    fn the_card_says_who_got_you_and_how() {
        let [me, ana] = [1, 2].map(|it| Entity::from_raw_u32(it).unwrap());
        let name = |who| if who == ana { "Ana" } else { "Me" }.to_string();
        let health = |who| (who == ana).then_some((44.2, 0.0));
        let death = |attacker, weapon, lost| {
            let event = Hurt {
                victim: me,
                attacker,
                weapon,
                damage: 50.0,
                killed: true,
                lost,
                reward: None,
            };
            describe(&event, me, name, health)
        };
        assert_eq!(
            death(Some(ana), Some(Weapon::Shotgun), false),
            (
                "DESTROYED",
                "Ana got you with the shotgun".into(),
                "Ana has 45 health left".into()
            )
        );
        assert_eq!(
            death(Some(me), Some(Weapon::RocketLauncher), false),
            ("DESTROYED", "You blew yourself up".into(), String::new())
        );
        assert_eq!(death(Some(ana), None, true).1, "Ana knocked you into space");
        assert_eq!(death(None, None, true).0, "LOST IN SPACE");
    }
}
