//! Which keys and mouse buttons do what. Players change them in the menu, and they're kept
//! with the other settings, by name, as in `pak = ["Left Shift", "Right Shift"]`.
//!
//! Esc (the menu), F11 (fullscreen) and F3 (where you are) aren't for changing. Enter also
//! means the one on the number pad. In a browser, Ctrl and Alt can't be chosen: a page can't
//! keep Ctrl+W or Alt+Left from the browser, so moving would close the tab or go back.

use std::collections::BTreeMap;

use bevy::{ecs::system::SystemParam, prelude::*};
use serde::{Deserialize, Serialize};

use crate::settings::LocalSettings;

/// What a player can do with a key or a mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Pak,
    Grapple,
    Boots,
    Fire,
    RocketLauncher,
    Shotgun,
    Revolver,
    Hammer,
    Reload,
    RollLeft,
    RollRight,
    Scores,
    Chat,
    Comfort,
    Restart,
    Ghost,
}

impl Action {
    /// In the order the menu lists them.
    pub const ALL: [Action; 21] = [
        Action::Forward,
        Action::Back,
        Action::Left,
        Action::Right,
        Action::Jump,
        Action::Pak,
        Action::Grapple,
        Action::Boots,
        Action::Fire,
        Action::RocketLauncher,
        Action::Shotgun,
        Action::Revolver,
        Action::Hammer,
        Action::Reload,
        Action::RollLeft,
        Action::RollRight,
        Action::Scores,
        Action::Chat,
        Action::Comfort,
        Action::Restart,
        Action::Ghost,
    ];

    /// Its name in the settings file.
    fn id(self) -> &'static str {
        match self {
            Action::Forward => "forward",
            Action::Back => "back",
            Action::Left => "left",
            Action::Right => "right",
            Action::Jump => "jump",
            Action::Pak => "pak",
            Action::Grapple => "grapple",
            Action::Boots => "boots",
            Action::Fire => "shoot",
            Action::RocketLauncher => "rocket_launcher",
            Action::Shotgun => "shotgun",
            Action::Revolver => "revolver",
            Action::Hammer => "hammer",
            Action::Reload => "reload",
            Action::RollLeft => "roll_left",
            Action::RollRight => "roll_right",
            Action::Scores => "scores",
            Action::Chat => "chat",
            Action::Comfort => "comfort",
            Action::Restart => "restart",
            Action::Ghost => "ghost",
        }
    }

    /// What it does, for the menu.
    pub fn describe(self) -> &'static str {
        match self {
            Action::Forward => "Move forward",
            Action::Back => "Move back",
            Action::Left => "Move left",
            Action::Right => "Move right",
            Action::Jump => "Jump (hold to keep hopping)",
            Action::Pak => "Jump pak, where the keys point",
            Action::Grapple => "Grapple (hold)",
            Action::Boots => "Mag boots on/off",
            Action::Fire => "Shoot",
            Action::RocketLauncher => "Rocket launcher",
            Action::Shotgun => "Shotgun",
            Action::Revolver => "Revolver",
            Action::Hammer => "Sledgehammer",
            Action::Reload => "Reload",
            Action::RollLeft => "Roll left, with the boots off",
            Action::RollRight => "Roll right, with the boots off",
            Action::Scores => "Scores (hold)",
            Action::Chat => "Chat",
            Action::Comfort => "Comfort on/off",
            Action::Restart => "Time trial: start again",
            Action::Ghost => "Time trial: ghost on/off",
        }
    }

    fn usual(self) -> Vec<Button> {
        use self::Button::{Key, Mouse};
        match self {
            Action::Forward => vec![Key(KeyCode::KeyW)],
            Action::Back => vec![Key(KeyCode::KeyS)],
            Action::Left => vec![Key(KeyCode::KeyA)],
            Action::Right => vec![Key(KeyCode::KeyD)],
            Action::Jump => vec![Key(KeyCode::Space)],
            Action::Pak => vec![Key(KeyCode::ShiftLeft), Key(KeyCode::ShiftRight)],
            Action::Grapple => vec![Mouse(MouseButton::Middle), Key(KeyCode::KeyC)],
            Action::Boots => vec![Mouse(MouseButton::Right), Key(KeyCode::KeyF)],
            Action::Fire => vec![Mouse(MouseButton::Left)],
            Action::RocketLauncher => vec![Key(KeyCode::Digit1)],
            Action::Shotgun => vec![Key(KeyCode::Digit2)],
            Action::Revolver => vec![Key(KeyCode::Digit3)],
            Action::Hammer => vec![Key(KeyCode::Digit4)],
            Action::Reload => vec![Key(KeyCode::KeyR)],
            Action::RollLeft => vec![Key(KeyCode::KeyQ)],
            Action::RollRight => vec![Key(KeyCode::KeyE)],
            Action::Scores => vec![Key(KeyCode::Tab)],
            Action::Chat => vec![Key(KeyCode::Enter), Key(KeyCode::KeyT)],
            Action::Comfort => vec![Key(KeyCode::KeyV)],
            Action::Restart => vec![Key(KeyCode::KeyB)],
            Action::Ghost => vec![Key(KeyCode::KeyG)],
        }
    }
}

/// A key or a mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Key(KeyCode),
    Mouse(MouseButton),
}

/// Every key that can be given a job, with its name.
const KEY_NAMES: &[(KeyCode, &str)] = &[
    (KeyCode::KeyA, "A"),
    (KeyCode::KeyB, "B"),
    (KeyCode::KeyC, "C"),
    (KeyCode::KeyD, "D"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyI, "I"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
    (KeyCode::KeyL, "L"),
    (KeyCode::KeyM, "M"),
    (KeyCode::KeyN, "N"),
    (KeyCode::KeyO, "O"),
    (KeyCode::KeyP, "P"),
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyS, "S"),
    (KeyCode::KeyT, "T"),
    (KeyCode::KeyU, "U"),
    (KeyCode::KeyV, "V"),
    (KeyCode::KeyW, "W"),
    (KeyCode::KeyX, "X"),
    (KeyCode::KeyY, "Y"),
    (KeyCode::KeyZ, "Z"),
    (KeyCode::Digit0, "0"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
    (KeyCode::Space, "Space"),
    (KeyCode::ShiftLeft, "Left Shift"),
    (KeyCode::ShiftRight, "Right Shift"),
    (KeyCode::ControlLeft, "Left Ctrl"),
    (KeyCode::ControlRight, "Right Ctrl"),
    (KeyCode::AltLeft, "Left Alt"),
    (KeyCode::AltRight, "Right Alt"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Enter, "Enter"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::CapsLock, "Caps Lock"),
    (KeyCode::Backquote, "`"),
    (KeyCode::Minus, "-"),
    (KeyCode::Equal, "="),
    (KeyCode::BracketLeft, "["),
    (KeyCode::BracketRight, "]"),
    (KeyCode::Backslash, "\\"),
    (KeyCode::Semicolon, ";"),
    (KeyCode::Quote, "'"),
    (KeyCode::Comma, ","),
    (KeyCode::Period, "."),
    (KeyCode::Slash, "/"),
    (KeyCode::ArrowUp, "Up"),
    (KeyCode::ArrowDown, "Down"),
    (KeyCode::ArrowLeft, "Left"),
    (KeyCode::ArrowRight, "Right"),
    (KeyCode::Insert, "Insert"),
    (KeyCode::Delete, "Delete"),
    (KeyCode::Home, "Home"),
    (KeyCode::End, "End"),
    (KeyCode::PageUp, "Page Up"),
    (KeyCode::PageDown, "Page Down"),
    (KeyCode::NumpadAdd, "Numpad +"),
    (KeyCode::NumpadSubtract, "Numpad -"),
    (KeyCode::NumpadMultiply, "Numpad *"),
    (KeyCode::NumpadDivide, "Numpad /"),
    (KeyCode::NumpadDecimal, "Numpad ."),
    (KeyCode::F1, "F1"),
    (KeyCode::F2, "F2"),
    (KeyCode::F4, "F4"),
    (KeyCode::F5, "F5"),
    (KeyCode::F6, "F6"),
    (KeyCode::F7, "F7"),
    (KeyCode::F8, "F8"),
    (KeyCode::F9, "F9"),
    (KeyCode::F10, "F10"),
    (KeyCode::F12, "F12"),
    (KeyCode::Numpad0, "Numpad 0"),
    (KeyCode::Numpad1, "Numpad 1"),
    (KeyCode::Numpad2, "Numpad 2"),
    (KeyCode::Numpad3, "Numpad 3"),
    (KeyCode::Numpad4, "Numpad 4"),
    (KeyCode::Numpad5, "Numpad 5"),
    (KeyCode::Numpad6, "Numpad 6"),
    (KeyCode::Numpad7, "Numpad 7"),
    (KeyCode::Numpad8, "Numpad 8"),
    (KeyCode::Numpad9, "Numpad 9"),
];

const MOUSE_NAMES: [(MouseButton, &str); 5] = [
    (MouseButton::Left, "Left click"),
    (MouseButton::Right, "Right click"),
    (MouseButton::Middle, "Middle click"),
    (MouseButton::Back, "Mouse 4"),
    (MouseButton::Forward, "Mouse 5"),
];

impl Button {
    /// None for a key that has no name here, which can't be given a job.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Button::Key(key) => KEY_NAMES.iter().find(|(it, _)| *it == key).map(|it| it.1),
            Button::Mouse(button) => MOUSE_NAMES
                .iter()
                .find(|(it, _)| *it == button)
                .map(|it| it.1),
        }
    }

    fn named(name: &str) -> Option<Button> {
        let key = KEY_NAMES
            .iter()
            .find(|(_, it)| it.eq_ignore_ascii_case(name));
        let mouse = MOUSE_NAMES
            .iter()
            .find(|(_, it)| it.eq_ignore_ascii_case(name));
        key.map(|(key, _)| Button::Key(*key))
            .or(mouse.map(|(button, _)| Button::Mouse(*button)))
    }
}

/// At most this many buttons for each action.
pub const SLOTS: usize = 2;

/// The buttons for each action. Kept by name, and what can't be read gets the usual buttons.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    from = "BTreeMap<String, Vec<String>>",
    into = "BTreeMap<String, Vec<String>>"
)]
pub struct Bindings(BTreeMap<Action, Vec<Button>>);

impl Default for Bindings {
    fn default() -> Self {
        Bindings(Action::ALL.map(|action| (action, action.usual())).into())
    }
}

impl From<BTreeMap<String, Vec<String>>> for Bindings {
    fn from(names: BTreeMap<String, Vec<String>>) -> Self {
        let mut bindings = Bindings::default();
        for action in Action::ALL {
            if let Some(names) = names.get(action.id()) {
                let mut buttons: Vec<Button> =
                    names.iter().filter_map(|it| Button::named(it)).collect();
                buttons.dedup();
                buttons.truncate(SLOTS);
                bindings.0.insert(action, buttons);
            }
        }
        bindings
    }
}

impl From<Bindings> for BTreeMap<String, Vec<String>> {
    fn from(bindings: Bindings) -> Self {
        (bindings.0.into_iter())
            .map(|(action, buttons)| {
                let names = buttons.iter().filter_map(|it| it.name()).map(String::from);
                (action.id().to_string(), names.collect())
            })
            .collect()
    }
}

impl Bindings {
    pub fn buttons(&self, action: Action) -> &[Button] {
        self.0.get(&action).map_or(&[], Vec::as_slice)
    }

    /// Puts a button in an action's slot. Other actions keep it too: one button can do several
    /// things. In the same action it's only kept once.
    pub fn set(&mut self, action: Action, slot: usize, button: Button) {
        let buttons = self.0.entry(action).or_default();
        let mut slots: [Option<Button>; SLOTS] = std::array::from_fn(|i| buttons.get(i).copied());
        for it in &mut slots {
            if *it == Some(button) {
                *it = None;
            }
        }
        slots[slot.min(SLOTS - 1)] = Some(button);
        *buttons = slots.into_iter().flatten().collect();
    }

    /// The other actions that the button does too.
    pub fn also(&self, action: Action, button: Button) -> Vec<Action> {
        (self.0.iter())
            .filter(|(other, buttons)| **other != action && buttons.contains(&button))
            .map(|(other, _)| *other)
            .collect()
    }

    pub fn clear(&mut self, action: Action, slot: usize) {
        let buttons = self.0.entry(action).or_default();
        if slot < buttons.len() {
            buttons.remove(slot);
        }
    }

    /// The buttons for the action, for the menu: "Middle click, C". Empty if there are none.
    pub fn names(&self, action: Action) -> String {
        let names: Vec<_> = self
            .buttons(action)
            .iter()
            .filter_map(|it| it.name())
            .collect();
        names.join(", ")
    }
}

/// What the player's buttons are doing now, by action.
#[derive(SystemParam)]
pub struct Actions<'w> {
    settings: Res<'w, LocalSettings>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
}

impl Actions<'_> {
    pub fn pressed(&self, action: Action) -> bool {
        pressed(&self.settings.keys, action, &self.keys, &self.mouse)
    }

    pub fn just_pressed(&self, action: Action) -> bool {
        just_pressed(&self.settings.keys, action, &self.keys, &self.mouse)
    }

    /// Down now, or for a moment during this frame: at a low frame rate, a quick tap can
    /// start and end within one frame.
    pub fn held(&self, action: Action) -> bool {
        self.pressed(action) || self.just_pressed(action)
    }

    /// 1 for the first action, -1 for the second, 0 for both or neither.
    pub fn axis(&self, positive: Action, negative: Action) -> f32 {
        f32::from(self.pressed(positive)) - f32::from(self.pressed(negative))
    }
}

fn any(
    bindings: &Bindings,
    action: Action,
    key_is: impl Fn(KeyCode) -> bool,
    mouse_is: impl Fn(MouseButton) -> bool,
) -> bool {
    (bindings.buttons(action).iter()).any(|button| match *button {
        Button::Key(KeyCode::Enter) => key_is(KeyCode::Enter) || key_is(KeyCode::NumpadEnter),
        Button::Key(key) => key_is(key),
        Button::Mouse(button) => mouse_is(button),
    })
}

/// For systems that also change the keys, and so can't have [`Actions`].
pub fn pressed(
    bindings: &Bindings,
    action: Action,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
) -> bool {
    any(
        bindings,
        action,
        |it| keys.pressed(it),
        |it| mouse.pressed(it),
    )
}

pub fn just_pressed(
    bindings: &Bindings,
    action: Action,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
) -> bool {
    any(
        bindings,
        action,
        |it| keys.just_pressed(it),
        |it| mouse.just_pressed(it),
    )
}

/// The first button that went down in this frame and can be given a job.
pub fn just_pressed_button(
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
) -> Option<Button> {
    let keys = keys.get_just_pressed().map(|it| Button::Key(*it));
    let mouse = mouse.get_just_pressed().map(|it| Button::Mouse(*it));
    keys.chain(mouse)
        .filter(|it| !(cfg!(target_family = "wasm") && browser_keeps(*it)))
        .find(|it| it.name().is_some())
}

fn browser_keeps(button: Button) -> bool {
    use KeyCode::{AltLeft, AltRight, ControlLeft, ControlRight};
    matches!(
        button,
        Button::Key(ControlLeft | ControlRight | AltLeft | AltRight)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_are_kept_by_name_and_what_is_unreadable_gets_the_usual() {
        let mut bindings = Bindings::default();
        bindings.set(Action::Jump, 1, Button::Mouse(MouseButton::Back));
        let names: BTreeMap<String, Vec<String>> = bindings.clone().into();
        assert_eq!(names["jump"], ["Space", "Mouse 4"]);
        assert_eq!(names["pak"], ["Left Shift", "Right Shift"]);
        assert_eq!(Bindings::from(names), bindings);

        let typed = BTreeMap::from([
            (
                "jump".to_string(),
                vec!["space".to_string(), "Nonsense".into()],
            ),
            ("shoot".to_string(), vec![]),
        ]);
        let read = Bindings::from(typed);
        assert_eq!(read.buttons(Action::Jump), [Button::Key(KeyCode::Space)]);
        assert!(read.buttons(Action::Fire).is_empty());
        assert_eq!(read.buttons(Action::Pak), Action::Pak.usual());
    }

    #[test]
    fn a_button_can_do_several_things_but_is_kept_once_for_each() {
        let c = Button::Key(KeyCode::KeyC);
        let mut bindings = Bindings::default();
        bindings.set(Action::Jump, 0, c);
        assert_eq!(bindings.buttons(Action::Jump), [c]);
        assert_eq!(
            bindings.buttons(Action::Grapple),
            [Button::Mouse(MouseButton::Middle), c]
        );
        assert_eq!(bindings.also(Action::Jump, c), [Action::Grapple]);

        // Into the other slot of the same action: moves there.
        bindings.set(Action::Grapple, 0, c);
        assert_eq!(bindings.buttons(Action::Grapple), [c]);
        // Into an empty second slot, and over a full one.
        let f = Button::Key(KeyCode::KeyF);
        bindings.set(Action::Grapple, 1, f);
        assert_eq!(bindings.buttons(Action::Grapple), [c, f]);
        let g = Button::Key(KeyCode::KeyG);
        bindings.set(Action::Grapple, 0, g);
        assert_eq!(bindings.buttons(Action::Grapple), [g, f]);
        bindings.set(Action::Grapple, 1, g);
        assert_eq!(bindings.buttons(Action::Grapple), [g]);
        assert_eq!(
            bindings.buttons(Action::Boots),
            [Button::Mouse(MouseButton::Right), f]
        );

        bindings.clear(Action::Jump, 0);
        assert!(bindings.buttons(Action::Jump).is_empty());
    }

    #[test]
    fn changed_keys_are_kept_with_the_settings() {
        let mut settings = LocalSettings::default();
        settings
            .keys
            .set(Action::Fire, 1, Button::Key(KeyCode::KeyV));
        settings.keys.clear(Action::Grapple, 0);
        let text = toml::to_string(&settings).unwrap();
        assert!(text.contains("shoot = [\"Left click\", \"V\"]"), "{text}");
        let read: LocalSettings = toml::from_str(&text).unwrap();
        assert_eq!(read, settings);

        // Files from before there were keys get the usual ones.
        let old: LocalSettings = toml::from_str("volume = 0.5\n").unwrap();
        assert_eq!(old.keys, Bindings::default());
    }

    #[test]
    fn the_browser_keeps_ctrl_and_alt() {
        assert!(browser_keeps(Button::Key(KeyCode::ControlLeft)));
        assert!(!browser_keeps(Button::Key(KeyCode::ShiftLeft)));
    }

    #[test]
    fn every_key_has_its_own_name() {
        for (index, (key, name)) in KEY_NAMES.iter().enumerate() {
            assert!(
                !KEY_NAMES[..index]
                    .iter()
                    .any(|(k, n)| k == key || n.eq_ignore_ascii_case(name)),
                "{name}"
            );
            assert!(
                !MOUSE_NAMES
                    .iter()
                    .any(|(_, n)| n.eq_ignore_ascii_case(name)),
                "{name}"
            );
        }
        for action in Action::ALL {
            for button in action.usual() {
                assert!(button.name().is_some(), "{button:?}");
            }
        }
    }
}
