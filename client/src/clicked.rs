//! Links that someone clicks on a website: `orbifrag://orbifrag.nyaaa.fun/?room=vesta`. The
//! system starts the game with them (`register.rs`), as `orbifrag open LINK`. If the game
//! already runs, that second one passes the link on and quits.
//!
//! Any website can use such a link. So nothing in it is trusted but a website's name and a room,
//! and unless it's our own server and nobody is playing, the player is asked first. Until then,
//! that website hears nothing from us.

use std::{
    fs::{self, File},
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use bevy_egui::{
    EguiContexts, EguiPrimaryContextPass,
    egui::{self, Align2, Color32, RichText},
};
use orbifrag_core::net::{ConnectionStatus, DEFAULT_PORT};

use crate::{
    input::{is_captured, set_captured},
    link::{Link, Place},
    menu::{self, Going, WIDTH, button},
    play::{Mode, Switch},
    rooms::title,
    settings::storage,
};

/// Locked by the game that runs. The system unlocks it when that ends, however it ends.
const RUNNING: &str = "running.lock";
/// Where a second one leaves its link for it.
const LETTER: &str = "clicked.txt";

/// How long the second one waits for the first to take its link, which may only just be starting,
/// on a slow computer. If it hangs, the second goes on by itself.
const PATIENCE: Duration = Duration::from_secs(15);

/// Older letters are from someone who couldn't clean up.
const FRESH: Duration = Duration::from_secs(30);

/// A link that nobody has answered yet.
#[derive(Resource)]
struct Clicked {
    link: Link,
    /// Whether the player sees the question.
    asked: bool,
}

/// The first game that runs gets the links, and has the lock for it. The others wait for theirs.
#[derive(Resource)]
struct Turn(Option<File>);

/// What a game finds when it starts.
pub enum Arrival {
    /// The one that runs already has taken the link.
    Done,
    Start(ClickedPlugin),
}

pub struct ClickedPlugin {
    link: Option<Link>,
    lock: Mutex<Option<File>>,
}

/// Before the game takes any time to start, so that a second click finds it.
pub fn arrive(link: Option<Link>) -> Arrival {
    let folder = storage::folder();
    let lock = folder.as_deref().and_then(lock);
    if lock.is_none()
        && let (Some(folder), Some(link)) = (&folder, &link)
        && hand_over(folder, link, PATIENCE)
    {
        return Arrival::Done;
    }
    Arrival::Start(ClickedPlugin {
        link,
        lock: Mutex::new(lock),
    })
}

impl Plugin for ClickedPlugin {
    fn build(&self, app: &mut App) {
        let lock = self.lock.lock().ok().and_then(|mut it| it.take());
        app.insert_resource(Turn(lock))
            .add_systems(Update, (listen, answer).chain())
            .configure_sets(
                EguiPrimaryContextPass,
                menu::Shown.run_if(not(resource_exists::<Clicked>)),
            )
            .add_systems(
                EguiPrimaryContextPass,
                ask.run_if(resource_exists::<Clicked>),
            );
        if let Some(link) = self.link.clone() {
            app.insert_resource(Clicked { link, asked: false });
        }
    }
}

/// Gives the link to the game that runs already. False if that doesn't take it.
fn hand_over(folder: &Path, link: &Link, patience: Duration) -> bool {
    let letter = folder.join(LETTER);
    // Moved there when it's whole, so that nobody reads half of it.
    let draft = folder.join(format!("clicked-{}.tmp", std::process::id()));
    let since = Instant::now();
    // On Windows it doesn't work while someone reads another one there.
    while let Err(error) =
        fs::write(&draft, link.to_click()).and_then(|()| fs::rename(&draft, &letter))
    {
        let _ = fs::remove_file(&draft);
        if since.elapsed() > patience.min(Duration::from_secs(1)) {
            eprintln!("Can't pass the link on: {error}");
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    while since.elapsed() < patience {
        if !letter.exists() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    // If it's gone now, it was taken at the last moment.
    fs::remove_file(&letter).is_err()
}

/// None if another game has it.
fn lock(folder: &Path) -> Option<File> {
    fs::create_dir_all(folder).ok()?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(RUNNING))
        .ok()?;
    file.try_lock().is_ok().then_some(file)
}

fn take_letter(folder: &Path) -> Option<Link> {
    let letter = folder.join(LETTER);
    let written = fs::metadata(&letter).ok()?.modified().ok();
    let text = fs::read_to_string(&letter).ok();
    fs::remove_file(&letter).ok()?;
    let age = written.and_then(|it| it.elapsed().ok()).unwrap_or_default();
    Link::from_click(&text?).filter(|_| age < FRESH)
}

/// Looks for links from others, and takes over when the first game ends. After an update, the new
/// one starts just before the old one is gone.
fn listen(
    mut turn: ResMut<Turn>,
    time: Res<Time<Real>>,
    mut next: Local<f32>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    /// In seconds.
    const PAUSE: f32 = 0.25;

    let now = time.elapsed_secs();
    if now < *next {
        return;
    }
    *next = now + PAUSE;
    let Some(folder) = storage::folder() else {
        return;
    };
    if turn.0.is_none() {
        turn.0 = lock(&folder);
        return;
    }
    if let Some(link) = take_letter(&folder) {
        info!("Someone clicked {}", link.to_click());
        commands.insert_resource(Clicked { link, asked: false });
        // Not every system lets a program do that. Then it only draws attention.
        window.set_minimized(false);
        window.focused = true;
    }
}

/// What to do about a link.
#[derive(Debug, PartialEq)]
enum Answer {
    /// Already there.
    Stay,
    Go,
    Ask,
}

fn judge(link: &Link, mode: &Mode, connected: bool) -> Answer {
    match mode {
        Mode::Join {
            from: Some(here), ..
        } if connected
            && here.is_same_site(link)
            && (link.room.is_none() || link.room == here.room) =>
        {
            Answer::Stay
        }
        Mode::Menu if link.is_public() => Answer::Go,
        _ => Answer::Ask,
    }
}

fn answer(
    clicked: Option<ResMut<Clicked>>,
    mode: Res<Mode>,
    switch: Res<Switch>,
    status: Res<ConnectionStatus>,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut commands: Commands,
) {
    // While it's changing, it isn't clear yet what there is to leave.
    let Some(mut clicked) = clicked.filter(|it| !it.asked && !switch.is_waiting()) else {
        return;
    };
    match judge(&clicked.link, &mode, status.0.is_empty()) {
        Answer::Stay => commands.remove_resource::<Clicked>(),
        Answer::Go => go(&clicked.link, &mut commands),
        Answer::Ask => {
            clicked.asked = true;
            set_captured(&mut cursor, false);
        }
    }
}

fn go(link: &Link, commands: &mut Commands) {
    commands.remove_resource::<Clicked>();
    commands.insert_resource(Going {
        place: Place::Website(link.clone()),
        port: DEFAULT_PORT,
    });
}

/// In place of the menu.
fn ask(
    mut contexts: EguiContexts,
    clicked: Res<Clicked>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mode: Res<Mode>,
    mut switch: ResMut<Switch>,
    mut commands: Commands,
) -> Result {
    if !clicked.asked {
        return Ok(());
    }
    // Went on playing, so that's a no.
    if is_captured(&cursor) {
        commands.remove_resource::<Clicked>();
        return Ok(());
    }
    let link = &clicked.link;
    let playing = *mode != Mode::Menu;
    let context = contexts.ctx_mut()?;
    egui::Window::new("Link")
        .title_bar(false)
        .auto_sized()
        .frame(egui::Frame::window(&context.global_style()).inner_margin(16.0))
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(context, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.vertical_centered(|ui| {
                let goal = match &link.room {
                    Some(room) => format!("{} on {}", title(room), link.site()),
                    None => link.site().into(),
                };
                ui.label("You clicked a link to");
                ui.label(RichText::new(goal).size(17.0).strong());
                if !link.is_public() {
                    let warning = "That isn't the usual server. Only go there if you trust \
                                   whoever gave you the link.";
                    ui.label(RichText::new(warning).color(Color32::from_rgb(224, 176, 128)));
                }
            });
            let (yes, no) = match playing {
                true => ("Leave this match and go", "Stay here"),
                false => ("Go there", "No, thanks"),
            };
            if button(ui, yes) {
                if playing {
                    switch.to(Mode::Menu);
                }
                go(link, &mut commands);
            }
            if button(ui, no) {
                commands.remove_resource::<Clicked>();
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{join::Way, settings::PUBLIC};

    fn link(text: &str) -> Link {
        Link::from_click(text).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let name = format!("orbifrag-clicked-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn only_our_own_server_needs_no_question() {
        let ours = link(&format!("orbifrag://{PUBLIC}/?room=vesta"));
        let other = link("orbifrag://example.com/?room=vesta");
        let here = link("orbifrag://localhost:3003/");
        assert_eq!(judge(&ours, &Mode::Menu, true), Answer::Go);
        assert_eq!(judge(&other, &Mode::Menu, true), Answer::Ask);
        assert_eq!(judge(&here, &Mode::Menu, true), Answer::Ask);
        for mode in [Mode::Solo, Mode::Trial, Mode::Host { port: 1 }] {
            assert_eq!(judge(&ours, &mode, true), Answer::Ask);
        }
        let playing = |room| Mode::Join {
            host: "10.0.0.1:1".parse().unwrap(),
            way: Way::Udp,
            ticket: None,
            from: Some(ours.to(Some(room))),
        };
        assert_eq!(judge(&ours, &playing("Vesta"), true), Answer::Stay);
        assert_eq!(judge(&ours.to(None), &playing("Vesta"), true), Answer::Stay);
        assert_eq!(judge(&ours, &playing("Juno"), true), Answer::Ask);
        assert_eq!(judge(&other, &playing("Vesta"), true), Answer::Ask);
        // The connection is gone.
        assert_eq!(judge(&ours, &playing("Vesta"), false), Answer::Ask);
    }

    #[test]
    fn the_first_game_gets_the_link() {
        let folder = folder("first");
        let sent = link("orbifrag://example.com/?room=vesta");
        let first = lock(&folder).unwrap();
        assert!(lock(&folder).is_none(), "only one can be the first");
        // It hangs.
        assert!(!hand_over(&folder, &sent, Duration::from_millis(50)));
        assert!(!folder.join(LETTER).exists());

        let there = folder.clone();
        let taker = thread::spawn(move || {
            loop {
                if let Some(link) = take_letter(&there) {
                    return link;
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        assert!(hand_over(&folder, &sent, PATIENCE));
        assert_eq!(taker.join().unwrap(), sent);

        drop(first);
        assert!(lock(&folder).is_some(), "the next one takes over");
        let left = fs::read_dir(&folder).unwrap().count();
        assert_eq!(left, 1, "only the lock file stays");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_and_strange_letters_are_thrown_away() {
        let folder = folder("old");
        fs::create_dir_all(&folder).unwrap();
        let letter = folder.join(LETTER);
        fs::write(&letter, "https://example.com/?room=vesta").unwrap();
        assert_eq!(take_letter(&folder), None);
        assert!(!letter.exists());

        fs::write(&letter, "orbifrag://example.com/").unwrap();
        let file = File::options().write(true).open(&letter).unwrap();
        let earlier = std::time::SystemTime::now() - FRESH * 2;
        file.set_modified(earlier).unwrap();
        assert_eq!(take_letter(&folder), None);
        assert!(!letter.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
