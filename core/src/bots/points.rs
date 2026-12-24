//! What the points do to who wins, from whole matches between bots. Every match is counted
//! again under other settings, so the matches are the same for all of them.
//!
//! `cargo test --release -p orbifrag-core what_points_change -- --ignored --nocapture`
//!
//! `ORBIFRAG_MATCHES` sets how many (48), `ORBIFRAG_THREADS` how many at once (12), and with
//! `ORBIFRAG_EQUAL=1` all of them are of the middle level, which makes it closer.

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use bevy::prelude::*;

use super::{
    fighter::{Habit, Skill},
    report::{Mind, Record, number, percent, play_on},
};
use crate::{
    maps,
    rules::{self, Score},
    tuning::Tuning,
};

/// How everyone stood at the end, in the order they joined.
fn count(record: &Record, tuning: &Tuning) -> Vec<Score> {
    let mut scores = vec![Score::with_lives(tuning.lives as u32, tuning); record.players.len()];
    let number = |who: Entity| record.players.iter().position(|it| *it == who);
    for wound in record.wounds.iter().filter(|it| it.killed) {
        if let Some(killer) = wound
            .attacker
            .filter(|_| wound.by_another())
            .and_then(number)
        {
            scores[killer].count_kill(tuning);
        }
        if let Some(victim) = number(wound.victim) {
            scores[victim].count_death(true, tuning);
        }
    }
    scores
}

/// Who won, if anyone did.
fn winner<R: Ord>(scores: &[Score], rank: impl Fn(&Score) -> R) -> Option<usize> {
    let best = scores.iter().map(&rank).min()?;
    let mut first = (0..scores.len()).filter(|it| rank(&scores[*it]) == best);
    first.next().filter(|_| first.next().is_none())
}

#[test]
#[ignore = "plays whole matches, for a report"]
fn what_points_change() {
    let matches = number("ORBIFRAG_MATCHES", 48.0) as usize;
    let maps = maps::built_in();
    let levels = match number("ORBIFRAG_EQUAL", 0.0) {
        0.0 => [Skill::EASY, Skill::MIDDLE, Skill::MIDDLE, Skill::HARD],
        _ => [Skill::MIDDLE; 4],
    };
    let (next, records) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..number("ORBIFRAG_THREADS", 12.0) as usize {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= matches {
                        break;
                    }
                    // The same kind of match on every map, but a duel for two of them.
                    let listed = &maps[i % maps.len()];
                    let minds = levels.iter().rev().take(listed.places()).map(|skill| Mind {
                        skill: *skill,
                        habit: Habit::ALL[i % Habit::ALL.len()],
                        never: default(),
                        drifting: 0.0,
                    });
                    let minds: Vec<Mind> = minds.collect();
                    let record = play_on(&listed.map, i as u64, &default(), &minds, false);
                    records.lock().unwrap().push(record);
                }
            });
        }
    });
    let records = records.into_inner().unwrap();
    let now = Tuning::default();
    // The match itself is the witness for counting them again.
    for record in &records {
        let mut counted = count(record, &now);
        let mut played: Vec<Score> = record.scores.iter().map(|it| it.1).collect();
        for scores in [&mut counted, &mut played] {
            scores.sort_by_key(|it| (it.points, it.kills, it.lives));
        }
        assert_eq!(counted, played);
    }

    println!(
        "| life | streak | another winner than by kills | points for streaks | for lives | margin |"
    );
    println!("|---|---|---|---|---|---|");
    for (life_points, streak_points) in [
        (0.0, 0.0),
        (0.0, 25.0),
        (50.0, 0.0),
        (50.0, 25.0),
        (25.0, 10.0),
        (100.0, 25.0),
        (50.0, 50.0),
    ] {
        let tuning = Tuning {
            life_points,
            streak_points,
            ..Tuning::default()
        };
        let mut others = 0.0;
        let (mut all, mut streaks, mut lives, mut margins) = (0.0, 0.0, 0.0, Vec::new());
        for record in &records {
            let scores = count(record, &tuning);
            let by_kills = winner(&scores, |it| std::cmp::Reverse(it.kills));
            if by_kills.is_some() && winner(&scores, rules::rank) != by_kills {
                others += 1.0;
            }
            for score in &scores {
                let (kills, left) = (score.kills as f32 * 100.0, score.lives as f32 * life_points);
                all += score.points as f32;
                lives += left;
                streaks += score.points as f32 - kills - left;
            }
            let mut points: Vec<f32> = scores.iter().map(|it| it.points as f32).collect();
            points.sort_by(|a, b| b.total_cmp(a));
            margins.push((points[0] - points[1]) / points[0].max(1.0));
        }
        margins.sort_by(f32::total_cmp);
        println!(
            "| {life_points} | {streak_points} | {} | {} | {} | {:.0}% |",
            percent(others, records.len() as f32),
            percent(streaks, all),
            percent(lives, all),
            100.0 * margins[margins.len() / 2],
        );
    }
    let mut runs = [0; 12];
    for record in &records {
        let mut streaks = vec![0_usize; record.players.len()];
        let mut end = |streak: &mut usize| runs[std::mem::take(streak).min(11)] += 1;
        for wound in record.wounds.iter().filter(|it| it.killed) {
            let number = |who: Entity| record.players.iter().position(|it| *it == who);
            if let Some(killer) = wound
                .attacker
                .filter(|_| wound.by_another())
                .and_then(number)
            {
                streaks[killer] += 1;
            }
            if let Some(victim) = number(wound.victim) {
                end(&mut streaks[victim]);
            }
        }
        streaks.iter_mut().for_each(end);
    }
    println!(
        "lives by kills in a row, 11 and more last: {runs:?}, matches: {}",
        records.len()
    );
}
