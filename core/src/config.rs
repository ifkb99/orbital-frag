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
    trial::Trial,
    tuning::Tuning,
    vote::Atlas,
};

pub const FILE: &str = "server.toml";
pub const MAP_FILE: &str = "map.toml";
/// Settings from outside: only those in it count, over the ones in [`FILE`]. On the real
/// server it's a read-only folder on the machine, so that changing a setting needs no new
/// version of the game.
pub const OWN_FILE: &str = "settings/server.toml";
/// A map from outside, in place of [`MAP_FILE`].
pub const OWN_MAP_FILE: &str = "settings/map.toml";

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
                .run_if(rules::decides)
                // And everyone runs the same time trial.
                .run_if(not(resource_exists::<Trial>)),
        );
}

fn load(mut tuning: ResMut<Tuning>) {
    load_from(&mut tuning, [Path::new(FILE), Path::new(OWN_FILE)]);
}

/// One after the other, so the last one counts most.
fn load_from<'a>(tuning: &mut Tuning, files: impl IntoIterator<Item = &'a Path>) {
    for (i, path) in files.into_iter().enumerate() {
        let file = path.display();
        match fs::read_to_string(path) {
            Ok(text) => {
                let problems = read(tuning, &text);
                for problem in problems {
                    warn!("{file}: {problem}");
                }
                info!("Loaded {file}");
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if i == 0 {
                    info!("No {file}, using the default settings");
                }
            }
            Err(error) => warn!("Can't read {file}, ignoring it: {error}"),
        }
    }
}

/// Which map file, and when it had last been changed, as of the last time we read it.
#[derive(Resource, Default)]
struct LastRead(Option<(&'static str, SystemTime)>);

/// Only when the file has changed. Without one, the game uses its own.
fn load_map(
    mut map: ResMut<Map>,
    mut atlas: ResMut<Atlas>,
    mut trouble: ResMut<MapTrouble>,
    mut last: ResMut<LastRead>,
) {
    let changed = |file| fs::metadata(file).and_then(|it| it.modified()).ok();
    let Some((file, changed)) = [OWN_MAP_FILE, MAP_FILE]
        .into_iter()
        .find_map(|file| Some((file, changed(file)?)))
    else {
        return;
    };
    if last.0 == Some((file, changed)) {
        return;
    }
    last.0 = Some((file, changed));
    let read = fs::read_to_string(file).map_err(|error| error.to_string());
    let problem = match read.and_then(|text| Map::read(&text)) {
        Ok(new) => {
            info!("Loaded {file}");
            atlas.first_changed();
            map.set_if_neq(new);
            String::new()
        }
        // Half of a file, while an editor is still saving it, also ends up here.
        Err(problem) => {
            warn!("Can't use {file}, keeping the last map: {problem}");
            problem
        }
    };
    trouble.set_if_neq(MapTrouble(problem));
}

/// Reads the map file now, even if it seems unchanged, and says how that went.
pub fn reload_map(world: &mut World) -> String {
    world.resource_mut::<LastRead>().0 = None;
    if let Err(error) = world.run_system_cached(load_map) {
        return format!("Can't read the map: {error}");
    }
    let Some((file, _)) = world.resource::<LastRead>().0 else {
        return format!("There's no {OWN_MAP_FILE} or {MAP_FILE}, so the game's own map counts.");
    };
    match &world.resource::<MapTrouble>().0 {
        problem if problem.is_empty() => {
            format!("Loaded {file}. It also reloads by itself whenever it's saved.")
        }
        problem => format!("Can't use {file}, keeping the last map: {problem}"),
    }
}

pub fn save(tuning: &Tuning) -> io::Result<()> {
    fs::write(FILE, write(tuning))
}

/// As [`save`] writes it.
pub fn write(tuning: &Tuning) -> String {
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
pub fn read(tuning: &mut Tuning, text: &str) -> Vec<String> {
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
    fn settings_from_outside_change_only_what_they_name() {
        let folder = env::temp_dir().join(format!("orbifrag-settings-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (own, outside) = (folder.join("server.toml"), folder.join("outside.toml"));
        fs::write(&own, "bots = 2\nlives = 7").unwrap();
        fs::write(&outside, "lives = 3").unwrap();
        let mut tuning = Tuning::default();
        let missing = folder.join("missing.toml");
        load_from(
            &mut tuning,
            [own.as_path(), outside.as_path(), missing.as_path()],
        );
        fs::remove_dir_all(&folder).unwrap();
        let expected = Tuning {
            bots: 2.0,
            lives: 3.0,
            ..default()
        };
        assert_eq!(tuning, expected);
    }

    /// Not in the Docker build, which leaves the explanations out.
    #[test]
    fn the_explanation_of_the_settings_names_every_one() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../SERVER.md");
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let prefixes = ["rocket", "shotgun", "revolver"];
        for setting in Tuning::default().settings() {
            let named = text.contains(&format!("`{}`", setting.name))
                || prefixes.iter().any(|prefix| {
                    (setting.name.strip_prefix(prefix))
                        .is_some_and(|rest| text.contains(&format!("`{rest}`")))
                });
            assert!(named, "SERVER.md doesn't explain {}", setting.name);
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
