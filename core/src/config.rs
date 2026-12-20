//! Loads and saves [`Tuning`] as a commented file that's easy to edit by hand, and loads
//! the [`Map`] whenever someone edits it.

use std::{
    env, fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

use bevy::{prelude::*, time::common_conditions::on_real_timer};

use crate::{
    map::{Map, MapTrouble},
    rules,
    tuning::Tuning,
};

pub const FILE: &str = "server.toml";
pub const MAP_FILE: &str = "map.toml";

/// The settings and the logs are in the folder that the game was started from. When that
/// has no settings, but the game's own folder does, moves there. File managers start
/// programs from all kinds of folders.
pub fn find_folder() {
    if Path::new(FILE).exists() {
        return;
    }
    let program = env::current_exe().ok();
    let own = program.as_deref().and_then(Path::parent);
    if let Some(own) = own.filter(|own| own.join(FILE).exists())
        && let Err(error) = env::set_current_dir(own)
    {
        // Too early to log anything.
        eprintln!("Can't use {}: {error}", own.display());
    }
}

/// Before any other startup code, so everything sees the configured values.
pub fn plugin(app: &mut App) {
    app.init_resource::<LastRead>()
        .add_systems(PreStartup, (load, load_map))
        .add_systems(
            Update,
            load_map
                .run_if(on_real_timer(Duration::from_millis(500)))
                // In someone else's match, their map counts.
                .run_if(rules::decides),
        );
}

fn load(mut tuning: ResMut<Tuning>) {
    match fs::read_to_string(FILE) {
        Ok(text) => {
            let problems = read(&mut tuning, &text);
            for problem in problems {
                warn!("{FILE}: {problem}");
            }
            info!("Loaded {FILE}");
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            info!("No {FILE}, using the default settings");
        }
        Err(error) => warn!("Can't read {FILE}, using the default settings: {error}"),
    }
}

/// When the map file had last been changed, as of the last time we read it.
#[derive(Resource, Default)]
struct LastRead(Option<SystemTime>);

/// Only when the file has changed. Without one, the game uses its own.
fn load_map(mut map: ResMut<Map>, mut trouble: ResMut<MapTrouble>, mut last: ResMut<LastRead>) {
    let Ok(changed) = fs::metadata(MAP_FILE).and_then(|file| file.modified()) else {
        return;
    };
    if last.0 == Some(changed) {
        return;
    }
    last.0 = Some(changed);
    let read = fs::read_to_string(MAP_FILE).map_err(|error| error.to_string());
    let problem = match read.and_then(|text| Map::read(&text)) {
        Ok(new) => {
            info!("Loaded {MAP_FILE}");
            map.set_if_neq(new);
            String::new()
        }
        // Half of a file, while an editor is still saving it, also ends up here.
        Err(problem) => {
            warn!("Can't use {MAP_FILE}, keeping the last map: {problem}");
            problem
        }
    };
    trouble.set_if_neq(MapTrouble(problem));
}

pub fn save(tuning: &Tuning) -> io::Result<()> {
    fs::write(FILE, write(tuning))
}

fn write(tuning: &Tuning) -> String {
    let mut text = String::from("# Orbifrag server settings\n");
    let mut section = "";
    for setting in tuning.clone().settings() {
        if setting.section != section {
            section = setting.section;
            text.push_str(&format!("\n# ---- {section} ----\n"));
        }
        text.push('\n');
        for line in setting.help.lines() {
            text.push_str(&format!("# {line}\n"));
        }
        text.push_str(&format!("{} = {:?}\n", setting.name, setting.value));
    }
    text
}

/// Uses every valid value and describes the rest, so one typo doesn't lose the others.
fn read(tuning: &mut Tuning, text: &str) -> Vec<String> {
    let mut values: toml::Table = match text.parse() {
        Ok(values) => values,
        Err(error) => return vec![format!("not valid TOML, ignoring all of it: {error}")],
    };
    let mut problems = Vec::new();
    for setting in tuning.settings() {
        let Some(value) = values.remove(setting.name) else {
            continue;
        };
        let number = value
            .as_float()
            .or_else(|| value.as_integer().map(|whole| whole as f64));
        match number {
            Some(number) if number.is_finite() && number >= 0.0 => *setting.value = number as f32,
            _ => problems.push(format!(
                "{} must be a number from 0 up, not {value}. Using {:?}",
                setting.name, setting.value
            )),
        }
    }
    problems.extend(
        values
            .keys()
            .map(|name| format!("there is no setting called {name}")),
    );
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_settings_load_back_the_same() {
        let saved = Tuning {
            gravity_falloff: 1.4,
            run_speed: 11.25,
            ..default()
        };
        let mut loaded = Tuning::default();
        let problems = read(&mut loaded, &write(&saved));
        assert_eq!((loaded, problems), (saved, vec![]));
    }

    #[test]
    fn the_projects_own_settings_file_has_no_mistakes() {
        let problems = read(&mut Tuning::default(), include_str!("../../server.toml"));
        assert_eq!(problems, Vec::<String>::new());
        // And nothing is missing, so it shows everything there is to change.
        let text = include_str!("../../server.toml");
        for setting in Tuning::default().settings() {
            assert!(
                text.contains(&format!("\n{} = ", setting.name)),
                "{}",
                setting.name
            );
        }
    }

    #[test]
    fn mistakes_are_reported_and_the_rest_still_loads() {
        let mut tuning = Tuning::default();
        let text = "gravity = -5\nfriction = \"lots\"\nrun_sped = 3\ngravity_falloff = 2";
        let problems = read(&mut tuning, text);
        let expected = Tuning {
            gravity_falloff: 2.0,
            ..default()
        };
        assert_eq!(tuning, expected);
        assert_eq!(problems.len(), 3, "{problems:?}");
    }
}
