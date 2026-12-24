//! On-screen text and marks.

mod ballot;
mod death;
mod marks;
mod panels;
mod scores;
mod trial;

use std::cmp::Ordering;

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use orbifrag_core::{
    arena::AsteroidField,
    combat::{Dead, Hurt, Reward},
    controls::Controls,
    grapple::{Anchors, Grapple},
    items::{Item, Items},
    net::ConnectionStatus,
    pak::Pak,
    player::{LocalPlayer, Player, RADIUS},
    rules::{self, Phase, Score},
    simulation::CurrentTick,
    trial::Trial,
    tuning::Tuning,
    vote::Ballot,
    weapons::{Gun, Weapon},
};

use crate::{input::is_captured, play::Mode, view::Watched};

pub fn plugin(app: &mut App) {
    app.add_plugins((
        FrameTimeDiagnosticsPlugin::default(),
        death::plugin,
        scores::plugin,
        marks::plugin,
        panels::plugin,
        trial::plugin,
        ballot::plugin,
    ))
    .add_systems(Startup, spawn_hud)
    .add_systems(
        Update,
        (
            update_corner,
            update_connection,
            update_charges,
            announce_upgrades,
            update_rounds,
            update_hook_mark,
            update_clock,
            update_situation,
            react_to_hurt,
            update_kill_feed,
            fade_reactions,
        )
            .chain(),
    );
}

/// The frame rate, and how to get to the menu.
#[derive(Component)]
struct CornerText;

/// The time that's left.
#[derive(Component)]
struct ClockText;

/// What's going on when you aren't simply playing.
#[derive(Component)]
struct SituationText;

#[derive(Component)]
struct ConnectionText;

/// Grows and changes colour for a moment when you hit someone.
#[derive(Component, Default)]
struct Crosshair {
    /// Seconds left to show the hit.
    hit: f32,
    killed: bool,
}

/// A ring around the crosshair when the grapple would catch something.
#[derive(Component)]
struct HookMark;

/// One box for each charge of the jump pak, close to where you look anyway.
#[derive(Component)]
struct Charge(usize);

/// The boxes there are. More charges than that still work.
const CHARGES: usize = 5;

/// What's in the magazine, shown above the crosshair while you reload. One box for each
/// shot if they go in one by one, or a single one for the whole magazine.
#[derive(Component)]
struct Round(usize);

/// The bright part of a [`Round`].
#[derive(Component)]
struct RoundFill(usize);

/// The boxes there are, as many as the settings allow rockets.
const ROUNDS: usize = 20;

/// Tints the whole screen when you get hurt. From 1 down to 0.
#[derive(Component, Default)]
struct HurtTint(f32);

/// Who killed whom lately, everywhere in the match, newest last.
#[derive(Component, Default)]
struct KillFeed(Vec<(String, f32)>);

impl KillFeed {
    const LINES: usize = 5;
    const SECONDS: f32 = 6.0;
}

/// Announces kills and deaths.
#[derive(Component, Default)]
struct Announcement {
    seconds_left: f32,
}

fn spawn_hud(mut commands: Commands) {
    // Chat, and under it the kill feed.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            max_width: percent(40),
            ..default()
        },
        children![
            crate::chat::log(),
            (
                KillFeed::default(),
                Text::default(),
                TextFont::from_font_size(16.0),
                TextLayout::justify(Justify::Right),
            ),
        ],
    ));
    // At the bottom, the question which map comes next, and over it the line you type.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            bottom: px(24),
            left: percent(25),
            width: percent(50),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            ..default()
        },
        children![
            crate::chat::draft(),
            (
                Node {
                    // As high as usual, so that the line stays where it is.
                    min_height: px(80),
                    align_items: AlignItems::End,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                children![ballot::question()],
            ),
        ],
    ));
    commands.spawn((
        CornerText,
        Text::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
    let fill_screen = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        HurtTint::default(),
        BackgroundColor(Color::NONE),
        fill_screen.clone(),
    ));
    commands.spawn((
        fill_screen.clone(),
        children![(
            Crosshair::default(),
            Node::default(),
            BackgroundColor::default(),
        )],
    ));
    commands.spawn((
        fill_screen.clone(),
        children![(
            HookMark,
            Node {
                width: px(26),
                height: px(26),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BorderColor::default(),
        )],
    ));
    let boxes = (0..CHARGES).map(|i| {
        (
            Charge(i),
            Node {
                height: px(5),
                ..default()
            },
            BackgroundColor(Color::NONE),
        )
    });
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: percent(54),
            justify_content: JustifyContent::Center,
            column_gap: px(5),
            ..default()
        })
        .with_children(|row| {
            for charge in boxes {
                row.spawn(charge);
            }
        });
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: percent(53),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|row| {
            for i in 0..ROUNDS {
                row.spawn((
                    Round(i),
                    Node {
                        height: px(8),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    children![(
                        RoundFill(i),
                        Node {
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                    )],
                ));
            }
        });
    let centered = |top| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: percent(top),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn((
        Node {
            top: px(12),
            ..centered(0)
        },
        children![(ClockText, Text::default(), TextFont::from_font_size(28.0))],
    ));
    commands.spawn((
        centered(76),
        children![(
            SituationText,
            Text::default(),
            TextLayout::justify(Justify::Center),
        )],
    ));
    commands.spawn((
        centered(28),
        children![(
            Announcement::default(),
            Text::default(),
            TextLayout::justify(Justify::Center),
        )],
    ));
    commands.spawn((
        centered(18),
        children![(
            ConnectionText,
            Text::default(),
            TextLayout::justify(Justify::Center),
        )],
    ));
}

/// F3 adds which asteroid you're over and how high, for building maps.
fn update_corner(
    mut text: Single<&mut Text, With<CornerText>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    diagnostics: Res<DiagnosticsStore>,
    keys: Res<ButtonInput<KeyCode>>,
    me: Option<Single<&Transform, With<LocalPlayer>>>,
    field: AsteroidField,
    names: Query<&Name>,
    mut details: Local<bool>,
    typing: Res<crate::chat::Typing>,
) {
    if keys.just_pressed(KeyCode::F3) && !typing.is_open() {
        *details = !*details;
    }
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|fps| fps.smoothed())
        .unwrap_or_default();
    let help = if is_captured(&cursor) {
        "\nEsc: menu"
    } else {
        ""
    };
    let over = (me.filter(|_| *details))
        .and_then(|me| field.attraction(me.translation))
        .map_or_else(String::new, |attraction| {
            let name = names
                .get(attraction.asteroid)
                .map_or("Asteroid", Name::as_str);
            let height = (attraction.height - RADIUS).max(0.0);
            format!("\n{name}: {height:.0} m")
        });
    text.set_if_neq(Text(format!("{fps:.0} fps{over}{help}")));
}

fn update_connection(
    mut text: Single<&mut Text, With<ConnectionText>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mode: Res<Mode>,
    status: Res<ConnectionStatus>,
) {
    // The menu shows it too. For the host it says how to join, which would only be in the
    // way of playing.
    let hide = mode.decides() || !is_captured(&cursor);
    let status = if hide { "" } else { &status.0 };
    text.set_if_neq(Text::new(status));
}

/// Whole seconds, where 0 only shows once the time is up.
fn seconds_until(tick: u32, now: CurrentTick) -> u32 {
    now.seconds_until(tick).ceil() as u32
}

fn update_clock(
    mut text: Single<&mut Text, With<ClockText>>,
    phase: Option<Single<&Phase>>,
    now: Res<CurrentTick>,
    trial: Option<Res<Trial>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
) {
    let trial = trial.filter(|_| is_captured(&cursor));
    let clock = match phase.as_deref() {
        Some(phase @ Phase::Playing { .. }) => phase.ends_at().map(|end| {
            let left = seconds_until(end, *now);
            format!("{}:{:02}", left / 60, left % 60)
        }),
        _ => trial.map(|trial| crate::trial::written(trial.clock(*now))),
    };
    text.set_if_neq(Text(clock.unwrap_or_default()));
}

/// Names in the order of the standings, and whether the first has won.
fn standings(players: &[(String, Score, bool)]) -> (Vec<&(String, Score, bool)>, bool) {
    let mut sorted: Vec<_> = players.iter().collect();
    sorted.sort_by(|a, b| {
        rules::rank(&a.1)
            .cmp(&rules::rank(&b.1))
            .then(a.0.cmp(&b.0))
    });
    let won = match sorted[..] {
        [] => false,
        [_] => true,
        [first, second, ..] => rules::rank(&first.1) < rules::rank(&second.1),
    };
    (sorted, won)
}

fn all_players(
    players: &Query<(&Name, &Score, Has<LocalPlayer>), With<Player>>,
) -> Vec<(String, Score, bool)> {
    (players.iter())
        .map(|(name, score, me)| (name.to_string(), *score, me))
        .collect()
}

fn update_situation(
    mut text: Single<&mut Text, With<SituationText>>,
    phase: Option<Single<&Phase>>,
    players: Query<(&Name, &Score, Has<LocalPlayer>), With<Player>>,
    watched: Res<Watched>,
    names: Query<&Name>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    now: Res<CurrentTick>,
    ballot: Option<Single<&Ballot>>,
) {
    let map = ballot.as_ref().map_or("", |it| &*it.title);
    let situation = match phase.as_deref() {
        // The menu is in the way.
        _ if !is_captured(&cursor) => String::new(),
        Some(Phase::Waiting) => "Waiting for another player. Warm up!".into(),
        Some(Phase::Countdown { ends_at }) => {
            let wait = seconds_until(*ends_at, *now);
            format!("{map}\nThe match starts in {wait}")
        }
        Some(Phase::Playing { .. }) => (watched.0)
            .and_then(|watched| names.get(watched).ok())
            .map_or_else(String::new, |name| {
                format!("You're out. Watching {name}\nClick: next player")
            }),
        Some(Phase::Results { ends_at }) => {
            let players = all_players(&players);
            let result = match standings(&players) {
                (sorted, true) if sorted[0].2 => {
                    format!("You won with {} points!", sorted[0].1.points)
                }
                (sorted, true) => {
                    format!("{} won with {} points", sorted[0].0, sorted[0].1.points)
                }
                (_, false) => "A draw".into(),
            };
            let wait = seconds_until(*ends_at, *now);
            format!("{result}\nNext match in {wait}")
        }
        Some(Phase::Endless) | None => String::new(),
    };
    text.set_if_neq(Text(situation));
}

/// Bright ones are ready. The next one grows until it is. Green with the faster refill.
fn update_charges(
    mut boxes: Query<(&Charge, &mut Node, &mut BackgroundColor)>,
    player: Option<Single<&Pak, (With<LocalPlayer>, Without<Dead>)>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    watched: Res<Watched>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    const WIDTH: f32 = 22.0;

    // The menu would be behind them.
    let pak = player.filter(|_| watched.0.is_none() && is_captured(&cursor));
    for (charge, mut node, mut color) in &mut boxes {
        let pak = pak.as_ref();
        let fits = pak.filter(|pak| (charge.0 as f32) < pak.room(&tuning));
        let ready = match pak.is_some_and(|pak| pak.is_fast()) {
            true => Color::from(crate::items::color(Item::Refill)).with_alpha(0.9),
            false => Color::srgba(1.0, 0.75, 0.2, 0.9),
        };
        let filled = fits.map_or(0.0, |pak| {
            (pak.charges(*tick, &tuning) - charge.0 as f32).clamp(0.0, 1.0)
        });
        let (width, shade) = match filled {
            0.0 => (0.0, Color::NONE),
            1.0 => (WIDTH, ready),
            _ => (WIDTH * filled, Color::srgba(1.0, 1.0, 1.0, 0.3)),
        };
        if node.width != px(width) {
            node.width = px(width);
        }
        color.set_if_neq(BackgroundColor(shade));
    }
}

/// How full each box is, from 0 to 1.
fn rounds(gun: &Gun, weapon: Weapon, now: u32, tuning: &Tuning) -> Vec<f32> {
    let Some((left, fit)) = gun.loaded(weapon, tuning) else {
        return Vec::new();
    };
    let progress = gun.reload.map(|reload| reload.progress(now));
    if !weapon.loads_one_by_one() {
        return vec![progress.unwrap_or(left as f32 / fit as f32)];
    }
    (0..fit.min(ROUNDS as u32))
        .map(|i| match i.cmp(&left) {
            Ordering::Less => 1.0,
            Ordering::Equal => progress.unwrap_or(0.0),
            Ordering::Greater => 0.0,
        })
        .collect()
}

/// Bright ones are in. The next one grows until it is.
fn update_rounds(
    mut boxes: Query<(&Round, &mut Node, &mut BackgroundColor), Without<RoundFill>>,
    mut fills: Query<(&RoundFill, &mut Node, &mut BackgroundColor), Without<Round>>,
    player: Option<Single<&Gun, (With<LocalPlayer>, Without<Dead>)>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    watched: Res<Watched>,
    controls: Res<Controls>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    time: Res<Time>,
    mut lingers: Local<Option<(Weapon, f32)>>,
) {
    /// Of all boxes together.
    const WIDTH: f32 = 130.0;
    const GAP: f32 = 5.0;
    /// Seconds that they stay after reloading, to see how it ended.
    const LINGERS: f32 = 0.5;

    let weapon = controls.weapon;
    let gun = player.filter(|_| watched.0.is_none() && is_captured(&cursor));
    let reloading = (gun.as_ref())
        .and_then(|gun| gun.reload)
        .is_some_and(|reload| reload.weapon == weapon);
    *lingers = if reloading {
        Some((weapon, LINGERS))
    } else {
        lingers
            .map(|(of, left)| (of, left - time.delta_secs()))
            .filter(|(of, left)| *of == weapon && *left > 0.0)
    };
    let filled = match gun {
        Some(gun) if lingers.is_some() => rounds(&gun, weapon, tick.0, &tuning),
        _ => Vec::new(),
    };
    let width = WIDTH / filled.len().max(1) as f32 - GAP;
    for (round, mut node, mut color) in &mut boxes {
        let exists = round.0 < filled.len();
        let (width, gap) = if exists {
            (width, GAP / 2.0)
        } else {
            (0.0, 0.0)
        };
        if node.width != px(width) {
            node.width = px(width);
            node.margin = UiRect::horizontal(px(gap));
        }
        let shade = if exists {
            Color::srgba(0.45, 0.47, 0.55, 0.45)
        } else {
            Color::NONE
        };
        color.set_if_neq(BackgroundColor(shade));
    }
    for (round, mut node, mut color) in &mut fills {
        let filled = filled.get(round.0).copied().unwrap_or(0.0);
        if node.width != percent(100.0 * filled) {
            node.width = percent(100.0 * filled);
        }
        let shade = match filled {
            1.0 => Color::srgba(1.0, 1.0, 1.0, 0.95),
            _ => Color::srgba(1.0, 1.0, 1.0, 0.5),
        };
        color.set_if_neq(BackgroundColor(shade));
    }
}

fn update_hook_mark(
    mut mark: Single<&mut BorderColor, With<HookMark>>,
    player: Option<Single<&Grapple, (With<LocalPlayer>, Without<Dead>)>>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    camera: Single<&Transform, With<Camera3d>>,
    anchors: Anchors,
    watched: Res<Watched>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
) {
    let strength = match player {
        Some(grapple) if watched.0.is_none() && is_captured(&cursor) => {
            if let Some(hook) = grapple.hook {
                if hook.length.is_some() { 0.9 } else { 0.6 }
            } else if grapple.is_ready(tick.0)
                && tuning.grapple_range > 0.0
                && (anchors.aimed_at(camera.translation, camera.rotation, &tuning)).is_some()
            {
                0.45
            } else {
                0.0
            }
        }
        _ => 0.0,
    };
    let color = Color::srgba(0.5, 0.9, 1.0, strength);
    mark.set_if_neq(BorderColor::all(color));
}

fn react_to_hurt(
    mut hurt: MessageReader<Hurt>,
    player: Single<Entity, With<LocalPlayer>>,
    names: Query<&Name>,
    mut crosshair: Single<&mut Crosshair>,
    mut tint: Single<&mut HurtTint>,
    announcement: Single<(&mut Announcement, &mut Text)>,
) {
    let (mut announcement, mut text) = announcement.into_inner();
    let name = |who| names.get(who).map_or("someone", Name::as_str);
    for event in hurt.read() {
        let mine = event.attacker == Some(*player);
        let to_me = event.victim == *player;
        if to_me {
            // Stronger for worse hits, so that a rocket jump is only a flicker.
            tint.0 = (event.damage / 50.0).clamp(0.15, 1.0).max(tint.0);
        } else if mine {
            // A kill shouldn't be hidden by a smaller hit in the same moment.
            crosshair.killed = event.killed || (crosshair.killed && crosshair.hit > 0.0);
            crosshair.hit = if event.killed { 0.4 } else { 0.15 };
        }
        let news = match event.attacker {
            _ if !event.killed => continue,
            // The death card says it.
            _ if to_me => continue,
            Some(_) if mine && to_me => "You blew yourself up".to_string(),
            Some(_) if mine && event.lost => {
                format!("You knocked {} into space", name(event.victim))
            }
            Some(_) if mine => format!("You destroyed {}", name(event.victim)),
            Some(attacker) if to_me && event.lost => {
                format!("{} knocked you into space", name(attacker))
            }
            Some(attacker) if to_me => format!("{} destroyed you", name(attacker)),
            None if to_me => "You were lost in space".to_string(),
            _ => continue,
        };
        info!("{news}");
        text.0 = news + &worth(event.reward);
        announcement.seconds_left = 2.0;
    }
}

/// What a kill brought, under who it was.
fn worth(reward: Option<Reward>) -> String {
    match reward {
        None => String::new(),
        Some(Reward { points, streak: 1 }) => format!("\n+{points}"),
        Some(Reward { points, streak }) => format!("\n+{points}, {streak} in a row"),
    }
}

/// What you just picked up, because nothing else says what it does.
fn announce_upgrades(
    pak: Option<Single<&Pak, (With<LocalPlayer>, Without<Dead>)>>,
    announcement: Single<(&mut Announcement, &mut Text)>,
    mut had: Local<(bool, bool)>,
) {
    let has = pak.map_or((false, false), |pak| (pak.has_extra(), pak.is_fast()));
    let line = match (has.0 && !had.0, has.1 && !had.1) {
        (true, _) => Some("Jump pak: two charges, until you die"),
        (_, true) => Some("Jump pak: refills faster, until you die"),
        _ => None,
    };
    *had = has;
    if let Some(line) = line {
        let (mut announcement, mut text) = announcement.into_inner();
        text.0 = line.into();
        announcement.seconds_left = 3.0;
    }
}

/// One line of the [`KillFeed`], if someone died.
fn kill_line(event: &Hurt, name: impl Fn(Entity) -> String) -> Option<String> {
    if !event.killed {
        return None;
    }
    let victim = name(event.victim);
    Some(match (event.attacker, event.weapon) {
        (Some(attacker), _) if attacker == event.victim && event.lost => {
            format!("{victim} drifted off")
        }
        (Some(attacker), _) if attacker == event.victim => format!("{victim} blew themselves up"),
        (Some(attacker), _) if event.lost => {
            format!("{} knocked {victim} into space", name(attacker))
        }
        (Some(attacker), Some(weapon)) => format!(
            "{} got {victim} with the {}",
            name(attacker),
            weapon.name().to_lowercase()
        ),
        (Some(attacker), None) => format!("{} got {victim}", name(attacker)),
        (None, _) => format!("{victim} was lost in space"),
    })
}

/// What everyone should know about the rare items, so that they can go after them.
fn item_lines(
    now: &Items,
    before: &Items,
    last: CurrentTick,
    tick: CurrentTick,
    tuning: &Tuning,
) -> Vec<String> {
    let rare = (Item::ALL.into_iter()).filter(|it| it.is_rare() && it.exists(tuning));
    rare.filter_map(|item| {
        let count = |items: &Items| items.spots(item).iter().map(|it| it.taken).sum::<u32>();
        let name = item.name();
        if now.appeared(item, before, last, tick) {
            Some(format!("The {name} has appeared"))
        } else if count(now) > count(before) {
            Some(format!("Someone took the {name}"))
        } else {
            None
        }
    })
    .collect()
}

fn update_kill_feed(
    mut hurt: MessageReader<Hurt>,
    feed: Single<(&mut KillFeed, &mut Text)>,
    names: Query<&Name>,
    items: Option<Single<&Items>>,
    tick: Res<CurrentTick>,
    tuning: Res<Tuning>,
    mut last_items: Local<Option<(Items, CurrentTick)>>,
    time: Res<Time>,
) {
    let (mut feed, mut text) = feed.into_inner();
    let name = |who| names.get(who).map_or("Someone", Name::as_str).to_string();
    let before = feed.0.len();
    feed.0.retain_mut(|(_, seconds)| {
        *seconds -= time.delta_secs();
        *seconds > 0.0
    });
    let mut changed = feed.0.len() != before;
    let items = items.map(|items| Items::clone(&items));
    let news = match (&items, &*last_items) {
        (Some(now), Some((before, last))) => item_lines(now, before, *last, *tick, &tuning),
        _ => vec![],
    };
    *last_items = items.map(|items| (items, *tick));
    let deaths = hurt.read().filter_map(|event| kill_line(event, name));
    for line in deaths.chain(news) {
        feed.0.push((line, KillFeed::SECONDS));
        changed = true;
    }
    let extra = feed.0.len().saturating_sub(KillFeed::LINES);
    feed.0.drain(..extra);
    if changed {
        let lines: Vec<&str> = feed.0.iter().map(|(line, _)| line.as_str()).collect();
        text.0 = lines.join("\n");
    }
}

fn fade_reactions(
    crosshair: Single<(&mut Crosshair, &mut Node, &mut BackgroundColor), Without<HurtTint>>,
    tint: Single<(&mut HurtTint, &mut BackgroundColor), Without<Crosshair>>,
    announcement: Single<(&mut Announcement, &mut Text)>,
    dead: Query<&Dead, With<LocalPlayer>>,
    watched: Res<Watched>,
    player: Query<(), With<LocalPlayer>>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();

    let (mut crosshair, mut node, mut color) = crosshair.into_inner();
    crosshair.hit = (crosshair.hit - dt).max(0.0);
    let (size, shade) = match (crosshair.hit > 0.0, crosshair.killed) {
        (false, _) => (4.0, Color::WHITE.with_alpha(0.8)),
        // A kill also gets an X around it.
        (true, false) => (10.0, Color::srgb(1.0, 0.75, 0.2)),
        (true, true) => (10.0, Color::srgb(1.0, 0.2, 0.15)),
    };
    (node.width, node.height) = (px(size), px(size));
    let aiming = watched.0.is_none() && !player.is_empty() && dead.is_empty();
    color.0 = if aiming { shade } else { Color::NONE };

    let (mut tint, mut color) = tint.into_inner();
    // Stays red until you respawn, if you do.
    let coming_back = dead.iter().any(|dead| dead.until_tick.is_some());
    tint.0 = if coming_back {
        1.0
    } else {
        tint.0 * (-5.0 * dt).exp()
    };
    color.0 = Color::srgba(0.8, 0.05, 0.0, 0.3 * tint.0);

    let (mut announcement, mut text) = announcement.into_inner();
    if announcement.seconds_left > 0.0 {
        announcement.seconds_left -= dt;
        if announcement.seconds_left <= 0.0 {
            text.0.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feed_says_when_upgrades_come_and_go() {
        let items = |from: u32, taken: u32| {
            let spot = orbifrag_core::items::Spot { from, taken };
            Items::of(Item::Charge, vec![spot])
        };
        let tick = |tick| CurrentTick(tick, default());
        let lines = |now: &Items, before: &Items, at: u32| {
            item_lines(now, before, tick(at - 1), tick(at), &Tuning::default())
        };
        let (waiting, there, gone) = (items(50, 0), items(50, 0), items(90, 1));
        assert!(lines(&waiting, &waiting, 49).is_empty());
        let appeared = ["The extra jump pak charge has appeared"];
        assert_eq!(lines(&there, &waiting, 50), appeared);
        assert!(lines(&there, &there, 51).is_empty());
        let taken = ["Someone took the extra jump pak charge"];
        assert_eq!(lines(&gone, &there, 60), taken);
        // Someone who joins learns about the items all at once, which is no news.
        assert!(lines(&there, &Items::default(), 60).is_empty());
        // The next match starts, and nothing has been there yet.
        assert!(lines(&waiting, &gone, 20).is_empty());
    }

    #[test]
    fn the_kill_feed_says_who_got_whom_and_how() {
        let [a, b] = [
            Entity::from_raw_u32(1).unwrap(),
            Entity::from_raw_u32(2).unwrap(),
        ];
        let name = |who| if who == a { "Bot 2" } else { "Ana" }.to_string();
        let hurt = |attacker, weapon, killed, lost| Hurt {
            victim: b,
            attacker,
            weapon,
            damage: 30.0,
            killed,
            lost,
            reward: None,
        };
        let line = |event: Hurt| kill_line(&event, name);
        let reward = |points, streak| worth(Some(Reward { points, streak }));
        assert_eq!(reward(100, 1), "\n+100");
        assert_eq!(reward(125, 2), "\n+125, 2 in a row");
        assert_eq!(worth(None), "", "while warming up");
        let shotgun = Some(Weapon::Shotgun);
        assert_eq!(line(hurt(Some(a), shotgun, false, false)), None);
        assert_eq!(
            line(hurt(Some(a), shotgun, true, false)).unwrap(),
            "Bot 2 got Ana with the shotgun"
        );
        assert_eq!(
            line(hurt(Some(a), shotgun, true, true)).unwrap(),
            "Bot 2 knocked Ana into space"
        );
        assert_eq!(
            line(hurt(Some(b), Some(Weapon::RocketLauncher), true, false)).unwrap(),
            "Ana blew themselves up"
        );
        assert_eq!(
            line(hurt(None, None, true, true)).unwrap(),
            "Ana was lost in space"
        );
    }
}
