//! Loads and saves [`Tuning`] as a commented file that's easy to edit by hand, and has the maps
//! loaded (`maps.rs`) whenever someone edits them.

use std::{env, fs, io, path::Path, time::Duration};

use bevy::{prelude::*, time::common_conditions::on_real_timer};

use crate::{
    maps::{self, Files},
    rules,
    trial::Trial,
    tuning::Tuning,
};

pub const FILE: &str = "server.toml";
/// Settings from outside: only those in it count, over the ones in [`FILE`]. On the real
/// server it's a read-only folder on the machine, so that changing a setting needs no new
/// version of the game.
pub const OWN_FILE: &str = "settings/server.toml";

/// What's in the same files as [`Tuning`], but not part of it: that's sent to everyone who joins,
/// and this is only for whoever hosts.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ServerOnly {
    pub rooms: RoomLimits,
    /// 0 is no, and anything else yes.
    pub record_matches: usize,
    /// The names of the maps that people vote for, in their order. Empty for all.
    pub maps: Vec<String>,
}

/// How many rooms a server with a website has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomLimits {
    /// Always open, also when nobody is there.
    pub min: usize,
    pub max: usize,
}

impl Default for RoomLimits {
    fn default() -> Self {
        Self { min: 1, max: 4 }
    }
}

impl ServerOnly {
    /// Those that are whole numbers.
    pub fn settings(&mut self) -> [(&'static str, &mut usize); 3] {
        [
            ("rooms_min", &mut self.rooms.min),
            ("rooms_max", &mut self.rooms.max),
            ("record_matches", &mut self.record_matches),
        ]
    }

    /// From the same files as the other settings.
    pub fn load() -> Self {
        Self::load_from([Path::new(FILE), Path::new(OWN_FILE)])
    }

    fn load_from<'a>(files: impl IntoIterator<Item = &'a Path>) -> Self {
        let mut only = Self::default();
        for path in files {
            // Loading the other settings already complains about a file that can't be read.
            let text = fs::read_to_string(path).unwrap_or_default();
            for problem in only.read(&text) {
                // The server asks before logging runs.
                eprintln!("{}: {problem}", path.display());
            }
        }
        only
    }

    /// Uses what's in there and valid, and describes the rest.
    fn read(&mut self, text: &str) -> Vec<String> {
        let values: toml::Table = text.parse().unwrap_or_default();
        let mut problems = Vec::new();
        for (name, setting) in self.settings() {
            let Some(value) = values.get(name) else {
                continue;
            };
            let number = value
                .as_float()
                .or_else(|| value.as_integer().map(|whole| whole as f64));
            match number {
                Some(number) if number >= 0.0 && number.fract() == 0.0 => {
                    *setting = number as usize;
                }
                _ => problems.push(format!(
                    "{name} must be a whole number from 0 up, not {value}. Using {setting}"
                )),
            }
        }
        if let Some(value) = values.get(MAPS) {
            match understand_maps(value) {
                Some(maps) => self.maps = maps,
                None => problems.push(format!(
                    "{MAPS} must be a list of names, such as [\"arch\", \"shoal\"], not {value}. \
                     Ignoring it"
                )),
            }
        }
        problems
    }

    fn write(mut self) -> String {
        let mut text = String::new();
        for (name, value) in self.settings() {
            match name {
                "rooms_min" => text.push_str(ROOMS_HELP),
                "record_matches" => text.push_str(RECORDING_HELP),
                _ => {}
            }
            text.push_str(&format!("{name} = {value}\n"));
        }
        text.push_str(MAPS_HELP);
        text + &format!("{MAPS} = {:?}\n", self.maps)
    }
}

/// The setting that isn't a number.
pub const MAPS: &str = "maps";

fn understand_maps(value: &toml::Value) -> Option<Vec<String>> {
    let names = value.as_array()?.iter();
    names.map(|it| maps::name(it.as_str()?)).collect()
}

const MAPS_HELP: &str = "
# ---- Maps ----

# Which maps people vote for, and their order: when nobody votes, the next one
# comes. The first one is where a server starts. Empty means all: arch, slingshot,
# leviathan, shoal, two_worlds and perigee, and then every file in settings/maps/.
# For example: [\"slingshot\", \"my_map\"] with a file settings/maps/my_map.toml. How to
# make one: https://github.com/ifkb99/orbital-frag/tree/main/maps
";

const ROOMS_HELP: &str = "
# ---- Rooms ----

# Only for a server with a website. How many rooms are always open, and how many
# there can be at most. Another one opens when the others are full, and closes when
# it has been empty for five minutes. Each needs two UDP ports, from the server's
# own on. At most 1 is one match and nothing else running, for the smallest
# computers.
";

const RECORDING_HELP: &str = "
# ---- Recording ----

# Only for the server program. 1 writes down every match with people in it, in
# recordings/: where everyone is, who shoots and hurts whom, and which items they
# take. No names, addresses or chat, and everyone who joins is told. SERVER.md says
# how to look at them. They go after 30 days, or sooner above 200 MB together.
";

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
    app.insert_resource(Files::new("", ServerOnly::load().maps))
        .add_systems(PreStartup, (load, maps::follow_files))
        .add_systems(
            Update,
            maps::follow_files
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

pub fn save(tuning: &Tuning) -> io::Result<()> {
    // The game can't change these, so they stay as they are in the file.
    let only = ServerOnly::load_from([Path::new(FILE)]);
    fs::write(FILE, write(tuning, only))
}

/// As [`save`] writes it.
pub fn write(tuning: &Tuning, only: ServerOnly) -> String {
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
    text + &only.write()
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
    let known = ServerOnly::default().settings().map(|(name, _)| name);
    problems.extend(
        values
            .keys()
            .filter(|name| !known.contains(&name.as_str()) && *name != MAPS)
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
        let problems = read(&mut loaded, &write(&saved, ServerOnly::default()));
        assert_eq!((loaded, problems), (saved, vec![]));
    }

    #[test]
    fn rooms_are_limited_by_the_same_files() {
        let folder = env::temp_dir().join(format!("orbifrag-rooms-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (file, own) = (folder.join("server.toml"), folder.join("own.toml"));
        let load = || ServerOnly::load_from([file.as_path(), own.as_path()]);
        let only = |min, max, record_matches| ServerOnly {
            rooms: RoomLimits { min, max },
            record_matches,
            maps: vec![],
        };
        assert_eq!(load(), only(1, 4, 0), "without files");
        // What the game saves keeps what was there.
        let written = only(2, 9, 1);
        fs::write(&file, write(&Tuning::default(), written.clone())).unwrap();
        assert_eq!(load(), written);
        // As on the real server until its ports are open.
        fs::write(&own, "rooms_max = 1\nbots = 3").unwrap();
        assert_eq!(load(), only(2, 1, 1));
        fs::remove_dir_all(&folder).unwrap();

        let mut limits = ServerOnly::default();
        assert_eq!(limits.read("rooms_min = -1\nrooms_max = 2.5").len(), 2);
        assert_eq!(limits, ServerOnly::default());
        assert_eq!(limits.read("maps = 3").len(), 1);
        assert_eq!(limits.read("maps = [\"a/b\"]").len(), 1);
        assert_eq!(limits, ServerOnly::default());
        let maps = "maps = [\"Two Worlds\", \"my_map\"]";
        assert_eq!(limits.read(maps), Vec::<String>::new());
        assert_eq!(limits.maps, ["two_worlds", "my_map"]);
        assert!(
            limits
                .clone()
                .write()
                .ends_with("\nmaps = [\"two_worlds\", \"my_map\"]\n")
        );
        assert_eq!(read(&mut Tuning::default(), maps), Vec::<String>::new());
        assert_eq!(limits.read("rooms_min = 0.0"), Vec::<String>::new());
        assert_eq!(limits.rooms.min, 0);
    }

    /// Also that they aren't sent to players: no setting in [`Tuning`] is called that.
    #[test]
    fn the_projects_own_settings_file_has_the_usual_rooms() {
        let text = include_str!("../../server.toml");
        let mut limits = ServerOnly {
            maps: vec![],
            rooms: RoomLimits { min: 7, max: 7 },
            record_matches: 7,
        };
        assert_eq!(limits.read(text), Vec::<String>::new());
        assert_eq!(limits, ServerOnly::default());
        assert!(text.ends_with(&limits.write()), "as the game writes it");
        for setting in Tuning::default().settings() {
            assert!(!setting.name.starts_with("rooms"), "{}", setting.name);
        }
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
