//! Logging. Use `info!`, `warn!` and friends anywhere.
//!
//! Desktop runs print to the terminal and write one file per run in `logs/`.
//! Browser runs log to the browser console. `RUST_LOG` changes how much is logged,
//! for example `RUST_LOG=info,orbifrag=debug`.

use bevy::{log::LogPlugin, prelude::*};

pub fn log_plugin() -> LogPlugin {
    LogPlugin {
        #[cfg(not(target_family = "wasm"))]
        custom_layer: layers,
        ..default()
    }
}

/// The log file, and with the `profile` feature the time that every system takes.
#[cfg(not(target_family = "wasm"))]
fn layers(app: &mut App) -> Option<bevy::log::BoxedLayer> {
    let file = file::layer(app);
    #[cfg(feature = "profile")]
    {
        use bevy::log::tracing_subscriber::Layer;
        Some(Box::new(Layer::and_then(file, crate::profiler::layer())))
    }
    #[cfg(not(feature = "profile"))]
    file
}

pub fn plugin(_app: &mut App) {
    #[cfg(not(target_family = "wasm"))]
    file::log_panics();
    info!(
        "Orbifrag {} ({} build)",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "dev"
        } else {
            "release"
        }
    );
}

#[cfg(not(target_family = "wasm"))]
mod file {
    use std::{fs, io, path::Path, sync::Mutex};

    use bevy::{
        log::{
            BoxedLayer,
            tracing_subscriber::fmt::{
                Layer,
                format::Writer,
                time::{FormatTime, SystemTime},
            },
        },
        prelude::*,
    };

    const FOLDER: &str = "logs";
    const KEEP: usize = 20;

    /// Writes straight to the file, so a crash can't lose the lines that explain it.
    pub fn layer(_app: &mut App) -> Option<BoxedLayer> {
        match create_file(Path::new(FOLDER)) {
            Ok(file) => Some(Box::new(
                Layer::default()
                    .with_ansi(false)
                    .with_writer(Mutex::new(file)),
            )),
            Err(error) => {
                // Logging isn't running yet, so this is the only way to say it.
                eprintln!("Not writing a log file: can't create one in {FOLDER}/: {error}");
                None
            }
        }
    }

    fn create_file(folder: &Path) -> io::Result<fs::File> {
        fs::create_dir_all(folder)?;
        remove_old(folder, KEEP - 1)?;
        // The process id keeps two copies started together apart.
        let name = format!("{}_{}.log", start_time(), std::process::id());
        fs::File::create(folder.join(name))
    }

    /// Like `2026-12-19T05-20-51`, in UTC. Sorts by age and is safe in file names.
    fn start_time() -> String {
        let mut time = String::new();
        if SystemTime.format_time(&mut Writer::new(&mut time)).is_err() {
            return "unknown-time".into();
        }
        time.truncate("2026-12-19T05:20:51".len());
        time.replace(':', "-")
    }

    pub(super) fn remove_old(folder: &Path, keep: usize) -> io::Result<()> {
        let mut logs: Vec<_> = fs::read_dir(folder)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
            .collect();
        logs.sort();
        for old in logs.iter().rev().skip(keep) {
            fs::remove_file(old)?;
        }
        Ok(())
    }

    /// Crash messages normally go only to the terminal. Put them in the log too.
    pub fn log_panics() {
        let print_to_terminal = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let trace = std::backtrace::Backtrace::force_capture();
            error!("CRASH: {panic}\n{trace}");
            print_to_terminal(panic);
        }));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_newest_logs_are_kept_and_other_files_are_left_alone() {
        let folder = std::env::temp_dir().join(format!("orbifrag-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["1.log", "2.log", "3.log", "notes.txt"] {
            std::fs::write(folder.join(name), "").unwrap();
        }

        super::file::remove_old(&folder, 2).unwrap();

        let mut left: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(left, ["2.log", "3.log", "notes.txt"]);
    }
}
