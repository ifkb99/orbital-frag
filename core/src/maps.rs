//! Which maps there are: the ones that come with the game, and one for each file in
//! [`FOLDER`]. Only the host needs them. Everyone else gets the map from it (`net.rs`), so
//! nobody has to install anything.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    host::{MOST_PLAYERS, clean_name, unique_name},
    map::{self, Map, MapTrouble},
    rules::Practice,
};

/// Every `.toml` file in here is a map. One with the name of a map that comes with the game
/// takes its place.
pub const FOLDER: &str = "settings/maps";
/// These are for the first map that comes with the game. The first one that exists counts, and
/// only if there's none for it in [`FOLDER`].
pub const FIRST_MAP_FILES: [&str; 2] = ["settings/map.toml", "map.toml"];

/// By name, in the order they come when nobody votes.
const BUILT_IN: [(&str, &str); 6] = [
    (FIRST, map::BUILT_IN),
    ("slingshot", include_str!("../../maps/slingshot.toml")),
    ("leviathan", include_str!("../../maps/leviathan.toml")),
    ("shoal", include_str!("../../maps/shoal.toml")),
    ("two_worlds", include_str!("../../maps/two_worlds.toml")),
    ("perigee", include_str!("../../maps/perigee.toml")),
];
const FIRST: &str = "arch";

/// More than anyone needs, so that a wrong folder isn't read for minutes.
const MOST_FILES: usize = 100;
const LONGEST_FILE: u64 = 1_000_000;
const LONGEST_NAME: usize = 32;

/// What people read. Whoever hosts may be a stranger, so whatever arrives is cleaned like a
/// player's name. That also makes it safe on the website.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Title(String);

impl From<String> for Title {
    fn from(raw: String) -> Self {
        Self(clean_name(&raw).unwrap_or_default())
    }
}

impl From<Title> for String {
    fn from(title: Title) -> Self {
        title.0
    }
}

impl std::ops::Deref for Title {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Title {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// How a map is called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Label {
    /// Of its file, for commands, settings and files. See [`name`].
    pub name: String,
    pub title: Title,
}

impl Label {
    /// With this title, or one made from the name: `two_worlds` becomes "Two Worlds".
    pub fn new(name: &str, title: Option<&str>) -> Self {
        let from_name = || {
            let words = name.split('_').map(|word| {
                let (first, rest) = word.split_at(word.len().min(1));
                first.to_ascii_uppercase() + rest
            });
            words.collect::<Vec<_>>().join(" ")
        };
        let title = title.map(|it| Title::from(it.to_owned()));
        Self {
            name: name.into(),
            title: title
                .filter(|it| !it.is_empty())
                .unwrap_or_else(|| from_name().into()),
        }
    }
}

/// What someone wrote, as the name of a map: "Two Worlds" is `two_worlds`. None if it can't be
/// one. Only plain letters, digits and `_`, because it ends up in the names of files.
pub fn name(written: &str) -> Option<String> {
    let name = (written.trim().to_ascii_lowercase()).replace([' ', '-'], "_");
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    (!name.is_empty() && name.len() <= LONGEST_NAME && name.chars().all(plain)).then_some(name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub label: Label,
    pub author: Option<Title>,
    /// How many people it's made for, if it's fewer than usual, as for duels. Bots stay away
    /// if it would be more with them, and people can't vote for it if there are more of them.
    pub players: Option<usize>,
    pub map: Map,
}

impl Listed {
    /// How many can play on it.
    pub fn places(&self) -> usize {
        self.players.unwrap_or(MOST_PLAYERS)
    }

    /// Or what's wrong with it.
    fn read(name: &str, text: &str) -> Result<Self, String> {
        let (about, map) = map::read(text)?;
        let author = about.author.map(Title::from);
        Ok(Self {
            label: Label::new(name, about.title.as_deref()),
            author: author.filter(|it| !it.is_empty()),
            players: about.players,
            map,
        })
    }
}

/// The ones that come with the game.
pub fn built_in() -> Vec<Listed> {
    let read = |(name, text): (&str, &str)| Listed::read(name, text).expect("a test reads them");
    BUILT_IN.map(read).into()
}

// ---- Files ----

/// What changed about a file. Its size too, as some disks only know when to the second.
type Version = (SystemTime, u64);

/// The maps in files, as of the last look.
#[derive(Resource, Debug)]
pub struct Files {
    /// Where [`FOLDER`] and [`FIRST_MAP_FILES`] are.
    root: PathBuf,
    /// The names of the maps that people vote for, in this order. All of them, if it's empty.
    pub in_vote: Vec<String>,
    seen: BTreeMap<String, (PathBuf, Version)>,
    /// As they were the last time nothing was wrong with them.
    good: BTreeMap<String, Listed>,
    /// By the name of the map, or by file if it has none, which has a `/` in it.
    problems: BTreeMap<String, String>,
    looked: bool,
    /// Whatever the next look finds, the map that's on stays on.
    stay: bool,
}

impl Files {
    pub fn new(root: impl Into<PathBuf>, in_vote: Vec<String>) -> Self {
        Self {
            root: root.into(),
            in_vote,
            seen: default(),
            good: default(),
            problems: default(),
            looked: false,
            stay: false,
        }
    }

    /// Reads what's new, and returns the names of maps that are different now. None if nothing
    /// happened, not even a mistake.
    pub fn look(&mut self) -> Option<BTreeSet<String>> {
        let (found, strange) = self.find();
        let first = !std::mem::replace(&mut self.looked, true);
        let same = |(name, file): (&String, &(PathBuf, Version))| self.seen.get(name) == Some(file);
        let nothing_new = found.len() == self.seen.len()
            && found.iter().all(same)
            && strange
                .keys()
                .eq(self.problems.keys().filter(|it| it.contains('/')));
        if nothing_new && !(first && !self.in_vote.is_empty()) {
            return None;
        }
        let mut changed = BTreeSet::new();
        for name in self.good.keys().filter(|it| !found.contains_key(*it)) {
            changed.insert(name.clone());
        }
        self.good.retain(|name, _| found.contains_key(name));
        (self.problems).retain(|it, _| found.contains_key(it) && self.seen.contains_key(it));
        self.problems.extend(strange);
        for (name, file) in &found {
            if self.seen.get(name) == Some(file) {
                continue;
            }
            let shown = shown(&file.0, &self.root);
            match read(&file.0, file.1.1).and_then(|text| Listed::read(name, &text)) {
                Ok(listed) => {
                    info!("Loaded {shown}");
                    self.problems.remove(name);
                    self.good.insert(name.clone(), listed);
                    changed.insert(name.clone());
                }
                // Half of a file, while an editor is still saving it, also ends up here.
                Err(problem) => {
                    let instead = match self.good.contains_key(name) {
                        true => "keeping it as it was",
                        false if BUILT_IN.iter().any(|it| it.0 == name) => {
                            "using the one that comes with the game"
                        }
                        false => "leaving it out",
                    };
                    let problem = format!("Can't use {shown}, {instead}: {problem}");
                    warn!("{problem}");
                    self.problems.insert(name.clone(), problem);
                }
            }
        }
        self.seen = found;
        Some(changed)
    }

    /// The map files by the names of the maps, and what's wrong with the names of others.
    fn find(
        &self,
    ) -> (
        BTreeMap<String, (PathBuf, Version)>,
        BTreeMap<String, String>,
    ) {
        let version = |path: &Path| {
            let about = fs::metadata(path).ok().filter(|it| it.is_file())?;
            Some((about.modified().ok()?, about.len()))
        };
        let (mut found, mut strange) = (BTreeMap::new(), BTreeMap::new());
        let folder = fs::read_dir(self.root.join(FOLDER)).into_iter().flatten();
        let mut paths: Vec<_> = folder.flatten().map(|it| it.path()).collect();
        paths.sort();
        for path in paths {
            let stem = path.file_stem().and_then(|it| it.to_str()).unwrap_or("");
            // Some editors keep a hidden file next to the one that's being edited.
            if path.extension().is_none_or(|it| it != "toml") || stem.starts_with('.') {
                continue;
            }
            let Some(version) = version(&path) else {
                continue;
            };
            let shown = shown(&path, &self.root);
            let problem = match name(stem) {
                None => format!(
                    "The name can only have letters from a to z, digits and _, and at most \
                     {LONGEST_NAME} of them"
                ),
                Some(name) if found.contains_key(&name) => {
                    format!("There's another file for the map {name}")
                }
                Some(_) if found.len() == MOST_FILES => {
                    format!("There can't be more than {MOST_FILES} maps")
                }
                Some(name) => {
                    found.insert(name, (path, version));
                    continue;
                }
            };
            strange.insert(shown.clone(), format!("Can't use {shown}: {problem}"));
        }
        if !found.contains_key(FIRST) {
            let mut files = FIRST_MAP_FILES.iter().map(|it| self.root.join(it));
            if let Some(file) = files.find_map(|path| Some((path.clone(), version(&path)?))) {
                found.insert(FIRST.into(), file);
            }
        }
        (found, strange)
    }

    /// Forgets when files were read, so that the next look reads them all again.
    fn forget(&mut self) {
        self.seen.clear();
        self.stay = true;
    }

    /// Every map, those that people vote for first, and how many of them that is.
    fn list(&self) -> (Vec<Listed>, usize) {
        let mut all = built_in();
        for (name, listed) in &self.good {
            match all.iter_mut().find(|it| it.label.name == *name) {
                Some(built_in) => built_in.clone_from(listed),
                None => all.push(listed.clone()),
            }
        }
        // Or nobody could tell what they vote for.
        let mut titles = Vec::new();
        for Listed { label, .. } in &mut all {
            label.title = Title(unique_name(&label.title, &titles));
            titles.push(label.title.0.clone());
        }
        let place = |it: &Listed| self.in_vote.iter().position(|name| *name == it.label.name);
        let in_vote = all.iter().filter(|it| place(it).is_some()).count();
        // Those without a place stay in their order.
        all.sort_by_key(|it| place(it).unwrap_or(usize::MAX));
        // At least one has to be left.
        let in_vote = if in_vote == 0 { all.len() } else { in_vote };
        (all, in_vote)
    }

    /// What's wrong with files and with the setting, one after the other.
    pub fn problems(&self) -> Vec<String> {
        let known = |name: &&String| {
            self.good.contains_key(*name) || BUILT_IN.iter().any(|it| it.0 == **name)
        };
        let missing = (self.in_vote.iter())
            .filter(|it| !known(it) && !self.problems.contains_key(*it))
            .map(|it| format!("maps in server.toml has {it}, but there's no such map"));
        (self.problems.values().cloned()).chain(missing).collect()
    }

    /// The maps that people vote for.
    pub fn labels(&self) -> Vec<Label> {
        let (mut all, in_vote) = self.list();
        all.truncate(in_vote);
        all.into_iter().map(|it| it.label).collect()
    }
}

fn read(path: &Path, length: u64) -> Result<String, String> {
    if length > LONGEST_FILE {
        return Err("it's too large to be a map".into());
    }
    fs::read_to_string(path).map_err(|error| error.to_string())
}

/// As people know it. With `/` on Windows too.
fn shown(path: &Path, root: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.display().to_string().replace('\\', "/")
}

/// Keeps [`Atlas`] and the map that's on like the files. Saving one goes to that map, whichever
/// is on, so that whoever makes it sees it right away. A new one only does that in practice:
/// a match should go on while someone adds maps to the server.
pub fn follow_files(
    mut files: ResMut<Files>,
    mut atlas: ResMut<Atlas>,
    mut map: ResMut<Map>,
    mut trouble: ResMut<MapTrouble>,
    practice: Query<(), With<Practice>>,
) {
    let first = !files.looked;
    let Some(changed) = files.look() else {
        return;
    };
    let stay = std::mem::take(&mut files.stay) || first;
    let practice = !practice.is_empty();
    let saved = |atlas: &Atlas, name: &String| {
        // Copying the same files again, as when a server is set up anew, shouldn't move a match.
        let different =
            |new: &Listed| (atlas.position(name)).is_some_and(|known| atlas.maps[known] != *new);
        (files.good.get(name)).is_some_and(|new| practice || different(new))
    };
    let on = &atlas.playing().label.name;
    let go_to = if stay || changed.contains(on) {
        None
    } else {
        changed.iter().find(|it| saved(&atlas, it)).cloned()
    };
    let (maps, in_vote) = files.list();
    atlas.renew(maps, in_vote, &mut map, first);
    if let Some(to) = go_to.and_then(|it| atlas.position(&it)) {
        atlas.switch(to, &mut map);
    }
    let problems = files.problems();
    if first {
        for problem in problems.iter().filter(|it| it.starts_with("maps in")) {
            warn!("{problem}");
        }
    }
    trouble.set_if_neq(MapTrouble(problems.join("\n")));
}

/// Reads all map files now, even if they seem unchanged, and says how that went.
pub fn reload(world: &mut World) -> String {
    world.resource_mut::<Files>().forget();
    if let Err(error) = world.run_system_cached(follow_files) {
        return format!("Can't read the maps: {error}");
    }
    let files = world.resource::<Files>();
    let read = match files.good.len() {
        0 => "There are no map files, so only the game's own maps count.".into(),
        1 => "Read 1 map file.".into(),
        more => format!("Read {more} map files."),
    };
    let mut lines = vec![read];
    lines.extend(files.problems());
    lines.push("Files are also read by themselves whenever they're saved.".into());
    lines.join("\n")
}

// ---- What's on ----

/// The maps, and which is on, for whoever decides.
#[derive(Resource, Debug)]
pub struct Atlas {
    /// Never empty. Those that people vote for come first.
    maps: Vec<Listed>,
    /// How many people vote for.
    in_vote: usize,
    playing: usize,
    /// Nobody can stay where they are, because it was a place on another map.
    pub everyone_moves: bool,
}

impl Default for Atlas {
    fn default() -> Self {
        let maps = built_in();
        Self {
            in_vote: maps.len(),
            maps,
            playing: 0,
            everyone_moves: false,
        }
    }
}

impl Atlas {
    pub fn playing(&self) -> &Listed {
        &self.maps[self.playing]
    }

    /// Each with whether people vote for it.
    pub fn maps(&self) -> impl Iterator<Item = (&Listed, bool)> {
        (self.maps.iter().enumerate()).map(|(i, it)| (it, i < self.in_vote))
    }

    /// Where a map is, for [`Self::switch`].
    pub fn position(&self, name: &str) -> Option<usize> {
        self.maps.iter().position(|it| it.label.name == name)
    }

    pub fn switch(&mut self, to: usize, map: &mut Map) {
        if to == self.playing {
            return;
        }
        let next = self.maps[to].map.clone();
        // As it was, for when it comes back.
        self.maps[self.playing].map = std::mem::replace(map, next);
        self.playing = to;
        self.everyone_moves = true;
    }

    /// The maps that come next when nobody votes, and the one that's on last. Only those that
    /// aren't too small for this many, or all if there are none.
    fn in_turn(&self, players: usize) -> Vec<usize> {
        let after = if self.playing < self.in_vote {
            self.playing + 1
        } else {
            0
        };
        let all = (0..self.in_vote).map(|it| (after + it) % self.in_vote);
        let fit: Vec<usize> = (all.clone())
            .filter(|it| self.maps[*it].places() >= players)
            .collect();
        if fit.is_empty() { all.collect() } else { fit }
    }

    pub fn next_in_turn(&self, players: usize) -> usize {
        (self.in_turn(players).first().copied()).unwrap_or_default()
    }

    /// What this many can pick from: every map that isn't too small for them, or if that's more
    /// than `most`, those whose turn comes next.
    pub fn choices(&self, most: usize, players: usize) -> Vec<&Listed> {
        let mut which = self.in_turn(players);
        which.truncate(most);
        which.sort_unstable();
        which.into_iter().map(|it| &self.maps[it]).collect()
    }

    /// Like [`Self::choices`], but the map that's on is always one of them. For a vote during
    /// a match, where it means to stay.
    pub fn choices_to_leave(&self, most: usize, players: usize) -> Vec<&Listed> {
        let mut which = self.in_turn(players);
        which.retain(|it| *it != self.playing);
        which.truncate(most.saturating_sub(1));
        which.push(self.playing);
        which.sort_unstable();
        which.into_iter().map(|it| &self.maps[it]).collect()
    }

    /// The files are different now. The map that's on stays on, even if its file is gone.
    fn renew(&mut self, maps: Vec<Listed>, in_vote: usize, map: &mut ResMut<Map>, first: bool) {
        let mut last = self.maps.swap_remove(self.playing);
        (self.maps, self.in_vote) = (maps, in_vote);
        self.playing = match self.position(&last.label.name) {
            _ if first => 0,
            Some(place) => place,
            None => {
                last.map = (**map).clone();
                self.maps.push(last);
                self.maps.len() - 1
            }
        };
        let new = self.playing().map.clone();
        map.set_if_neq(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test, gone when it ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("orbifrag-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(folder.join(FOLDER)).unwrap();
            Self(folder)
        }

        fn write(&self, file: &str, text: &str) {
            fs::write(self.0.join(file), text).unwrap();
        }

        fn app(&self, in_vote: &[&str]) -> App {
            let in_vote = in_vote.iter().map(|it| (*it).into()).collect();
            let mut app = App::new();
            app.insert_resource(Files::new(&self.0, in_vote))
                .init_resource::<Atlas>()
                .init_resource::<Map>()
                .init_resource::<MapTrouble>()
                .add_systems(Update, follow_files);
            app
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// One that can be told apart by its number.
    fn own(number: i32) -> String {
        map::FOR_TESTS.replacen("middle = [", &format!("middle = [{number}.5, 0, 0] # ["), 1)
    }

    fn on(app: &App) -> (&str, f32) {
        let world = app.world();
        let name = &world.resource::<Atlas>().playing().label.name;
        (name, world.resource::<Map>().middle.x)
    }

    fn vote(app: &App) -> Vec<String> {
        let atlas = app.world().resource::<Atlas>();
        (atlas.maps().filter(|it| it.1))
            .map(|(it, _)| it.label.name.clone())
            .collect()
    }

    fn trouble(app: &App) -> &str {
        &app.world().resource::<MapTrouble>().0
    }

    const COMES_WITH_IT: [&str; 6] = [
        "arch",
        "slingshot",
        "leviathan",
        "shoal",
        "two_worlds",
        "perigee",
    ];

    #[test]
    fn every_map_can_be_played_and_told_apart() {
        let maps = built_in();
        assert_eq!(COMES_WITH_IT.map(Some), BUILT_IN.map(|it| Some(it.0)));
        for (i, listed) in maps.iter().enumerate() {
            let enough = listed.map.starts.len() >= crate::host::MOST_PLAYERS;
            assert!(enough, "{:?}", listed.label);
            for other in &maps[..i] {
                assert_ne!(other.label.title, listed.label.title);
                assert_ne!(other.map, listed.map);
            }
        }
        let titles: Vec<&str> = maps.iter().map(|it| &*it.label.title).collect();
        let expected = [
            "Arch",
            "Slingshot",
            "Leviathan",
            "Shoal",
            "Two Worlds",
            "Perigee",
        ];
        assert_eq!(titles, expected);
    }

    #[test]
    fn names_are_safe_in_files_and_titles_everywhere() {
        assert_eq!(name("Two Worlds").as_deref(), Some("two_worlds"));
        assert_eq!(name("my-map2").as_deref(), Some("my_map2"));
        for bad in ["", "..", "a/b", "a.b", "é", "a\"b", &"a".repeat(33)] {
            assert_eq!(name(bad), None, "{bad}");
        }
        let title = Label::new("x", Some("  \"The\n<Pit>\\ ")).title;
        assert_eq!(&*title, "The Pit");
        assert_eq!(&*Label::new("deep_pit", Some("\"\"")).title, "Deep Pit");
        // From a stranger's server too.
        let mut buffer = [0; 200];
        let sent = postcard::to_slice(&"<b>\u{202e}Hi\"".repeat(5), &mut buffer).unwrap();
        let title: Title = postcard::from_bytes(sent).unwrap();
        assert!(
            !title.contains(['<', '"', '\u{202e}']) && title.len() <= 20,
            "{title}"
        );
    }

    #[test]
    fn a_file_in_the_folder_is_a_map() {
        let folder = Folder::new("map-folder");
        folder.write(
            "settings/maps/deep_pit.toml",
            &format!("title = \"The Pit\" # deep\nauthor = \"Ana\"\n{}", own(1)),
        );
        folder.write("settings/maps/another-one.toml", &own(2));
        folder.write("settings/maps/shoal.toml", &own(3));
        folder.write("settings/maps/notes.txt", "not a map");
        folder.write("settings/maps/.deep_pit.toml", "being edited");
        let mut app = folder.app(&[]);
        app.update();
        assert_eq!(trouble(&app), "");
        assert_eq!(
            on(&app).0,
            "arch",
            "the order stays, with new ones at the end"
        );
        assert_eq!(vote(&app)[..COMES_WITH_IT.len()], COMES_WITH_IT);
        assert_eq!(
            vote(&app)[COMES_WITH_IT.len()..],
            ["another_one", "deep_pit"]
        );
        let atlas = app.world().resource::<Atlas>();
        let find = |name| &atlas.maps[atlas.position(name).unwrap()];
        assert_eq!(&*find("deep_pit").label.title, "The Pit");
        assert_eq!(find("deep_pit").author.as_deref(), Some("Ana"));
        assert_eq!(&*find("another_one").label.title, "Another One");
        assert_eq!(find("shoal").map.middle.x, 3.5, "instead of the game's own");
    }

    #[test]
    fn the_first_map_can_come_from_three_files() {
        let folder = Folder::new("first-map");
        folder.write("map.toml", &own(1));
        let first = |folder: &Folder| {
            let mut app = folder.app(&[]);
            app.update();
            let (name, x) = on(&app);
            (name.to_owned(), x)
        };
        assert_eq!(first(&folder), ("arch".into(), 1.5));
        folder.write("settings/map.toml", &own(2));
        assert_eq!(first(&folder), ("arch".into(), 2.5));
        folder.write("settings/maps/arch.toml", &own(3));
        assert_eq!(first(&folder), ("arch".into(), 3.5));
    }

    #[test]
    fn without_files_everything_stays_as_it_is() {
        let folder = Folder::new("no-maps");
        let mut app = folder.app(&[]);
        app.world_mut().resource_mut::<Map>().middle.x = 77.0;
        app.update();
        assert_eq!(on(&app), ("arch", 77.0));
    }

    #[test]
    fn the_setting_says_what_people_vote_for() {
        let folder = Folder::new("map-order");
        folder.write("settings/maps/pit.toml", &own(1));
        let mut app = folder.app(&["pit", "nowhere", "shoal"]);
        app.update();
        assert_eq!(on(&app), ("pit", 1.5), "the first one of them");
        assert_eq!(vote(&app), ["pit", "shoal"]);
        assert!(trouble(&app).contains("nowhere"), "{}", trouble(&app));
        // The others are still there for `map NAME`.
        let atlas = app.world().resource::<Atlas>();
        assert_eq!(atlas.maps().count(), COMES_WITH_IT.len() + 1);
        // When nothing in it exists, all of them count.
        let mut app = folder.app(&["nowhere"]);
        app.update();
        assert_eq!(vote(&app).len(), COMES_WITH_IT.len() + 1);
    }

    #[test]
    fn mistakes_leave_out_only_that_map_and_say_where_they_are() {
        let folder = Folder::new("bad-maps");
        let good = format!("title = \"Pit\"\n{}", own(1));
        folder.write("settings/maps/pit.toml", &good);
        folder.write(
            "settings/maps/typo.toml",
            &good.replacen("starts =", "start =", 1),
        );
        folder.write(
            "settings/maps/title.toml",
            &good.replacen("\"Pit\"", "5", 1),
        );
        folder.write("settings/maps/q?.toml", &good);
        folder.write("settings/maps/leviathan.toml", "nonsense");
        let mut app = folder.app(&[]);
        app.update();
        assert_eq!(vote(&app)[COMES_WITH_IT.len()..], ["pit"]);
        let text = trouble(&app);
        assert_eq!(
            text.matches("Can't use settings/maps/").count(),
            4,
            "{text}"
        );
        for part in [
            "typo.toml, leaving it out",
            "unknown field `start`",
            "q?.toml: The name",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(text.contains("leviathan.toml, using the one that comes with the game"));
        // The line it's in, though the title isn't part of what is read there.
        let line = 1 + good
            .lines()
            .position(|it| it.starts_with("starts ="))
            .unwrap();
        assert!(text.contains(&format!("line {line}, column 1")), "{text}");
        assert!(text.contains("line 1, column 9"), "{text}");
    }

    #[test]
    fn saving_a_map_goes_there_but_a_new_one_waits() {
        let folder = Folder::new("saved-maps");
        folder.write("settings/maps/pit.toml", &own(1));
        let mut app = folder.app(&[]);
        app.update();
        assert_eq!(on(&app).0, "arch");
        folder.write("settings/maps/new.toml", &own(2));
        app.update();
        assert_eq!(on(&app).0, "arch", "a match goes on");
        assert!(vote(&app).contains(&"new".to_owned()));
        folder.write("settings/maps/pit.toml", &own(30));
        app.update();
        assert_eq!(on(&app), ("pit", 30.5));
        assert!(std::mem::take(
            &mut app.world_mut().resource_mut::<Atlas>().everyone_moves
        ));
        // The one that's on changes under everyone's feet.
        folder.write("settings/maps/pit.toml", &own(400));
        app.update();
        assert_eq!(on(&app), ("pit", 400.5));
        assert!(!app.world().resource::<Atlas>().everyone_moves);
        // The same files again, but newer.
        folder.write("settings/maps/shoal.toml", BUILT_IN[3].1);
        let new = fs::File::open(folder.0.join("settings/maps/new.toml")).unwrap();
        new.set_modified(SystemTime::now() + std::time::Duration::from_secs(9))
            .unwrap();
        app.update();
        assert_eq!(on(&app), ("pit", 400.5), "nothing is different");
        // With a mistake, or without the file, it stays on.
        folder.write("settings/maps/pit.toml", "nonsense");
        app.update();
        assert_eq!(on(&app), ("pit", 400.5));
        assert!(trouble(&app).contains("keeping it as it was"));
        fs::remove_file(folder.0.join("settings/maps/pit.toml")).unwrap();
        app.update();
        assert_eq!((on(&app), trouble(&app)), (("pit", 400.5), ""));
        assert!(!vote(&app).contains(&"pit".to_owned()));
        // In practice, there's nobody to disturb.
        app.world_mut().spawn(Practice);
        folder.write("settings/maps/third.toml", &own(5));
        app.update();
        assert_eq!(on(&app), ("third", 5.5));
    }

    #[test]
    fn reading_again_stays_on_the_same_map() {
        let folder = Folder::new("read-again");
        folder.write("settings/maps/pit.toml", &own(1));
        folder.write("settings/maps/bad.toml", "nonsense");
        let mut app = folder.app(&[]);
        app.update();
        let answer = reload(app.world_mut());
        assert_eq!(on(&app).0, "arch");
        assert!(
            answer.starts_with("Read 1 map file.\nCan't use"),
            "{answer}"
        );
    }

    #[test]
    fn a_map_comes_back_as_it_was() {
        let mut own = Map::default();
        own.middle.x += 1.0;
        let (mut atlas, mut map) = (Atlas::default(), own.clone());
        atlas.switch(1, &mut map);
        assert_eq!(map, built_in()[1].map);
        atlas.switch(4, &mut map);
        assert_eq!(map, built_in()[4].map);
        atlas.switch(0, &mut map);
        assert_eq!(map, own);
        assert!(atlas.everyone_moves);
    }

    #[test]
    fn with_many_maps_people_pick_from_the_next_ones() {
        let mut atlas = Atlas::default();
        let mut map = Map::default();
        let names = |atlas: &Atlas, most| -> Vec<String> {
            (atlas.choices(most, 2).into_iter())
                .map(|it| it.label.name.clone())
                .collect()
        };
        assert_eq!(names(&atlas, 9), COMES_WITH_IT);
        assert_eq!(names(&atlas, 3), ["slingshot", "leviathan", "shoal"]);
        atlas.switch(3, &mut map);
        assert_eq!(names(&atlas, 3), ["arch", "two_worlds", "perigee"]);
        assert_eq!(atlas.next_in_turn(2), 4);
        // From one that nobody votes for, it starts over.
        atlas.in_vote = 2;
        assert_eq!(atlas.next_in_turn(2), 0);
        assert_eq!(names(&atlas, 9), ["arch", "slingshot"]);
    }

    #[test]
    fn nobody_votes_for_a_map_that_is_too_small_for_them() {
        let mut atlas = Atlas::default();
        let mut map = Map::default();
        let duel = atlas.position("perigee").unwrap();
        assert_eq!(atlas.maps[duel].places(), 2);
        let names = |maps: Vec<&Listed>| -> Vec<String> {
            maps.into_iter().map(|it| it.label.name.clone()).collect()
        };
        let has_it = |maps: Vec<&Listed>| names(maps).contains(&"perigee".to_owned());
        assert!(has_it(atlas.choices(9, 1)) && has_it(atlas.choices(9, 2)));
        assert!(!has_it(atlas.choices(9, 3)));
        atlas.switch(duel - 1, &mut map);
        assert_eq!((atlas.next_in_turn(2), atlas.next_in_turn(3)), (duel, 0));
        // During a match, the map that's on is always there, to stay, also when someone else
        // came to a duel.
        atlas.switch(duel, &mut map);
        assert!(has_it(atlas.choices_to_leave(9, 3)));
        assert_eq!(names(atlas.choices_to_leave(2, 2)), ["arch", "perigee"]);
        // Better a map that's too small than none.
        atlas.maps.iter_mut().for_each(|it| it.players = Some(2));
        assert_eq!(atlas.choices(9, 5).len(), atlas.maps.len());
    }

    #[test]
    fn a_map_can_say_for_how_many_it_is() {
        let read = |line: &str| Listed::read("pit", &format!("{line}\n{}", own(1)));
        assert_eq!(read("").unwrap().places(), MOST_PLAYERS);
        assert_eq!(read("players = 2").unwrap().places(), 2);
        for wrong in ["1", "9", "\"two\"", "-2"] {
            let problem = read(&format!("players = {wrong}")).unwrap_err();
            assert!(problem.contains("players"), "{problem}");
        }
    }
}
