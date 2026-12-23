//! The rooms of a server with a website, for the menu. The page around the browser's game shows
//! the same list before the game starts (`web/index.html`).

use bevy::{prelude::*, window::PrimaryWindow};
use bevy_egui::egui::{self, Button, RichText, Ui};
use serde::Deserialize;

#[cfg(not(target_family = "wasm"))]
use crate::link::Link;
use crate::{
    play::Mode,
    update::{Job, finished},
};

/// What the server's doorman says (`server/src/doorman.rs`).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Listing {
    /// How many people fit in each.
    places: u32,
    /// How many there can be at most.
    most_rooms: usize,
    pub rooms: Vec<Room>,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Room {
    pub name: String,
    map: String,
    people: u32,
    bots: u32,
}

/// Whether a room could be called this. The page has the same rule.
pub fn is_name(text: &str) -> bool {
    (2..=20).contains(&text.len()) && text.bytes().all(|it| it.is_ascii_alphabetic())
}

/// "Vesta" for "vesta".
#[cfg(not(target_family = "wasm"))]
pub fn title(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let mut letters = lower.chars();
    let first = letters.next().map(|it| it.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

impl Listing {
    /// None if it isn't one. It may come from anyone's website, so what makes no sense stays out.
    pub fn read(text: &str) -> Option<Self> {
        /// No server has more.
        const MOST: usize = 16;
        const LONGEST: usize = 24;

        let mut listing: Self = serde_json::from_str(text).ok()?;
        listing.rooms.retain(|room| is_name(&room.name));
        listing.rooms.truncate(MOST);
        for room in &mut listing.rooms {
            room.map = room.map.chars().take(LONGEST).collect();
        }
        Some(listing)
    }

    fn is_full(&self, room: &Room) -> bool {
        room.people >= self.places
    }

    /// What to say above the rooms.
    fn summary(&self) -> String {
        let people: u32 = (self.rooms.iter()).fold(0, |sum, it| sum.saturating_add(it.people));
        let all_full = !self.rooms.is_empty() && self.rooms.iter().all(|it| self.is_full(it));
        match people {
            _ if all_full && self.rooms.len() < self.most_rooms => {
                "All rooms are full. Another opens for you.".into()
            }
            _ if all_full => "All rooms are full right now.".into(),
            0 => "Nobody is playing right now.".into(),
            1 => "1 person is playing right now.".into(),
            _ => format!("{people} people are playing right now."),
        }
    }
}

impl Room {
    fn who(&self) -> String {
        let count = |number, one, many| match number {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{number} {many}")),
        };
        let people = count(self.people, "person", "people");
        let bots = count(self.bots, "bot", "bots");
        let all: Vec<_> = people.into_iter().chain(bots).collect();
        match all.is_empty() {
            true => "empty".into(),
            false => all.join(", "),
        }
    }
}

/// The list, for as long as the menu is there.
#[derive(Resource, Default)]
pub struct RoomList {
    /// Whose rooms the menu wants to show. Browsers only have one website.
    #[cfg(not(target_family = "wasm"))]
    pub of: Option<Link>,
    /// Whose rooms are asked for or shown now.
    #[cfg(not(target_family = "wasm"))]
    asked: Option<Link>,
    pub listing: Option<Listing>,
    /// Whether that's the answer, and not just nothing yet.
    answered: bool,
    job: Option<Job<Option<Listing>>>,
    /// In seconds since the game started.
    next: f32,
}

impl RoomList {
    /// Not while another website is being typed.
    #[cfg(not(target_family = "wasm"))]
    pub fn at(&self, site: &Link) -> Option<&Listing> {
        let asked = self.asked.as_ref()?;
        self.listing.as_ref().filter(|_| asked.is_same_site(site))
    }

    /// What to say while there's nothing to list.
    pub fn why_empty(&self) -> &'static str {
        if self.answered {
            "No list of rooms there right now."
        } else {
            "Looking for rooms..."
        }
    }

    /// When it turned out to be wrong.
    pub fn look_now(&mut self) {
        self.next = 0.0;
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<RoomList>().add_systems(Update, look);
}

fn look(
    mut list: ResMut<RoomList>,
    mode: Res<Mode>,
    time: Res<Time<Real>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
) {
    /// Seconds between questions. The website allows two in a second from each visitor.
    const PAUSE: f32 = 5.0;
    /// The same for a website without rooms, or none at all.
    const LONG_PAUSE: f32 = 30.0;

    let now = time.elapsed_secs();
    if let Some(found) = finished(&mut list.job) {
        list.next = now + if found.is_some() { PAUSE } else { LONG_PAUSE };
        list.listing = found;
        list.answered = true;
    }
    let is_seen = window.is_some_and(|window| window.focused);
    if *mode != Mode::Menu || !is_seen || list.job.is_some() {
        return;
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let changed = match (&list.of, &list.asked) {
            (Some(of), Some(asked)) => !of.is_same_site(asked),
            (of, asked) => of.is_some() != asked.is_some(),
        };
        if changed {
            list.listing = None;
            list.answered = false;
            list.asked = list.of.clone();
        }
        if let Some(site) = list.asked.clone()
            && (changed || now >= list.next)
        {
            list.job = Some(std::thread::spawn(move || crate::website::rooms(&site)));
        }
    }
    #[cfg(target_family = "wasm")]
    if now >= list.next {
        let ask = async { Listing::read(&crate::web_page::rooms().await?) };
        list.job = Some(bevy::tasks::IoTaskPool::get().spawn(ask));
    }
}

/// Every room with a button to join it. Gives back the one that was clicked.
///
/// The list arrives when the menu has been there for a moment, and changes later. So it has a
/// box that's always the same size, or the buttons below would move just as you click them.
pub fn show(ui: &mut Ui, listing: Option<&Listing>, why_empty: &str) -> Option<String> {
    /// The line above the rooms, and four of them. More than that scroll.
    const HEIGHT: f32 = 152.0;
    const ROOM: f32 = 28.0;

    let mut clicked = None;
    let frame = egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(3.0)
        .inner_margin(6.0);
    frame.show(ui, |ui| {
        let size = egui::vec2(ui.available_width(), HEIGHT);
        let (_, place) = ui.allocate_space(size);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(place));
        ui.spacing_mut().item_spacing.y = 5.0;
        let Some(listing) = listing else {
            ui.centered_and_justified(|ui| ui.label(RichText::new(why_empty).weak()));
            return;
        };
        ui.vertical_centered(|ui| ui.label(listing.summary()));
        egui::ScrollArea::vertical()
            .id_salt("rooms")
            .auto_shrink(false)
            .show(ui, |ui| {
                for room in &listing.rooms {
                    let full = listing.is_full(room);
                    let who = match full {
                        true => format!("{}, full", room.who()),
                        false => room.who(),
                    };
                    let name = RichText::new(&room.name).strong();
                    let button = Button::new((name, RichText::new(&room.map))).right_text(who);
                    let size = [ui.available_width(), ROOM];
                    let shown = ui.add_enabled_ui(!full, |ui| ui.add_sized(size, button));
                    if shown.inner.clicked() {
                        clicked = Some(room.name.clone());
                    }
                }
            });
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_says_what_goes_on() {
        // Just as the doorman writes it.
        let list = |rooms: &str| {
            Listing::read(&format!(
                "{{\"protocol\": \"b17\", \"places\": 8, \"most_rooms\": 2, \"rooms\": [{rooms}]}}\n"
            ))
            .unwrap()
        };
        let room = |name: &str, people: u32| {
            format!(
                "{{\"name\": \"{name}\", \"map\": \"Two Worlds\", \"people\": {people}, \"bots\": 1}}"
            )
        };
        assert_eq!(list("").summary(), "Nobody is playing right now.");
        let one = list(&room("Ceres", 1));
        assert_eq!(one.summary(), "1 person is playing right now.");
        assert_eq!(one.rooms[0].who(), "1 person, 1 bot");
        assert!(list(&room("Ceres", 8)).summary().contains("Another opens"));
        let both = list(&format!("{}, {}", room("Ceres", 8), room("Vesta", 8)));
        assert_eq!(both.summary(), "All rooms are full right now.");
        assert_eq!(list(&room("../token", 1)).rooms, []);
        assert_eq!(Listing::read("<!doctype html>"), None);
        assert_eq!(title("vESTA"), "Vesta");
    }

    #[test]
    fn the_list_never_moves_what_is_below_it() {
        let room = |i: usize| Room {
            name: format!("Room{i}"),
            map: "Arch".into(),
            people: 1,
            bots: 2,
        };
        let height = |rooms: Option<usize>| {
            let listing = rooms.map(|count| Listing {
                places: 8,
                most_rooms: 16,
                rooms: (0..count).map(room).collect(),
            });
            let mut height = 0.0;
            let mut output = egui::Context::default().run_ui(default(), |ui| {
                ui.set_width(300.0);
                let before = ui.next_widget_position().y;
                show(ui, listing.as_ref(), "Looking for rooms...");
                height = ui.next_widget_position().y - before;
            });
            // egui wants to know that nobody is going to draw this.
            output.textures_delta.clear();
            height
        };
        let waiting = height(None);
        assert!(waiting > 100.0);
        for rooms in [0, 1, 4, 16] {
            assert_eq!(height(Some(rooms)), waiting, "{rooms} rooms");
        }
    }
}
