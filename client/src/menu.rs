//! The menu: what you see before a match, and whenever the mouse is free during one.

use bevy::{
    prelude::*,
    window::{CursorOptions, Monitor, PrimaryWindow},
};
use bevy_egui::{
    EguiContexts, EguiPrimaryContextPass,
    egui::{self, Align2, Button, Color32, Id, LayerId, Order, Rect, RichText, Slider, Ui, Vec2},
};
use lightyear::prelude::client::Connecting;
#[cfg(not(target_family = "wasm"))]
use orbifrag_core::net::DEFAULT_PORT;
use orbifrag_core::{
    bots::Bot,
    host::{self, MOST_PLAYERS},
    net::ConnectionStatus,
    player::Player,
    rules::Phase,
};

#[cfg(target_family = "wasm")]
use crate::web_page::{Which, find_server};
use crate::{
    dummies,
    input::{is_captured, set_captured},
    keys::{self, Action, Bindings},
    logo,
    look::Upright,
    panel,
    play::{Mode, Switch},
    rooms::{self, RoomList},
    settings::{
        DARKNESSES, FIELDS_OF_VIEW, FRAME_RATES, LocalSettings, ROLL_SPEEDS, SENSITIVITIES,
        SHARPNESSES, VOLUMES,
    },
    update::{self, Updates},
};
#[cfg(not(target_family = "wasm"))]
use crate::{
    link::Place,
    rooms::title,
    website::{Problem, look_up},
};

pub const WIDTH: f32 = 300.0;

/// The title above the menu, at most this wide.
const TITLE: f32 = 640.0;
/// Between the title and the menu.
const UNDER_TITLE: f32 = 12.0;

/// A key on the keys screen that another action has too.
const SHARED: Color32 = Color32::from_rgb(240, 170, 80);

/// The keys screen is wider, for two buttons beside each action.
const KEYS_WIDTH: f32 = 470.0;

/// What the pause menu lists, as groups of actions that share a line.
const KEY_LINES: [(&[Action], &str); 11] = [
    (
        &[Action::Forward, Action::Left, Action::Back, Action::Right],
        "move",
    ),
    (&[Action::Jump], "jump (hold to keep hopping)"),
    (&[Action::Pak], "jump pak, where the keys point"),
    (&[Action::Grapple], "grapple (hold)"),
    (&[Action::Boots], "mag boots on/off"),
    (&[Action::Fire], "shoot"),
    (
        &[
            Action::RocketLauncher,
            Action::Shotgun,
            Action::Revolver,
            Action::Hammer,
        ],
        "rocket launcher, shotgun, revolver, sledgehammer",
    ),
    (&[Action::Reload], "reload"),
    (
        &[Action::RollLeft, Action::RollRight],
        "roll, with the boots off",
    ),
    (&[Action::Scores], "scores"),
    (
        &[Action::Chat],
        "chat; /rtv asks for another map, /help lists more",
    ),
];

/// Before those, in the time trial.
const TRIAL_LINES: [(&[Action], &str); 2] = [
    (&[Action::Restart], "start again"),
    (&[Action::Ghost], "ghost on/off"),
];

/// Drawing the menu. Something else can take its place.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shown;

pub fn plugin(app: &mut App) {
    app.init_resource::<Screen>()
        .add_systems(Update, notice_trouble)
        .add_systems(
            EguiPrimaryContextPass,
            show.in_set(Shown).before(panel::show),
        );
    app.add_systems(Update, join_found_server.run_if(resource_exists::<Search>));
    #[cfg(not(target_family = "wasm"))]
    app.add_systems(Update, go.run_if(resource_exists::<Going>));
}

/// The game was started to go here.
#[cfg(not(target_family = "wasm"))]
#[derive(Resource)]
pub struct Going {
    pub place: Place,
    pub port: u16,
}

#[cfg(not(target_family = "wasm"))]
fn go(
    going: Res<Going>,
    switch: Res<Switch>,
    mut status: ResMut<ConnectionStatus>,
    mut settings: ResMut<LocalSettings>,
    mut commands: Commands,
) {
    // Entering the menu clears what it says.
    if !switch.is_waiting() {
        // As if it was typed there, so that the menu shows the rooms if this one is full.
        if let Place::Website(link) = &going.place {
            settings.address = link.typed();
        }
        find(
            going.place.clone(),
            going.port,
            false,
            &mut status,
            &mut commands,
        );
        commands.remove_resource::<Going>();
    }
}

/// Asks where that is, while the menu goes on. If the room has closed, `or_any` will do.
#[cfg(not(target_family = "wasm"))]
fn find(
    place: Place,
    port: u16,
    or_any: bool,
    status: &mut ConnectionStatus,
    commands: &mut Commands,
) {
    status.0 = match &place {
        Place::Machine(address) => format!("Looking for {address}..."),
        Place::Website(link) => match &link.room {
            Some(room) => format!("Looking for {}...", title(room)),
            None => format!("Looking for {}...", link.without_room()),
        },
    };
    let search = bevy::tasks::IoTaskPool::get().spawn(async move {
        let found = look_up(&place, port, or_any).map(Mode::from);
        (place, found)
    });
    commands.insert_resource(Search(search));
}

#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Main,
    Settings,
    Keys,
}

/// The slot on the keys screen that waits for a key.
#[derive(Debug, Default)]
struct Waiting(Option<(Action, usize)>);

/// What a click on the menu asks for.
enum Wish {
    Play,
    Switch(Mode),
    /// Like [`Wish::Switch`], to the website's server.
    #[cfg(target_family = "wasm")]
    PlayOnline(Which),
    /// Like [`Wish::Switch`], to the server at this address or website. A website's server
    /// needs a new ticket for every connection. If the room has closed, `or_any` will do.
    #[cfg(not(target_family = "wasm"))]
    Find {
        place: Place,
        or_any: bool,
    },
    /// Copies the link to this match.
    Invite,
    Open(Screen),
    /// Back to where you choose what to play.
    Leave,
    AddBot,
    RemoveBots,
    #[cfg(not(target_family = "wasm"))]
    Quit,
}

/// Where the server is now, once the page or the website knows.
#[cfg(target_family = "wasm")]
#[derive(Resource)]
struct Search(bevy::tasks::Task<Result<Mode, String>>);
#[cfg(not(target_family = "wasm"))]
#[derive(Resource)]
struct Search(bevy::tasks::Task<(Place, Result<Mode, Problem>)>);

fn join_found_server(
    mut search: ResMut<Search>,
    mut commands: Commands,
    mut switch: ResMut<Switch>,
    mut status: ResMut<ConnectionStatus>,
    mut rooms: ResMut<RoomList>,
    #[cfg(not(target_family = "wasm"))] mut updates: ResMut<Updates>,
    #[cfg(not(target_family = "wasm"))] mut settings: ResMut<LocalSettings>,
) {
    let Some(found) = bevy::tasks::futures::check_ready(&mut search.0) else {
        return;
    };
    commands.remove_resource::<Search>();
    #[cfg(not(target_family = "wasm"))]
    let found = {
        let (place, found) = found;
        updates.then_join = None;
        match &found {
            Err(Problem::Version) => {
                updates.look_again = true;
                if let Place::Website(link) = &place {
                    updates.then_join = Some(link.to_share());
                }
            }
            // The website is good for next time too, but the room may not be there any more.
            Ok(_) | Err(Problem::Gone(_)) => {
                if let Some(site) = forget_room(&settings.address, &place) {
                    settings.address = site;
                }
            }
            Err(_) => {}
        }
        found.map_err(|problem| problem.text())
    };
    match found {
        Ok(server) => switch.to(server),
        Err(problem) => {
            status.0 = problem;
            rooms.look_now();
        }
    }
}

/// What to put in the address box instead of this link, if it leads to the same website.
#[cfg(not(target_family = "wasm"))]
fn forget_room(typed: &str, went_to: &Place) -> Option<String> {
    match (Place::read(typed), went_to) {
        (Ok(Place::Website(typed)), Place::Website(link))
            if typed.is_whole && typed.is_same_site(link) =>
        {
            Some(typed.without_room())
        }
        _ => None,
    }
}

/// Lets go of the mouse when the connection is gone, so that you can do something about it.
fn notice_trouble(
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mode: Res<Mode>,
    status: Res<ConnectionStatus>,
    mut screen: ResMut<Screen>,
) {
    let trouble = !mode.decides() && status.is_changed() && !status.0.is_empty();
    if trouble && is_captured(&cursor) {
        set_captured(&mut cursor, false);
        *screen = Screen::Main;
    }
}

fn show(
    mut contexts: EguiContexts,
    mut cursor: Single<&mut CursorOptions, With<PrimaryWindow>>,
    mut settings: ResMut<LocalSettings>,
    monitors: Query<&Monitor>,
    playing: Option<Single<(), With<Phase>>>,
    joining: Query<(), With<Connecting>>,
    mode: Res<Mode>,
    mut switch: ResMut<Switch>,
    mut status: ResMut<ConnectionStatus>,
    mut screen: ResMut<Screen>,
    players: Query<Has<Bot>, With<Player>>,
    mut exit: MessageWriter<AppExit>,
    search: Option<Res<Search>>,
    mut updates: ResMut<Updates>,
    mut commands: Commands,
    // Kept together, as a system can't have more than 16 parameters.
    (keys, mouse, mut waiting, time, mut rooms, mut copied): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Local<Waiting>,
        Res<Time<Real>>,
        ResMut<RoomList>,
        Local<Option<f32>>,
    ),
) -> Result {
    if is_captured(&cursor) {
        screen.set_if_neq(Screen::Main);
        waiting.0 = None;
        return Ok(());
    }
    let in_menu = *mode == Mode::Menu;
    let busy = !joining.is_empty() || search.is_some();
    let mut wish = None;
    // Next to the tuning panel, which is only there during a match.
    let playing = playing.is_some() && *mode != Mode::Trial;
    // The keys screen is too wide for both, and the panel makes way.
    let aside = if playing && *screen != Screen::Keys {
        -panel::WIDTH / 2.0
    } else {
        0.0
    };
    let context = contexts.ctx_mut()?;
    // During a match the tuning panel is beside the menu, so the title is only as wide as
    // the menu.
    let widest = match *screen {
        _ if !playing => TITLE,
        Screen::Keys => KEYS_WIDTH + 32.0,
        _ => WIDTH + 32.0,
    };
    let title = title_size(context.content_rect(), widest);
    let taken = title.y + UNDER_TITLE;
    let frame = egui::Frame::window(&context.global_style()).inner_margin(16.0);
    let shown = egui::Window::new("Menu")
        .title_bar(false)
        .auto_sized()
        .frame(frame)
        .anchor(Align2::CENTER_CENTER, [aside, taken / 2.0])
        .show(context, |ui| {
            panel::scroll_if_needed(ui, taken, |ui| {
                ui.set_width(match *screen {
                    Screen::Keys => KEYS_WIDTH,
                    _ => WIDTH,
                });
                ui.spacing_mut().item_spacing.y = 8.0;
                if !status.0.is_empty() {
                    ui.vertical_centered(|ui| {
                        let text = RichText::new(&status.0).color(Color32::from_rgb(224, 176, 128));
                        ui.label(text);
                        ui.add_space(4.0);
                    });
                }
                // Only a real change should be saved.
                let mut edited = settings.clone();
                wish = match *screen {
                    Screen::Settings => show_settings(ui, &mut edited, &monitors),
                    Screen::Keys => {
                        let pressed = Pressed {
                            button: keys::just_pressed_button(&keys, &mouse),
                            escape: keys.just_pressed(KeyCode::Escape),
                        };
                        show_keys(ui, &mut edited.keys, &mut waiting, pressed)
                    }
                    Screen::Main if in_menu => {
                        show_updates(ui, &mut updates);
                        show_start(ui, &mut edited, &mut status, &mut rooms)
                    }
                    Screen::Main => {
                        // Trying again may need a newer version.
                        if !mode.decides() && !status.0.is_empty() {
                            show_updates(ui, &mut updates);
                        }
                        let copied = copied.is_some_and(|at| time.elapsed_secs() < at + 2.0);
                        show_pause(ui, &mode, &status, busy, &players, &edited.keys, copied)
                    }
                };
                settings.set_if_neq(edited);
            });
        });
    if let Some(shown) = shown {
        let menu = shown.response.rect;
        let middle = egui::pos2(menu.center().x, menu.top() - UNDER_TITLE - title.y / 2.0);
        let painter = context.layer_painter(LayerId::new(Order::Background, Id::new("title")));
        logo::paint(
            &painter,
            Rect::from_center_size(middle, title),
            time.elapsed_secs(),
        );
    }
    // Something else was chosen in the meantime.
    if matches!(wish, Some(Wish::Switch(_) | Wish::Leave)) {
        commands.remove_resource::<Search>();
    }
    match wish {
        None => {}
        Some(Wish::Play) => set_captured(&mut cursor, true),
        Some(Wish::Open(next)) => *screen = next,
        Some(Wish::Switch(next)) => switch.to(next),
        #[cfg(target_family = "wasm")]
        Some(Wish::PlayOnline(which)) => {
            if !busy {
                status.0 = "Looking for the server...".into();
                let search = bevy::tasks::IoTaskPool::get().spawn(find_server(which));
                commands.insert_resource(Search(search));
            }
        }
        #[cfg(not(target_family = "wasm"))]
        Some(Wish::Find { place, or_any }) => {
            if !busy {
                find(place, DEFAULT_PORT, or_any, &mut status, &mut commands);
            }
        }
        Some(Wish::Invite) => {
            #[cfg(target_family = "wasm")]
            crate::web_page::copy_link();
            #[cfg(not(target_family = "wasm"))]
            if let Mode::Join {
                from: Some(from), ..
            } = &*mode
            {
                context.copy_text(from.to_share());
            }
            *copied = Some(time.elapsed_secs());
        }
        Some(Wish::Leave) => switch.to(Mode::Menu),
        Some(Wish::AddBot) => commands.run_system_cached(host::add_bot),
        Some(Wish::RemoveBots) => {
            commands.run_system_cached(host::remove_bots);
            if *mode == Mode::Solo {
                commands.run_system_cached(dummies::spawn);
            }
        }
        #[cfg(not(target_family = "wasm"))]
        Some(Wish::Quit) => {
            exit.write(AppExit::Success);
        }
    }
    #[cfg(target_family = "wasm")]
    let _ = &mut exit;
    Ok(())
}

/// As wide as there's room for, and not too tall for a small window.
fn title_size(screen: Rect, widest: f32) -> Vec2 {
    let width = widest.min(screen.width() - 32.0);
    let height = (width / logo::ASPECT).min(screen.height() * 0.15);
    Vec2::new(height * logo::ASPECT, height)
}

pub fn button(ui: &mut Ui, text: &str) -> bool {
    let label = RichText::new(text).size(17.0);
    ui.add_sized([ui.available_width(), 34.0], Button::new(label))
        .clicked()
}

/// A newer version, if there is one, and which one this is.
fn show_updates(ui: &mut Ui, updates: &mut Updates) {
    if updates.newest.is_some() {
        ui.vertical_centered(|ui| ui.label("A new version is out."));
        let text = if cfg!(target_family = "wasm") {
            "Load the new version"
        } else if updates.installing() {
            "Downloading the new version..."
        } else {
            "Update and restart"
        };
        let button = Button::new(RichText::new(text).size(17.0));
        let enabled = !updates.installing();
        if ui
            .add_enabled_ui(enabled, |ui| {
                ui.add_sized([ui.available_width(), 34.0], button)
            })
            .inner
            .clicked()
        {
            updates.install();
        }
    }
    if !updates.trouble.is_empty() {
        ui.label(RichText::new(&updates.trouble).color(Color32::from_rgb(224, 176, 128)));
    }
    if let Some(commit) = update::COMMIT {
        ui.vertical_centered(|ui| {
            let version = format!("Version {}", &commit[..commit.len().min(7)]);
            ui.label(RichText::new(version).small().weak());
        });
    }
    if updates.newest.is_some() || !updates.trouble.is_empty() {
        ui.add_space(6.0);
    }
}

/// Others see it on the scoreboard, in the kill feed and in announcements.
fn ask_for_name(ui: &mut Ui, settings: &mut LocalSettings) {
    ui.label("Your name:");
    ui.add(
        egui::TextEdit::singleline(&mut settings.name)
            .char_limit(host::LONGEST_NAME)
            .hint_text("Chosen for you if empty")
            .desired_width(f32::INFINITY),
    );
    if let Some((verdict, accepted)) = name_verdict(&settings.name) {
        let color = if accepted {
            Color32::from_rgb(150, 200, 140)
        } else {
            Color32::from_rgb(224, 176, 128)
        };
        ui.label(RichText::new(verdict).size(13.0).color(color));
    }
    ui.add_space(6.0);
}

/// What the server will make of a name, by the same rules. Whether it's taken only the
/// server knows. None while nothing is typed.
fn name_verdict(typed: &str) -> Option<(String, bool)> {
    if typed.trim().is_empty() {
        return None;
    }
    let as_typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match host::clean_name(typed) {
        Some(name) if name == as_typed => (
            "Fine. If someone has it already, a number is added.".into(),
            true,
        ),
        Some(name) => (
            format!("Others will see \"{name}\": only A to Z, digits and {ALLOWED} work."),
            false,
        ),
        None => (
            format!("None of this works, so you get a name. Only A to Z, digits and {ALLOWED}."),
            false,
        ),
    })
}

/// The punctuation that names can have, as [`host::clean_name`] decides.
const ALLOWED: &str = "- _ . ' ! ? # & + * ( ) [ ]";

/// The first time, the page around the game has these buttons instead.
#[cfg(target_family = "wasm")]
fn show_start(
    ui: &mut Ui,
    settings: &mut LocalSettings,
    _: &mut ConnectionStatus,
    rooms: &mut RoomList,
) -> Option<Wish> {
    let mut wish = None;
    ask_for_name(ui, settings);
    if button(ui, "Play online") {
        wish = Some(Wish::PlayOnline(Which::Any));
    }
    if let Some(room) = rooms::show(ui, rooms.listing.as_ref(), rooms.why_empty()) {
        wish = Some(Wish::PlayOnline(Which::This(room)));
    }
    ui.add_space(6.0);
    ui.columns(2, |columns| {
        if button(&mut columns[0], "Practice alone") {
            wish = Some(Wish::Switch(Mode::Solo));
        }
        if button(&mut columns[1], "Time trial") {
            wish = Some(Wish::Switch(Mode::Trial));
        }
    });
    if button(ui, "Settings") {
        wish = Some(Wish::Open(Screen::Settings));
    }
    wish
}

#[cfg(not(target_family = "wasm"))]
fn show_start(
    ui: &mut Ui,
    settings: &mut LocalSettings,
    status: &mut ConnectionStatus,
    rooms: &mut RoomList,
) -> Option<Wish> {
    let mut wish = None;
    ask_for_name(ui, settings);
    ui.label("A link, or the address of whoever hosts:");
    let typed = ui.add(
        egui::TextEdit::singleline(&mut settings.address)
            .char_limit(300)
            .desired_width(f32::INFINITY),
    );
    // Copied along with a link.
    settings.address.retain(|it| !it.is_control());
    let entered = typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let place = Place::read(&settings.address);
    let link = match &place {
        Ok(Place::Website(link)) => Some(link),
        _ => None,
    };
    let join = match link.and_then(|it| it.room.as_ref()) {
        Some(room) => format!("Join {}", title(room)),
        None => "Join".into(),
    };
    if button(ui, &join) || entered {
        match place.clone() {
            Ok(place) => {
                wish = Some(Wish::Find {
                    place,
                    or_any: false,
                });
            }
            Err(problem) => status.0 = problem,
        }
    }
    // Not of every name on the way to the one that's being typed.
    if !typed.has_focus() {
        rooms.of = link.cloned();
    }
    let why_empty = match link {
        Some(_) => rooms.why_empty(),
        None => "Only websites have a list of rooms.",
    };
    let listing = link.and_then(|link| rooms.at(link));
    if let Some(room) = rooms::show(ui, listing, why_empty)
        && let Some(link) = link
    {
        wish = Some(Wish::Find {
            place: Place::Website(link.to(Some(&room))),
            or_any: false,
        });
    }
    ui.add_space(6.0);
    if button(ui, "Host a match") {
        let port = DEFAULT_PORT;
        match orbifrag_core::command_line::check_port(port) {
            Ok(()) => wish = Some(Wish::Switch(Mode::Host { port })),
            Err(problem) => status.0 = problem,
        }
    }
    ui.columns(2, |columns| {
        if button(&mut columns[0], "Practice alone") {
            wish = Some(Wish::Switch(Mode::Solo));
        }
        if button(&mut columns[1], "Time trial") {
            wish = Some(Wish::Switch(Mode::Trial));
        }
    });
    ui.columns(2, |columns| {
        if button(&mut columns[0], "Settings") {
            wish = Some(Wish::Open(Screen::Settings));
        }
        if button(&mut columns[1], "Quit") {
            wish = Some(Wish::Quit);
        }
    });
    wish
}

fn show_pause(
    ui: &mut Ui,
    mode: &Mode,
    status: &ConnectionStatus,
    busy: bool,
    players: &Query<Has<Bot>, With<Player>>,
    bindings: &Bindings,
    copied: bool,
) -> Option<Wish> {
    let mut wish = None;
    // Still joining, or it went wrong.
    let connected = mode.decides() || status.0.is_empty();
    if connected && button(ui, "Play") {
        wish = Some(Wish::Play);
    }
    if connected && let Some(room) = invitation(mode) {
        let text = match (copied, room) {
            (true, _) => "Copied. Send it to a friend!".into(),
            (false, Some(room)) => format!("Copy invite link to {room}"),
            (false, None) => "Copy invite link".into(),
        };
        if button(ui, &text) {
            wish = Some(Wish::Invite);
        }
    }
    let with_bots = mode.decides() && *mode != Mode::Trial;
    if with_bots && players.iter().len() < MOST_PLAYERS && button(ui, "Add a bot") {
        wish = Some(Wish::AddBot);
    }
    if with_bots && players.iter().any(|is_bot| is_bot) && button(ui, "Send the bots away") {
        wish = Some(Wish::RemoveBots);
    }
    if !connected && !busy && button(ui, "Try again") {
        // A ticket is good for one connection only.
        #[cfg(not(target_family = "wasm"))]
        let again = match mode {
            Mode::Join {
                from: Some(from), ..
            } => Wish::Find {
                place: Place::Website(from.clone()),
                or_any: true,
            },
            _ => Wish::Switch(mode.clone()),
        };
        #[cfg(target_family = "wasm")]
        let again = Wish::PlayOnline(Which::Same);
        wish = Some(again);
    }
    if button(ui, "Settings") {
        wish = Some(Wish::Open(Screen::Settings));
    }
    if button(ui, "Leave") {
        wish = Some(Wish::Leave);
    }
    #[cfg(not(target_family = "wasm"))]
    if button(ui, "Quit") {
        wish = Some(Wish::Quit);
    }
    ui.add_space(4.0);
    egui::Grid::new("keys").num_columns(2).show(ui, |ui| {
        let trial_lines = TRIAL_LINES.iter().filter(|_| *mode == Mode::Trial);
        for (actions, what) in trial_lines.chain(&KEY_LINES) {
            ui.label(RichText::new(key_line(bindings, actions)).strong());
            ui.label(*what);
            ui.end_row();
        }
        for (key, what) in [("Esc", "this menu"), ("F11", "fullscreen")] {
            ui.label(RichText::new(key).strong());
            ui.label(what);
            ui.end_row();
        }
    });
    if ui.link("Change the keys").clicked() {
        wish = Some(Wish::Open(Screen::Keys));
    }
    wish
}

/// Whether there's a link to this match, and to which room. Only a server with a website has one.
fn invitation(mode: &Mode) -> Option<Option<String>> {
    match mode {
        #[cfg(target_family = "wasm")]
        Mode::Join { .. } => Some(crate::web_page::room()),
        #[cfg(not(target_family = "wasm"))]
        Mode::Join {
            from: Some(from), ..
        } => Some(from.room.as_deref().map(title)),
        _ => None,
    }
}

/// "Middle click, C" for one action, "W, A, S, D" for a few: the first key of each.
fn key_line(bindings: &Bindings, actions: &[Action]) -> String {
    if let [action] = actions {
        return Some(bindings.names(*action))
            .filter(|it| !it.is_empty())
            .unwrap_or("-".into());
    }
    let first = |action: &Action| {
        (bindings.buttons(*action).first())
            .and_then(|it| it.name())
            .unwrap_or("-")
    };
    let names: Vec<_> = actions.iter().map(first).collect();
    names.join(", ")
}

/// What went down this frame, for the keys screen.
struct Pressed {
    button: Option<keys::Button>,
    escape: bool,
}

fn show_keys(
    ui: &mut Ui,
    bindings: &mut Bindings,
    waiting: &mut Waiting,
    pressed: Pressed,
) -> Option<Wish> {
    let mut wish = None;
    // Tab and the arrows would move egui's focus, and Space or Enter would then press the
    // box that has it: keys here are for choosing.
    if let Some(focused) = ui.memory(|memory| memory.focused()) {
        ui.memory_mut(|memory| memory.surrender_focus(focused));
    }
    // Above the list, which may need scrolling.
    ui.columns(2, |columns| {
        if button(&mut columns[0], "The usual keys") {
            *bindings = Bindings::default();
            waiting.0 = None;
        }
        if button(&mut columns[1], "Done") {
            wish = Some(Wish::Open(Screen::Settings));
            waiting.0 = None;
        }
    });
    let slot_size = [130.0, 24.0];
    let hint = match waiting.0 {
        Some(_) => "Press a key, or click the box for a mouse button. Esc to stop.",
        None => {
            "Click a box, then press the key for it. Right click empties it. Orange keys do more than one thing."
        }
    };
    ui.vertical_centered(|ui| ui.label(RichText::new(hint).weak()));
    egui::Grid::new("bindings")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            for action in Action::ALL {
                ui.label(action.describe());
                for slot in 0..keys::SLOTS {
                    let name = (bindings.buttons(action).get(slot))
                        .and_then(|it| it.name())
                        .unwrap_or("");
                    if waiting.0 == Some((action, slot)) {
                        // A label, not a button, so that the key doesn't also press it.
                        let text =
                            RichText::new("press a key").color(Color32::from_rgb(90, 220, 255));
                        let frame = egui::Frame::new()
                            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(90, 220, 255)))
                            .corner_radius(3.0);
                        let shown = frame.show(ui, |ui| {
                            ui.add_sized(slot_size, egui::Label::new(text).selectable(false))
                        });
                        let over = shown.response.contains_pointer();
                        match pressed.button {
                            _ if pressed.escape => waiting.0 = None,
                            // A click somewhere else stops waiting.
                            Some(keys::Button::Mouse(_)) if !over => waiting.0 = None,
                            Some(button) => {
                                bindings.set(action, slot, button);
                                waiting.0 = None;
                            }
                            None => {}
                        }
                    } else {
                        let also = (bindings.buttons(action).get(slot))
                            .map(|it| bindings.also(action, *it))
                            .unwrap_or_default();
                        let mut text = RichText::new(name);
                        if !also.is_empty() {
                            text = text.color(SHARED);
                        }
                        let mut response = ui.add_sized(slot_size, Button::new(text));
                        if !also.is_empty() {
                            let others: Vec<_> = also.iter().map(|it| it.describe()).collect();
                            response =
                                response.on_hover_text(format!("Also: {}", others.join(", ")));
                        }
                        if response.clicked() {
                            waiting.0 = Some((action, slot));
                        }
                        if response.secondary_clicked() {
                            bindings.clear(action, slot);
                        }
                    }
                }
                ui.end_row();
            }
        });
    wish
}

fn show_settings(
    ui: &mut Ui,
    settings: &mut LocalSettings,
    monitors: &Query<&Monitor>,
) -> Option<Wish> {
    let screen = ui.ctx().content_rect().size();
    let slider = |ui: &mut Ui, name: &str, value: &mut f32, range, unit: &str| {
        ui.label(name);
        ui.add(Slider::new(value, range).suffix(unit).max_decimals(1));
        ui.end_row();
    };
    let in_browser = cfg!(target_family = "wasm");
    egui::Grid::new("settings").num_columns(2).show(ui, |ui| {
        let sensitivity = &mut settings.mouse_sensitivity;
        ui.label("Mouse sensitivity");
        ui.add(
            Slider::new(sensitivity, SENSITIVITIES)
                .logarithmic(true)
                .max_decimals(1),
        );
        ui.end_row();
        ui.label("Field of view");
        let view = &mut settings.field_of_view;
        ui.add(
            Slider::new(view, FIELDS_OF_VIEW)
                .suffix("°")
                .max_decimals(1),
        )
        .on_hover_text(format!(
            "From top to bottom, which is {:.0}° from side to side. \
                 Less can help against motion sickness.",
            across(*view, screen),
        ));
        ui.end_row();
        slider(
            ui,
            "Roll speed",
            &mut settings.roll_speed,
            ROLL_SPEEDS,
            "°/s",
        );
        let percent = |value: f64, _| format!("{:.0}%", value * 100.0);
        ui.label("Volume");
        ui.add(Slider::new(&mut settings.volume, VOLUMES).custom_formatter(percent));
        ui.end_row();
        ui.label("Music");
        ui.add(Slider::new(&mut settings.music, VOLUMES).custom_formatter(percent));
        ui.end_row();
        show_comfort(ui, settings);
        if in_browser {
            ui.label("Sharpness");
            ui.add(Slider::new(&mut settings.sharpness, SHARPNESSES).custom_formatter(percent));
            ui.end_row();
            // Not a setting: the browser decides, and asks again on the next visit.
            #[cfg(target_family = "wasm")]
            {
                use crate::web_page::{is_fullscreen, set_fullscreen};
                ui.label("Fullscreen");
                let mut full = is_fullscreen();
                if ui.checkbox(&mut full, "F11").changed() {
                    set_fullscreen(full);
                }
                ui.end_row();
            }
            return;
        }
        ui.label("Fullscreen");
        ui.checkbox(&mut settings.fullscreen, "F11");
        ui.end_row();
        ui.label("Resolution");
        egui::ComboBox::from_id_salt("resolution")
            .selected_text(name(settings.resolution))
            .show_ui(ui, |ui| {
                for choice in resolutions(monitors, settings.fullscreen) {
                    ui.selectable_value(&mut settings.resolution, choice, name(choice));
                }
            });
        ui.end_row();
        #[cfg(not(target_family = "wasm"))]
        if crate::register::OFFERED {
            ui.label("Links on websites");
            ui.checkbox(&mut settings.links, "open in this game");
            ui.end_row();
        }
        ui.label("VSync");
        ui.checkbox(&mut settings.vsync, "match the screen")
            .on_hover_text(
                "No tearing and no wasted frames, but the mouse answers a little later.",
            );
        ui.end_row();
        ui.label("Frame rate cap");
        let mut capped = settings.max_fps > 0.0;
        ui.horizontal(|ui| {
            if ui.checkbox(&mut capped, "").changed() {
                let normal = LocalSettings::default().max_fps;
                settings.max_fps = if capped { normal } else { 0.0 };
            }
            if capped {
                let range = 30.0..=*FRAME_RATES.end();
                ui.add(Slider::new(&mut settings.max_fps, range).max_decimals(0));
            }
        });
        ui.end_row();
    });
    ui.add_space(4.0);
    if button(ui, "Keys") {
        return Some(Wish::Open(Screen::Keys));
    }
    if button(ui, "Back to the defaults") {
        // The keys have their own.
        *settings = LocalSettings {
            address: settings.address.clone(),
            keys: settings.keys.clone(),
            ..default()
        };
    }
    button(ui, "Done").then_some(Wish::Open(Screen::Main))
}

/// Always all of it, so that nothing moves when it's switched on.
fn show_comfort(ui: &mut Ui, settings: &mut LocalSettings) {
    ui.label("Comfort");
    let key = settings.keys.names(Action::Comfort);
    ui.checkbox(&mut settings.comfort, key).on_hover_text(
        "Helps against motion sickness, and keeps the stars still. The key works while you \
             fly, to compare.",
    );
    ui.end_row();
    let on = settings.comfort;
    let name = |ui: &mut Ui, name: &str| {
        ui.add_enabled(on, egui::Label::new(format!("    {name}")));
    };

    name(ui, "Turn upright");
    ui.add_enabled_ui(on, |ui| {
        let describe = |how| match how {
            Upright::Quickly => "quickly",
            Upright::Slowly => "slowly",
            Upright::AtOnce => "at once",
        };
        egui::ComboBox::from_id_salt("upright")
            .selected_text(describe(settings.turn_upright))
            .show_ui(ui, |ui| {
                for how in [Upright::Quickly, Upright::Slowly, Upright::AtOnce] {
                    ui.selectable_value(&mut settings.turn_upright, how, describe(how));
                }
            })
            .response
            .on_hover_text("When the mag boots find ground and you aren't level with it.");
    });
    ui.end_row();

    name(ui, "Visor");
    ui.add_enabled(on, egui::Checkbox::new(&mut settings.visor, "keeps still"));
    ui.end_row();

    name(ui, "Dark edges");
    let percent = |value: f64, _| format!("{:.0}%", value * 100.0);
    let slider = Slider::new(&mut settings.dark_edges, DARKNESSES).custom_formatter(percent);
    ui.add_enabled(on, slider)
        .on_hover_text("While you roll or spin fast.");
    ui.end_row();
}

/// A field of view from top to bottom, from side to side. In degrees.
fn across(view: f32, screen: Vec2) -> f32 {
    let half = (view.to_radians() / 2.0).tan() * screen.x / screen.y.max(1.0);
    2.0 * half.atan().to_degrees()
}

fn name(resolution: Option<(u32, u32)>) -> String {
    resolution.map_or("Automatic".into(), |(width, height)| {
        format!("{width} × {height}")
    })
}

/// What the monitors can do. A window can also have any smaller size.
fn resolutions(monitors: &Query<&Monitor>, fullscreen: bool) -> Vec<Option<(u32, u32)>> {
    const USUAL: [(u32, u32); 6] = [
        (1280, 720),
        (1600, 900),
        (1920, 1080),
        (2560, 1440),
        (3440, 1440),
        (3840, 2160),
    ];

    let mut sizes: Vec<_> = (monitors.iter())
        .flat_map(|monitor| &monitor.video_modes)
        .map(|mode| (mode.physical_size.x, mode.physical_size.y))
        .filter(|(width, height)| *width >= 800 && *height >= 600)
        .collect();
    if !fullscreen {
        let fits = |(width, height): &(u32, u32)| {
            let mut screens = monitors.iter().map(Monitor::physical_size).peekable();
            screens.peek().is_none() || screens.any(|it| *width <= it.x && *height <= it.y)
        };
        sizes.extend(USUAL.into_iter().filter(fits));
    }
    sizes.sort_by(|a, b| b.cmp(a));
    sizes.dedup();
    std::iter::once(None)
        .chain(sizes.into_iter().map(Some))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_in_the_box_doesnt_stay_forever() {
        let link = "https://example.com/?room=vesta";
        let went_to = |text| Place::read(text).unwrap();
        assert_eq!(
            forget_room(link, &went_to(link)).as_deref(),
            Some("example.com")
        );
        // Typed something else in the meantime, or never typed that at all.
        assert_eq!(forget_room("example.org", &went_to(link)), None);
        assert_eq!(forget_room("10.0.0.2", &went_to(link)), None);
        assert_eq!(forget_room("example.com", &went_to(link)), None);
    }

    #[test]
    fn the_menu_knows_how_wide_the_view_is() {
        assert_eq!(across(75.0, Vec2::new(1920.0, 1080.0)).round(), 108.0);
        assert_eq!(across(75.0, Vec2::new(100.0, 100.0)).round(), 75.0);
    }

    #[test]
    fn the_menu_says_what_will_become_of_a_name() {
        assert_eq!(name_verdict("  "), None);
        assert!(name_verdict(" Ana  the  rocket ").unwrap().1);
        let (verdict, accepted) = name_verdict("Zoë").unwrap();
        assert!(!accepted && verdict.contains("\"Zo\""), "{verdict}");
        assert!(!name_verdict("東京").unwrap().1);
        // Every character it names works.
        let allowed: String = ALLOWED.split(' ').collect();
        assert_eq!(
            host::clean_name(&allowed).as_deref(),
            Some(allowed.as_str())
        );
    }
}
