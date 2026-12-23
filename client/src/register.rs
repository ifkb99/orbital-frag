//! Tells the system that this game opens `orbifrag://` links, for this user only. It looks at
//! every start, as the game's folder may have moved. Only in versions people download: a game
//! built at home would take the links away from those.
//!
//! Macs only give links to a real app, which the download isn't yet (`ROOMS.md`).

use std::path::Path;

use bevy::prelude::*;

use crate::{settings::LocalSettings, update::COMMIT};

/// Whether this one does it at all.
pub const OFFERED: bool = COMMIT.is_some() && cfg!(any(target_os = "linux", target_os = "windows"));

pub fn plugin(app: &mut App) {
    if OFFERED {
        app.add_systems(Update, follow_the_setting);
    }
}

fn follow_the_setting(settings: Res<LocalSettings>, mut last: Local<Option<bool>>) {
    let wanted = settings.links;
    if *last == Some(wanted) {
        return;
    }
    *last = Some(wanted);
    // Other programs may have to run for it.
    std::thread::spawn(move || {
        let done = match wanted {
            true => std::env::current_exe()
                .map_err(|error| error.to_string())
                .and_then(|program| system::register(&program)),
            false => system::forget(),
        };
        match done {
            Ok(true) if wanted => info!("Links to matches now open in this game"),
            Ok(true) => info!("Links to matches no longer open in this game"),
            Ok(false) => {}
            Err(problem) => warn!("Can't change what opens links to matches: {problem}"),
        }
    });
}

/// Each says whether it had to change anything.
#[cfg(target_os = "linux")]
mod system {
    use std::{fs, path::PathBuf, process::Command};

    use super::*;

    const FILE: &str = "orbifrag-link.desktop";

    fn folder() -> Result<PathBuf, String> {
        let data = dirs::data_dir().ok_or("this system has no place for it")?;
        Ok(data.join("applications"))
    }

    pub fn register(program: &Path) -> Result<bool, String> {
        let entry = desktop_entry(program).ok_or("the game's folder has a strange name")?;
        let folder = folder()?;
        let file = folder.join(FILE);
        if fs::read_to_string(&file).is_ok_and(|now| now == entry) {
            return Ok(false);
        }
        fs::create_dir_all(&folder)
            .and_then(|()| fs::write(&file, entry))
            .map_err(|error| format!("{}: {error}", file.display()))?;
        tell(&folder);
        Ok(true)
    }

    pub fn forget() -> Result<bool, String> {
        let folder = folder()?;
        let file = folder.join(FILE);
        if !file.exists() {
            return Ok(false);
        }
        fs::remove_file(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        tell(&folder);
        Ok(true)
    }

    /// Most desktops look things up in a list that this program makes. Those without it read the
    /// files themselves.
    fn tell(folder: &Path) {
        let made = Command::new("update-desktop-database").arg(folder).output();
        if let Err(error) = made {
            info!("Can't run update-desktop-database: {error}");
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use windows_registry::{CURRENT_USER, Result};

    use super::*;

    const KEY: &str = r"Software\Classes\orbifrag";

    pub fn register(program: &Path) -> std::result::Result<bool, String> {
        let command = windows_command(program).ok_or("the game's folder has a strange name")?;
        let now = CURRENT_USER
            .open(format!(r"{KEY}\shell\open\command"))
            .and_then(|key| key.get_string(""));
        if now.is_ok_and(|now| now == command) {
            return Ok(false);
        }
        write(&command).map_err(|error| error.to_string())?;
        Ok(true)
    }

    fn write(command: &str) -> Result<()> {
        let key = CURRENT_USER.create(KEY)?;
        key.set_string("", "URL:Orbifrag")?;
        // This makes it a kind of link instead of a kind of file.
        key.set_string("URL Protocol", "")?;
        key.create(r"shell\open\command")?.set_string("", command)
    }

    pub fn forget() -> std::result::Result<bool, String> {
        if CURRENT_USER.open(KEY).is_err() {
            return Ok(false);
        }
        CURRENT_USER
            .remove_tree(KEY)
            .map_err(|error| error.to_string())?;
        Ok(true)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod system {
    use super::*;

    pub fn register(_: &Path) -> Result<bool, String> {
        Ok(false)
    }

    pub fn forget() -> Result<bool, String> {
        Ok(false)
    }
}

/// The file that makes the game open links on Linux. None if its name can't be written there.
#[cfg(any(target_os = "linux", test))]
fn desktop_entry(program: &Path) -> Option<String> {
    let path = program
        .to_str()
        .filter(|it| !it.contains(char::is_control))?;
    // First for the command, as in quotes, where % means something. Then for the file, where a
    // backslash does.
    let mut quoted = String::new();
    for letter in path.chars() {
        match letter {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', letter]),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(letter),
        }
    }
    // Only if it needs them: without a big desktop, `xdg-open` takes the quotes for a part of the
    // name. It can't start anything from a folder with a space.
    let plain = |it: char| it.is_alphanumeric() || "/._-+".contains(it);
    if !path.chars().all(plain) {
        quoted = format!("\"{quoted}\"");
    }
    let in_file = |text: &str| text.replace('\\', r"\\");
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Orbifrag\n\
         Comment=Opens links to matches. The game writes this file, and its settings turn it off.\n\
         TryExec={}\n\
         Exec={} open %u\n\
         MimeType=x-scheme-handler/orbifrag;\n\
         NoDisplay=true\n\
         Terminal=false\n",
        in_file(path),
        in_file(&quoted)
    ))
}

/// What Windows runs for a link. Names of files can't have quotes there.
#[cfg(any(target_os = "windows", test))]
fn windows_command(program: &Path) -> Option<String> {
    let path = program.to_str().filter(|it| !it.contains('"'))?;
    Some(format!("\"{path}\" open \"%1\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_folder_works() {
        let entry = |path: &str| desktop_entry(Path::new(path)).unwrap();
        let usual = entry("/home/ana/orbifrag/orbifrag");
        assert!(usual.contains("\nExec=/home/ana/orbifrag/orbifrag open %u\n"));
        assert!(usual.contains("\nMimeType=x-scheme-handler/orbifrag;\n"));
        let strange = entry(r#"/tmp/100% "my" $games\new/orbifrag"#);
        assert!(
            strange.contains(
                r#"
Exec="/tmp/100%% \\"my\\" \\$games\\\\new/orbifrag" open %u
"#
            ),
            "{strange}"
        );
        assert!(strange.contains("\nTryExec=/tmp/100% \"my\" $games\\\\new/orbifrag\n"));
        assert_eq!(desktop_entry(Path::new("/tmp/two\nlines")), None);
        assert_eq!(
            windows_command(Path::new(r"C:\My Games\orbifrag.exe")).unwrap(),
            r#""C:\My Games\orbifrag.exe" open "%1""#
        );
    }
}
