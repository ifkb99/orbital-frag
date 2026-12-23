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
use crate::web_page::find_server;
#[cfg(not(target_family = "wasm"))]
use crate::website::look_up;
use crate::{
    dummies,
    input::{is_captured, set_captured},
    keys::{self, Action, Bindings},
    logo, panel,
    play::{Mode, Switch},
    settings::{
        FIELDS_OF_VIEW, FRAME_RATES, LocalSettings, ROLL_SPEEDS, SENSITIVITIES, SHARPNESSES,
        VOLUMES,
    },
    update::{self, Updates},
};

const WIDTH: f32 = 300.0;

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
    (&[Action::Chat], "chat; /mute NAME hides someone"),
];

/// Before those, in the time trial.
const TRIAL_LINES: [(&[Action], &str); 2] = [
    (&[Action::Restart], "start again"),
    (&[Action::Ghost], "ghost on/off"),
];

pub fn plugin(app: &mut App) {
    app.init_resource::<Screen>()
        .add_systems(Update, notice_trouble)
        .add_systems(EguiPrimaryContextPass, show.before(panel::show));
    app.add_systems(Update, join_found_server.run_if(resource_exists::<Search>));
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
    PlayOnline {
        same_room: bool,
    },
    /// Like [`Wish::Switch`], to the server at this address or website. A website's server
    /// needs a new ticket for every connection.
    #[cfg(not(target_family = "wasm"))]
    Find(String),
    Open(Screen),
    /// Back to where you choose what to play.
    Leave,
    AddBot,
    RemoveBots,
    #[cfg(not(target_family = "wasm"))]
    Quit,
}

/// Where the server is now, once the page or the website knows.
#[derive(Resource)]
struct Search(bevy::tasks::Task<Result<Mode, String>>);

fn join_found_server(
    mut search: ResMut<Search>,
    mut commands: Commands,
    mut switch: ResMut<Switch>,
    mut status: ResMut<ConnectionStatus>,
) {
    let Some(found) = bevy::tasks::futures::check_ready(&mut search.0) else {
        return;
    };
    commands.remove_resource::<Search>();
    match found {
        Ok(server) => switch.to(server),
        Err(problem) => status.0 = problem,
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
    (keys, mouse, mut waiting, time): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Local<Waiting>,
        Res<Time<Real>>,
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
                        show_start(ui, &mut edited, &mut status)
                    }
                    Screen::Main => show_pause(ui, &mode, &status, busy, &players, &edited.keys),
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
        Some(Wish::PlayOnline { same_room }) => {
            if !busy {
                status.0 = "Looking for the server...".into();
                let search = bevy::tasks::IoTaskPool::get().spawn(find_server(same_room));
                commands.insert_resource(Search(search));
            }
        }
        #[cfg(not(target_family = "wasm"))]
        Some(Wish::Find(address)) => {
            if !busy {
                status.0 = format!("Looking for {address}...");
                let search = bevy::tasks::IoTaskPool::get().spawn(async move {
                    let (host, ticket) = look_up(&address, DEFAULT_PORT)?;
                    Ok(Mode::Join {
                        host,
                        way: crate::join::Way::Udp,
                        from: ticket.is_some().then_some(address),
                        ticket,
                    })
                });
                commands.insert_resource(Search(search));
            }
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

fn button(ui: &mut Ui, text: &str) -> bool {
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
fn show_start(ui: &mut Ui, settings: &mut LocalSettings, _: &mut ConnectionStatus) -> Option<Wish> {
    let mut wish = None;
    ask_for_name(ui, settings);
    if button(ui, "Play online") {
        wish = Some(Wish::PlayOnline { same_room: false });
    }
    if button(ui, "Practice alone") {
        wish = Some(Wish::Switch(Mode::Solo));
    }
    if button(ui, "Time trial") {
        wish = Some(Wish::Switch(Mode::Trial));
    }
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
) -> Option<Wish> {
    let mut wish = None;
    ask_for_name(ui, settings);
    ui.label("Address of the server, or of whoever hosts:");
    let typed =
        ui.add(egui::TextEdit::singleline(&mut settings.address).desired_width(f32::INFINITY));
    let entered = typed.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    if button(ui, "Join") || entered {
        wish = Some(Wish::Find(settings.address.trim().to_owned()));
    }
    ui.add_space(6.0);
    if button(ui, "Host a match") {
        let port = DEFAULT_PORT;
        match orbifrag_core::command_line::check_port(port) {
            Ok(()) => wish = Some(Wish::Switch(Mode::Host { port })),
            Err(problem) => status.0 = problem,
        }
    }
    if button(ui, "Practice alone") {
        wish = Some(Wish::Switch(Mode::Solo));
    }
    if button(ui, "Time trial") {
        wish = Some(Wish::Switch(Mode::Trial));
    }
    if button(ui, "Settings") {
        wish = Some(Wish::Open(Screen::Settings));
    }
    if button(ui, "Quit") {
        wish = Some(Wish::Quit);
    }
    wish
}

fn show_pause(
    ui: &mut Ui,
    mode: &Mode,
    status: &ConnectionStatus,
    busy: bool,
    players: &Query<Has<Bot>, With<Player>>,
    bindings: &Bindings,
) -> Option<Wish> {
    let mut wish = None;
    // Still joining, or it went wrong.
    let connected = mode.decides() || status.0.is_empty();
    if connected && button(ui, "Play") {
        wish = Some(Wish::Play);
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
            } => Wish::Find(from.clone()),
            _ => Wish::Switch(mode.clone()),
        };
        #[cfg(target_family = "wasm")]
        let again = Wish::PlayOnline { same_room: true };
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
        slider(
            ui,
            "Field of view",
            &mut settings.field_of_view,
            FIELDS_OF_VIEW,
            "°",
        );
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
