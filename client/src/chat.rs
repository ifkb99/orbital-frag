//! Talking to the others: Enter or T opens a line at the bottom, Enter sends it and Esc
//! closes it. What everyone says shows in the top right, above the kill feed, for a few
//! seconds. The host passes lines on under the name it knows the sender by.
//!
//! Lines that start with `/` are commands ([`HELP`]). This machine does what it can by itself,
//! such as `/mute NAME`, and sends the others to the host (`pass_on_chat` in `host.rs`), who
//! answers in the chat.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use lightyear::prelude::{Client, MessageSender};
use orbifrag_core::{
    host::LONGEST_LINE,
    net::{Chat, Say, SayChannel},
};

use crate::{
    input::is_captured,
    keys::{self, Action},
    settings::LocalSettings,
    vote::{self, Pick},
};

/// Every command there is, for `/help`.
const HELP: &str = "\
/rtv  ask for a vote on the map, also during a match
/1 to /9  vote for a map
/mute NAME, /unmute NAME  hide what they say";

pub fn plugin(app: &mut App) {
    app.init_resource::<Typing>()
        .init_resource::<Muted>()
        .add_message::<Typed>()
        .add_systems(Update, (send_lines, vote::vote, show_chat).chain());
}

/// The line being typed, while there is one. Then the keys are for typing, not for playing.
#[derive(Resource, Default)]
pub struct Typing(pub Option<String>);

impl Typing {
    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }
}

/// Names whose lines this machine doesn't show, in lower case.
#[derive(Resource, Default)]
struct Muted(Vec<String>);

/// A line that was finished with Enter.
#[derive(Message)]
pub struct Typed(String);

/// Lines lately, newest last, with their age in seconds.
#[derive(Component, Default)]
pub struct ChatLog(Vec<(String, f32)>);

impl ChatLog {
    /// Shown while nobody types.
    const LINES: usize = 5;
    const SECONDS: f32 = 10.0;
    /// Shown while typing, however old.
    const LINES_TYPING: usize = 10;
}

/// The line at the bottom, while typing.
#[derive(Component)]
struct Draft;

/// Where lines appear: in the top right, above the kill feed, which the HUD puts after it.
pub fn log() -> impl Bundle {
    (
        ChatLog::default(),
        Text::default(),
        TextFont::from_font_size(16.0),
        TextColor(Color::srgb(0.85, 0.92, 1.0)),
        TextLayout::justify(Justify::Right),
        Node {
            margin: UiRect::bottom(px(6)),
            ..default()
        },
    )
}

pub fn draft() -> impl Bundle {
    (
        Draft,
        Text::default(),
        TextFont::from_font_size(18.0),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        Node {
            padding: UiRect::axes(px(8), px(4)),
            ..default()
        },
        Visibility::Hidden,
    )
}

/// Before the keys are read for playing, so that they can be kept from it. Runs with the
/// rest of [`crate::input`].
pub fn type_line(
    mut typing: ResMut<Typing>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    settings: Res<LocalSettings>,
    mut pressed: MessageReader<KeyboardInput>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mut typed: MessageWriter<Typed>,
) {
    let pressed: Vec<KeyboardInput> = (pressed.read())
        .filter(|it| it.state == ButtonState::Pressed)
        .cloned()
        .collect();
    let Some(line) = &mut typing.0 else {
        // Only while playing, and the key that opens it isn't part of the line.
        let opens = keys::just_pressed(&settings.keys, Action::Chat, &keys, &mouse);
        if is_captured(&cursor) && opens {
            typing.0 = Some(String::new());
        }
        return;
    };
    // The mouse went: Esc in a browser, or another window.
    if !is_captured(&cursor) {
        typing.0 = None;
        return;
    }
    for key in pressed {
        match &key.logical_key {
            Key::Enter => {
                let line = std::mem::take(line);
                typing.0 = None;
                if !line.trim().is_empty() {
                    typed.write(Typed(line));
                }
                return;
            }
            Key::Escape => {
                typing.0 = None;
                // Closes the line, not the game.
                keys.clear_just_pressed(KeyCode::Escape);
                return;
            }
            Key::Backspace => {
                line.pop();
            }
            _ => {
                let text = key.text.as_deref().unwrap_or_default();
                // Only what the font has, as the host keeps no more.
                for c in text.chars().filter(|c| c.is_ascii_graphic() || *c == ' ') {
                    if line.chars().count() < LONGEST_LINE {
                        line.push(c);
                    }
                }
            }
        }
    }
}

/// To the host, unless it's a command that this machine can do by itself.
fn send_lines(
    mut typed: MessageReader<Typed>,
    mut connections: Query<&mut MessageSender<Say>, With<Client>>,
    mut muted: ResMut<Muted>,
    mut picks: MessageWriter<Pick>,
    mut chat: MessageWriter<Chat>,
) {
    let mut tell = |text: String| {
        chat.write(Chat { from: None, text });
    };
    for Typed(line) in typed.read() {
        let line = line.trim();
        if let Some(command) = line.strip_prefix('/') {
            let (word, rest) = command.split_once(' ').unwrap_or((command, ""));
            let name = rest.trim();
            match (word.to_lowercase().as_str(), name) {
                ("help" | "?" | "", _) => {
                    tell(HELP.into());
                    continue;
                }
                ("mute", name) if !name.is_empty() => {
                    let lower = name.to_lowercase();
                    if !muted.0.contains(&lower) {
                        muted.0.push(lower);
                    }
                    tell(format!("Muted {name}. /unmute {name} to see them again."));
                    continue;
                }
                ("unmute", name) if !name.is_empty() => {
                    muted.0.retain(|it| *it != name.to_lowercase());
                    tell(format!("You see what {name} says again."));
                    continue;
                }
                ("mute" | "unmute", _) => {
                    tell(format!("Whom? For example: /{word} Ana"));
                    continue;
                }
                (number, "") if number.bytes().all(|it| it.is_ascii_digit()) => {
                    picks.write(Pick(number.parse().unwrap_or(0)));
                    continue;
                }
                // The host knows more.
                _ => {}
            }
        }
        let mut sent = false;
        for mut sender in &mut connections {
            sender.send::<SayChannel>(Say {
                text: line.to_owned(),
            });
            sent = true;
        }
        if !sent {
            tell("Nobody hears you here.".into());
        }
    }
}

fn show_chat(
    mut heard: MessageReader<Chat>,
    muted: Res<Muted>,
    typing: Res<Typing>,
    time: Res<Time>,
    mut log: Query<(&mut ChatLog, &mut Text), Without<Draft>>,
    mut draft: Query<(&mut Text, &mut Visibility), With<Draft>>,
) {
    let heard: Vec<String> = (heard.read())
        .filter(|it| (it.from.as_ref()).is_none_or(|from| !muted.0.contains(&from.to_lowercase())))
        .map(|it| match &it.from {
            Some(from) => format!("{from}: {}", it.text),
            None => it.text.clone(),
        })
        .collect();
    let dt = time.delta_secs();
    for (mut log, mut text) in &mut log {
        for (_, age) in &mut log.0 {
            *age += dt;
        }
        log.0.extend(heard.iter().map(|line| (line.clone(), 0.0)));
        let extra = log.0.len().saturating_sub(ChatLog::LINES_TYPING);
        log.0.drain(..extra);
        let shown: Vec<&str> = if typing.is_open() {
            log.0.iter().map(|(line, _)| line.as_str()).collect()
        } else {
            let recent: Vec<&str> = (log.0.iter())
                .filter(|(_, age)| *age < ChatLog::SECONDS)
                .map(|(line, _)| line.as_str())
                .collect();
            let skip = recent.len().saturating_sub(ChatLog::LINES);
            recent[skip..].to_vec()
        };
        let shown = shown.join("\n");
        if text.0 != shown {
            text.0 = shown;
        }
    }
    for (mut text, mut visibility) in &mut draft {
        let (wanted, shown) = match &typing.0 {
            Some(line) => (format!("Say: {line}_"), Visibility::Visible),
            None => (String::new(), Visibility::Hidden),
        };
        if text.0 != wanted {
            text.0 = wanted;
        }
        visibility.set_if_neq(shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &mut App, code: KeyCode, key: Key, text: Option<&str>) {
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(code);
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window,
        });
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(code);
        keys.clear();
    }

    fn typing_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<LocalSettings>()
            .add_message::<KeyboardInput>()
            .add_message::<Chat>()
            .add_plugins((plugin, vote::plugin))
            .add_systems(PreUpdate, type_line);
        let mut cursor = CursorOptions::default();
        crate::input::set_captured(&mut cursor, true);
        app.world_mut()
            .spawn((Window::default(), PrimaryWindow, cursor));
        app.update();
        app
    }

    fn typed(app: &mut App) -> Option<String> {
        app.world().resource::<Typing>().0.clone()
    }

    #[test]
    fn t_opens_a_line_without_typing_itself_and_enter_sends_it() {
        let mut app = typing_app();
        press(
            &mut app,
            KeyCode::KeyT,
            Key::Character("t".into()),
            Some("t"),
        );
        assert_eq!(typed(&mut app).as_deref(), Some(""));
        for (code, c) in [(KeyCode::KeyG, "G"), (KeyCode::KeyG, "g")] {
            press(&mut app, code, Key::Character(c.into()), Some(c));
        }
        press(&mut app, KeyCode::Space, Key::Space, Some(" "));
        press(
            &mut app,
            KeyCode::Digit1,
            Key::Character("!".into()),
            Some("!"),
        );
        press(&mut app, KeyCode::Backspace, Key::Backspace, None);
        assert_eq!(typed(&mut app).as_deref(), Some("Gg "));
        press(&mut app, KeyCode::Enter, Key::Enter, Some("\r"));
        assert_eq!(typed(&mut app), None);
        // Nobody to send it to in this test, so the game says so.
        app.update();
        let log = app.world().resource::<Messages<Chat>>();
        let mut reader = log.get_cursor();
        let said: Vec<_> = reader.read(log).map(|it| it.text.clone()).collect();
        assert_eq!(said, ["Nobody hears you here."]);
    }

    #[test]
    fn muted_people_are_not_shown() {
        let mut app = typing_app();
        app.world_mut().spawn(log());
        let line = |from: &str, text: &str| Chat {
            from: Some(from.into()),
            text: text.into(),
        };
        app.world_mut().write_message(Typed("/mute ana 2".into()));
        app.update();
        app.world_mut().write_message(line("Ana 2", "boo"));
        app.world_mut().write_message(line("Ana", "hi"));
        app.update();
        app.world_mut().write_message(Typed("/unmute Ana 2".into()));
        app.update();
        app.world_mut().write_message(line("Ana 2", "back"));
        app.update();
        let shown = app
            .world_mut()
            .query_filtered::<&Text, With<ChatLog>>()
            .single(app.world())
            .unwrap()
            .0
            .clone();
        assert_eq!(
            shown,
            "Muted ana 2. /unmute ana 2 to see them again.\n\
             Ana: hi\n\
             You see what Ana 2 says again.\n\
             Ana 2: back"
        );
    }

    #[test]
    fn commands_are_answered_and_not_said() {
        let mut app = typing_app();
        app.world_mut().spawn(log());
        let ballot = |open| orbifrag_core::vote::Ballot {
            open,
            closes_at: Some(500),
            choices: ["Arch", "Shoal"]
                .map(|it| orbifrag_core::vote::Choice {
                    title: it.to_owned().into(),
                    ..default()
                })
                .into(),
            ..default()
        };
        let mut answer = |line: &str, open: bool| {
            let world = app.world_mut();
            let shared = world.query::<&mut orbifrag_core::vote::Ballot>();
            match { shared }.iter_mut(world).next() {
                Some(mut it) => *it = ballot(open),
                None => {
                    world.spawn(ballot(open));
                }
            }
            app.world_mut().write_message(Typed(line.into()));
            app.update();
            let mine = app.world().resource::<vote::MyVote>().0;
            let mut logs = app.world_mut().query::<&mut ChatLog>();
            let mut log = logs.single_mut(app.world_mut()).unwrap();
            let lines: Vec<String> = log.0.drain(..).map(|it| it.0).collect();
            (lines.join("|"), mine)
        };
        assert_eq!(answer("/help", false).0, HELP);
        assert_eq!(answer("/HELP", false).0, HELP);
        assert_eq!(answer("/mute", false).0, "Whom? For example: /mute Ana");
        let none = "There's no vote right now. /rtv asks for one.";
        assert_eq!(answer("/2", false), (none.into(), None));
        let voted = "You voted for Shoal.";
        assert_eq!(answer("/2", true), (voted.into(), Some(1)));
        for wrong in ["/0", "/3", "/99999999999999999999"] {
            assert_eq!(answer(wrong, true), ("Type /1 to /2.".into(), Some(1)));
        }
        // Up to the host, who isn't there.
        assert_eq!(answer("/rtv", true).0, "Nobody hears you here.");
    }

    #[test]
    fn escape_closes_the_line_and_keeps_the_mouse() {
        let mut app = typing_app();
        press(&mut app, KeyCode::Enter, Key::Enter, Some("\r"));
        assert!(typed(&mut app).is_some());
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Escape,
            logical_key: Key::Escape,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
        assert_eq!(typed(&mut app), None);
        // So whatever releases the mouse on Esc doesn't see it.
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Escape));
    }
}
