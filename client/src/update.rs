//! Newer versions. Each time the menu opens, it looks for one, and offers it when there is.
//! A desktop version downloads it, puts it in place of itself and starts again. A browser
//! loads the page again.
//!
//! Only builds that GitHub made know which commit they are, so a game built at home never
//! looks, and never replaces itself.

use bevy::prelude::*;

use crate::play::Mode;

/// The commit this was built from, if GitHub built it.
pub const COMMIT: Option<&str> = match option_env!("ORBIFRAG_COMMIT") {
    Some(commit) if !commit.is_empty() => Some(commit),
    _ => None,
};

/// Where the downloads are. The release always has the newest ones.
#[cfg(not(target_family = "wasm"))]
const RELEASE: &str = "https://github.com/ifkb99/orbital-frag/releases/download/newest/";
/// The page with the downloads, for when updating here doesn't work.
#[cfg(not(target_family = "wasm"))]
const DOWNLOADS: &str = "https://github.com/ifkb99/orbital-frag/releases/tag/newest";

pub fn plugin(app: &mut App) {
    app.init_resource::<Updates>()
        .add_systems(Update, (look_when_the_menu_opens, follow_up));
    #[cfg(not(target_family = "wasm"))]
    app.add_systems(Startup, desktop::tidy_up);
}

/// What the menu shows about updates.
#[derive(Resource, Default)]
pub struct Updates {
    looking: Option<Job<Option<Newest>>>,
    installing: Option<Job<Result<std::path::PathBuf, String>>>,
    /// A newer version than this one.
    pub newest: Option<Newest>,
    /// What went wrong while installing it.
    pub trouble: String,
    /// Look again, as a server has another version.
    pub look_again: bool,
    /// The link that only a newer version can follow.
    #[cfg(not(target_family = "wasm"))]
    pub then_join: Option<String>,
}

impl Updates {
    pub fn installing(&self) -> bool {
        self.installing.is_some()
    }

    /// Gets the newest version and starts it. A browser only needs the page loaded again.
    pub fn install(&mut self) {
        let Some(newest) = self.newest.clone() else {
            return;
        };
        if self.installing.is_some() {
            return;
        }
        self.trouble.clear();
        #[cfg(not(target_family = "wasm"))]
        {
            self.installing = Some(std::thread::spawn(move || desktop::install(&newest)));
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = newest;
            if let Some(window) = web_sys::window() {
                let _ = window.location().reload();
            }
        }
    }
}

/// What a desktop version needs to download it, or a browser's commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Newest {
    pub commit: String,
    #[cfg(not(target_family = "wasm"))]
    download: Download,
}

/// Something that runs while the game goes on.
#[cfg(not(target_family = "wasm"))]
pub type Job<T> = std::thread::JoinHandle<T>;
#[cfg(target_family = "wasm")]
pub type Job<T> = bevy::tasks::Task<T>;

/// What the job came up with, once it's done.
pub fn finished<T>(job: &mut Option<Job<T>>) -> Option<T> {
    #[cfg(not(target_family = "wasm"))]
    {
        if !job.as_ref()?.is_finished() {
            return None;
        }
        job.take()?.join().ok()
    }
    #[cfg(target_family = "wasm")]
    {
        let done = bevy::tasks::futures::check_ready(job.as_mut()?)?;
        *job = None;
        Some(done)
    }
}

fn look_when_the_menu_opens(mode: Res<Mode>, mut updates: ResMut<Updates>) {
    let opened = mode.is_changed() && *mode == Mode::Menu;
    if !(opened || updates.look_again)
        || COMMIT.is_none()
        || updates.looking.is_some()
        || updates.installing()
    {
        return;
    }
    updates.look_again = false;
    #[cfg(not(target_family = "wasm"))]
    {
        updates.looking = Some(std::thread::spawn(|| {
            desktop::newest()
                .inspect_err(|problem| info!("Can't tell if there's a new version: {problem}"))
                .ok()
        }));
    }
    #[cfg(target_family = "wasm")]
    {
        updates.looking = Some(bevy::tasks::IoTaskPool::get().spawn(async {
            let commit = crate::web_page::newest_version().await?;
            Some(Newest { commit })
        }));
    }
}

fn follow_up(mut updates: ResMut<Updates>, mut exit: MessageWriter<AppExit>) {
    // Silently when it can't tell: without the internet, or on a LAN, there's nothing to
    // say. Nor to forget about a version it found before.
    if let Some(Some(found)) = finished(&mut updates.looking) {
        updates.newest = (Some(found.commit.as_str()) != COMMIT).then_some(found);
        if let Some(newest) = &updates.newest {
            info!("A new version is out: {}", newest.commit);
        }
    }
    match finished(&mut updates.installing) {
        None => {}
        Some(Ok(program)) => {
            #[cfg(not(target_family = "wasm"))]
            match desktop::start(&program, updates.then_join.as_deref()) {
                Ok(()) => {
                    exit.write(AppExit::Success);
                }
                Err(problem) => {
                    updates.trouble =
                        format!("The new version is there, but didn't start: {problem}")
                }
            }
            #[cfg(target_family = "wasm")]
            let _ = (program, &mut exit);
        }
        Some(Err(problem)) => {
            warn!("Can't update: {problem}");
            updates.trouble = problem;
        }
    }
}

/// What the release says about the newest version.
#[cfg_attr(target_family = "wasm", expect(dead_code))]
#[derive(serde::Deserialize)]
struct Manifest {
    commit: String,
    /// By operating system, as Rust names them.
    downloads: std::collections::HashMap<String, Download>,
}

#[cfg_attr(target_family = "wasm", expect(dead_code))]
#[derive(serde::Deserialize, Clone, Debug, PartialEq)]
struct Download {
    file: String,
    sha256: String,
}

/// The program's own name, in the downloads.
#[cfg(not(target_family = "wasm"))]
const PROGRAM: &str = if cfg!(windows) {
    "orbifrag.exe"
} else {
    "orbifrag"
};

#[cfg(not(target_family = "wasm"))]
pub(crate) mod desktop {
    use std::{
        collections::HashMap,
        env, fs,
        io::Read,
        path::{Path, PathBuf},
        process::Command,
        time::Duration,
    };

    use orbifrag_core::{
        config::{self, ServerOnly},
        maps::FIRST_MAP_FILES,
        tuning::Tuning,
    };
    use sha2::{Digest, Sha256};

    use bevy::log::info;

    use super::{Download, Manifest, Newest, PROGRAM, RELEASE};
    use crate::command_line::{again, joining};

    /// More than any download could be, so that a mistake can't fill the disk.
    const LARGEST: u64 = 500 * 1024 * 1024;
    /// Where Windows can't let go of the running program, it waits here until the next start.
    const OLD: &str = "orbifrag.old.exe";

    // Without post-quantum key exchange, which public downloads don't need. Its
    // replacement is a second cryptography library in C, for this alone.
    #[expect(deprecated)]
    pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
        let ring = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(ring);
        ureq::Agent::config_builder()
            .tls_config(tls.build())
            .timeout_global(Some(timeout))
            .user_agent(concat!("orbifrag/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }

    /// What the release has for this operating system.
    pub fn newest() -> Result<Newest, String> {
        let text = agent(Duration::from_secs(15))
            .get(format!("{RELEASE}version.toml"))
            .call()
            .map_err(|error| error.to_string())?
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_string()
            .map_err(|error| error.to_string())?;
        read_manifest(&text, env::consts::OS)
    }

    pub(super) fn read_manifest(text: &str, os: &str) -> Result<Newest, String> {
        let manifest: Manifest = toml::from_str(text).map_err(|error| error.to_string())?;
        let download = (manifest.downloads.get(os).cloned())
            .ok_or_else(|| format!("there's no download for {os}"))?;
        Ok(Newest {
            commit: manifest.commit,
            download,
        })
    }

    /// Downloads the newest version and puts it in place of this one. Gives back the
    /// program to start.
    pub fn install(newest: &Newest) -> Result<PathBuf, String> {
        // Before it's replaced: Linux then gives the name a " (deleted)".
        let program = env::current_exe().map_err(|error| error.to_string())?;
        let folder = program.parent().ok_or("the game isn't in a folder")?;
        let Download { file, sha256 } = &newest.download;
        info!("Downloading {file}");
        let archive = agent(Duration::from_secs(600))
            .get(format!("{RELEASE}{file}"))
            .call()
            .map_err(|error| format!("Can't download it: {error}"))?
            .body_mut()
            .with_config()
            .limit(LARGEST)
            .read_to_vec()
            .map_err(|error| format!("Can't download it: {error}"))?;
        check(&archive, sha256)?;
        let files =
            unpack(&archive).map_err(|error| format!("The download is damaged: {error}"))?;
        put_in_place(folder, &program, &files).map_err(|error| {
            format!(
                "Can't write to {}: {error}. Download it from {} instead.",
                folder.display(),
                super::DOWNLOADS
            )
        })?;
        info!("Updated to {}", newest.commit);
        Ok(program)
    }

    /// Whether it's what the release said it would be.
    pub(super) fn check(archive: &[u8], sha256: &str) -> Result<(), String> {
        let found = Sha256::digest(archive)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if found.eq_ignore_ascii_case(sha256.trim()) {
            Ok(())
        } else {
            // While a new version is being put up.
            Err("The download isn't what it should be. Try again in a few minutes.".into())
        }
    }

    /// Every file in the archive, by name, without the folder they're in. Windows gets a
    /// zip, and Linux a tar.gz.
    pub(super) fn unpack(archive: &[u8]) -> std::io::Result<HashMap<String, Vec<u8>>> {
        if archive.starts_with(b"PK") {
            unpack_zip(archive)
        } else {
            unpack_tar(archive)
        }
    }

    fn unpack_tar(archive: &[u8]) -> std::io::Result<HashMap<String, Vec<u8>>> {
        let mut files = HashMap::new();
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
        for entry in tar.entries()? {
            let mut entry = entry?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry.path()?.into_owned();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let name = name.to_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            files.insert(name, bytes);
        }
        Ok(files)
    }

    fn unpack_zip(archive: &[u8]) -> std::io::Result<HashMap<String, Vec<u8>>> {
        let mut files = HashMap::new();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index)?;
            if !entry.is_file() {
                continue;
            }
            let path = entry.name()?.into_owned();
            let Some(name) = Path::new(&path).file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let name = name.to_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes)?;
            files.insert(name, bytes);
        }
        Ok(files)
    }

    /// The new program in place of the old one, and the files next to it. What the player
    /// changed stays: settings they changed, and their own map.
    pub(super) fn put_in_place(
        folder: &Path,
        program: &Path,
        files: &HashMap<String, Vec<u8>>,
    ) -> std::io::Result<()> {
        let new = files.get(PROGRAM).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the download has no game in it",
            )
        })?;
        // Next to it, so that the move can't cross disks.
        let waiting = folder.join("orbifrag.update");
        fs::write(&waiting, new)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&waiting, fs::Permissions::from_mode(0o755))?;
            // The running game keeps the old file until it ends.
            fs::rename(&waiting, program)?;
        }
        #[cfg(windows)]
        move_aside(program, &waiting, &folder.join(OLD))?;
        if let Some(text) = files.get("HOW_TO_PLAY.txt") {
            fs::write(folder.join("HOW_TO_PLAY.txt"), text)?;
        }
        // The other one is the player's own.
        let [_, map] = FIRST_MAP_FILES;
        if let Some(new) = text(files.get(map)) {
            let path = folder.join(map);
            let own = fs::read_to_string(&path).ok();
            // Only if it's still the map that came with this version.
            if own.is_none_or(|own| same(&own, orbifrag_core::map::BUILT_IN)) {
                fs::write(&path, new)?;
            }
        }
        if let Some(new) = text(files.get(config::FILE)) {
            let path = folder.join(config::FILE);
            let merged = match fs::read_to_string(&path) {
                Ok(own) => keep_changed_settings(&own, &new),
                Err(_) => new,
            };
            fs::write(&path, merged)?;
        }
        Ok(())
    }

    /// Windows doesn't let anything replace a running program, but it can be moved.
    #[cfg(any(windows, test))]
    pub(super) fn move_aside(program: &Path, new: &Path, old: &Path) -> std::io::Result<()> {
        let _ = fs::remove_file(old);
        fs::rename(program, old)?;
        if let Err(error) = fs::rename(new, program) {
            let _ = fs::rename(old, program);
            return Err(error);
        }
        Ok(())
    }

    fn text(bytes: Option<&Vec<u8>>) -> Option<String> {
        String::from_utf8(bytes?.clone()).ok()
    }

    /// The same, whatever the line ends.
    fn same(a: &str, b: &str) -> bool {
        a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
    }

    /// The new settings file, with each value that the player changed in their own one.
    /// Whatever they left alone gets the new version's value.
    pub(super) fn keep_changed_settings(own: &str, new: &str) -> String {
        let Ok(own) = own.parse::<toml::Table>() else {
            return new.into();
        };
        let mut defaults = Tuning::default();
        let defaults: HashMap<_, _> = (defaults.settings().into_iter())
            .map(|setting| (setting.name, *setting.value))
            .chain((ServerOnly::default().settings()).map(|(name, value)| (name, *value as f32)))
            .collect();
        let changed = |name: &str| -> Option<f32> {
            let value = match own.get(name)? {
                toml::Value::Float(value) => *value as f32,
                toml::Value::Integer(value) => *value as f32,
                _ => return None,
            };
            (defaults.get(name) != Some(&value)).then_some(value)
        };
        new.split_inclusive('\n')
            .map(|line| {
                let name = line.split('=').next().unwrap_or_default().trim();
                let setting = line.contains('=') && !line.trim_start().starts_with('#');
                let end = &line[line.trim_end_matches(['\r', '\n']).len()..];
                // The only one that isn't a number.
                if setting
                    && name == config::MAPS
                    && let Some(value) = own.get(name)
                {
                    return format!("{name} = {value}{end}");
                }
                match changed(name).filter(|_| setting) {
                    Some(value) => format!("{name} = {value:?}{end}"),
                    None => line.into(),
                }
            })
            .collect()
    }

    /// The new version, with what this one was started with, or to follow this link.
    pub fn start(program: &Path, link: Option<&str>) -> std::io::Result<()> {
        let mut command = Command::new(program);
        match link {
            Some(link) => command.args(joining(env::args().skip(1), link)),
            None => command.args(again(env::args_os().skip(1))),
        };
        command.spawn()?;
        Ok(())
    }

    /// What's left from the last update.
    pub fn tidy_up() {
        let old = env::current_exe()
            .ok()
            .and_then(|program| Some(program.parent()?.join(OLD)));
        if let Some(old) = old.filter(|old| old.exists()) {
            let _ = fs::remove_file(old);
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::collections::HashMap;

    use orbifrag_core::config::{RoomLimits, ServerOnly};

    use super::desktop::*;
    use super::*;

    const MANIFEST: &str = r#"
commit = "abc123"

[downloads.linux]
file = "orbifrag-linux.tar.gz"
sha256 = "00ff"

[downloads.windows]
file = "orbifrag-windows.zip"
sha256 = "ff00"
"#;

    #[test]
    fn the_release_says_what_to_download_for_each_system() {
        let linux = read_manifest(MANIFEST, "linux").unwrap();
        assert_eq!(linux.commit, "abc123");
        assert_eq!(linux.download.file, "orbifrag-linux.tar.gz");
        assert_eq!(
            read_manifest(MANIFEST, "windows").unwrap().download.sha256,
            "ff00"
        );
        assert!(read_manifest(MANIFEST, "macos").is_err());
        assert!(read_manifest("not = [ toml", "linux").is_err());
    }

    #[test]
    fn a_download_must_be_what_the_release_said() {
        // sha256 of "abc"
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(check(b"abc", abc).is_ok());
        assert!(check(b"abc", &abc.to_uppercase()).is_ok());
        assert!(check(b"abd", abc).is_err());
        assert!(check(b"abc", "").is_err());
    }

    #[test]
    fn settings_the_player_changed_stay() {
        let mut tuning = orbifrag_core::tuning::Tuning::default();
        let own = orbifrag_core::config::write(&tuning, default())
            .replace("lives = 20.0", "lives = 5")
            .replace("rooms_max = 4", "rooms_max = 6")
            .replace("maps = []", "maps = [\n  'pit',\n  'shoal',\n]");
        // A new version: another default, and a new setting.
        tuning.gravity += 1.0;
        let new = orbifrag_core::config::write(
            &tuning,
            ServerOnly {
                rooms: RoomLimits { min: 2, max: 4 },
                record_matches: 1,
                maps: vec![],
            },
        )
        .replace("\nbots = ", "\n# A new one\nnew_setting = 3.0\n\nbots = ")
        .replace('\n', "\r\n");
        let merged = keep_changed_settings(&own, &new);
        assert!(merged.contains("\r\nlives = 5.0\r\n"), "{merged}");
        assert!(merged.contains(&format!("\r\ngravity = {:?}\r\n", tuning.gravity)));
        assert!(merged.contains("\r\nnew_setting = 3.0\r\n"));
        assert!(merged.contains("\r\nrooms_min = 2\r\nrooms_max = 6"));
        assert!(merged.contains("\r\nmaps = [\"pit\", \"shoal\"]\r\n"));
        assert_eq!(merged.lines().count(), new.lines().count());
        assert!(!merged.replace("\r\n", "").contains('\n'), "line ends stay");
        // Nothing to go by.
        assert_eq!(keep_changed_settings("[ broken", &new), new);
    }

    #[cfg(unix)]
    #[test]
    fn an_update_replaces_the_program_and_keeps_what_the_player_made() {
        let folder = std::env::temp_dir().join(format!("orbifrag-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("orbifrag");
        std::fs::write(&program, "old").unwrap();
        std::fs::write(folder.join("map.toml"), "my own map").unwrap();
        let file = |text: &str| text.as_bytes().to_vec();
        let mut archive = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut archive, flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            for (name, text) in [
                ("orbifrag/orbifrag", "new"),
                ("orbifrag/map.toml", "a new map"),
                ("orbifrag/HOW_TO_PLAY.txt", "how"),
                ("orbifrag/server.toml", "lives = 20.0\n"),
            ] {
                let mut header = tar::Header::new_gnu();
                header.set_size(text.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                tar.append_data(&mut header, name, text.as_bytes()).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap();
        }
        let files: HashMap<_, _> = unpack(&archive).unwrap();
        assert_eq!(files.get("orbifrag"), Some(&file("new")));
        put_in_place(&folder, &program, &files).unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(read("orbifrag"), "new");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(read("map.toml"), "my own map");
        assert_eq!(read("HOW_TO_PLAY.txt"), "how");
        assert_eq!(read("server.toml"), "lives = 20.0\n");
        assert!(!folder.join("orbifrag.update").exists());

        // The map that came with the game is replaced.
        std::fs::write(folder.join("map.toml"), orbifrag_core::map::BUILT_IN).unwrap();
        put_in_place(&folder, &program, &files).unwrap();
        assert_eq!(read("map.toml"), "a new map");

        // Without a program in it, nothing changes.
        let mut empty = files.clone();
        empty.remove("orbifrag");
        std::fs::write(&program, "old").unwrap();
        assert!(put_in_place(&folder, &program, &empty).is_err());
        assert_eq!(read("orbifrag"), "old");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_windows_download_unpacks_and_takes_the_place_of_the_running_program() {
        use std::io::Write;
        let mut archive = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut archive);
            let options = zip::write::SimpleFileOptions::default();
            zip.add_directory("orbifrag/", options).unwrap();
            for (name, text) in [
                ("orbifrag/orbifrag.exe", "new"),
                ("orbifrag/map.toml", "map"),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        let files = unpack(archive.get_ref()).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files["orbifrag.exe"], b"new");

        let folder = std::env::temp_dir().join(format!("orbifrag-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let [program, new, old] =
            ["orbifrag.exe", "orbifrag.update", "orbifrag.old.exe"].map(|name| folder.join(name));
        std::fs::write(&program, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        // Left from the last time.
        std::fs::write(&old, "older").unwrap();
        move_aside(&program, &new, &old).unwrap();
        let read = |path| std::fs::read_to_string(path).unwrap();
        assert_eq!((read(&program), read(&old)), ("new".into(), "old".into()));
        assert!(!new.exists());
        // When the new one can't be moved in, the old one goes back.
        assert!(move_aside(&program, &folder.join("missing"), &old).is_err());
        assert_eq!(read(&program), "new");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The defaults are what each setting is compared to, to tell what the player changed.
    #[test]
    fn the_shipped_settings_are_the_defaults() {
        let shipped = include_str!("../../server.toml")
            .parse::<toml::Table>()
            .unwrap();
        let mut tuning = orbifrag_core::tuning::Tuning::default();
        for setting in tuning.settings() {
            let value = shipped[setting.name].as_float().map(|value| value as f32);
            assert_eq!(value, Some(*setting.value), "{}", setting.name);
        }
    }

    /// Against the real release, which needs the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_release_can_be_read() {
        let newest = desktop::newest().unwrap();
        assert_eq!(newest.commit.len(), 40, "{newest:?}");
    }
}
