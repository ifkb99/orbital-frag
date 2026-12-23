//! The debug menu: sliders for [`Tuning`], shown next to the menu during a match. Whoever
//! joined can see the host's settings here, but not change them.

use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use bevy_egui::{
    EguiContexts, EguiPlugin, EguiPrimaryContextPass,
    egui::{self, Slider, SliderClamping},
};

#[cfg(not(target_family = "wasm"))]
use orbifrag_core::config;
use orbifrag_core::{
    bots::fighter::Fighter,
    map::{Map, MapTrouble},
    player::LocalPlayer,
    rules::Phase,
    tuning::Tuning,
};

use crate::{input::is_captured, play::Mode, scenery::Streaks, trails::Trails};

/// About how much room it takes.
pub const WIDTH: f32 = 350.0;

pub fn plugin(app: &mut App) {
    app.add_plugins(EguiPlugin::default())
        .add_systems(EguiPrimaryContextPass, show);
}

/// As big as what's in it, unless the window is too small for that.
/// `taken` is the height that something else on the screen needs.
pub fn scroll_if_needed(ui: &mut egui::Ui, taken: f32, contents: impl FnOnce(&mut egui::Ui)) {
    let room = ui.ctx().content_rect().height() - 80.0 - taken;
    egui::ScrollArea::vertical()
        .max_height(room)
        .show(ui, contents);
}

pub fn show(
    mut contexts: EguiContexts,
    mut tuning: ResMut<Tuning>,
    cursor: Single<&CursorOptions, With<PrimaryWindow>>,
    mode: Res<Mode>,
    playing: Option<Single<(), With<Phase>>>,
    map: Res<Map>,
    trouble: Res<MapTrouble>,
    player: Option<Single<&Transform, With<LocalPlayer>>>,
    bots: Query<(&Name, &Fighter)>,
    (mut trails, mut streaks): (ResMut<Trails>, ResMut<Streaks>),
    mut message: Local<String>,
    screen: Res<crate::menu::Screen>,
) -> Result {
    // The keys screen needs the room.
    // And in the time trial everyone plays by the same ones.
    let playing = playing.is_some() && *mode != Mode::Trial;
    if is_captured(&cursor) || !playing || *screen == crate::menu::Screen::Keys {
        message.clear();
        return Ok(());
    }
    // Only a real change should mark the settings as changed.
    let mut edited = tuning.clone();
    let (mut new_trails, mut new_streaks) = (*trails, *streaks);
    egui::Window::new("Tuning")
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .auto_sized()
        .show(contexts.ctx_mut()?, |ui| {
            scroll_if_needed(ui, 0.0, |ui| {
                if let Some(body) = &player {
                    // As you would write it in the file, for whoever edits it.
                    let place = map.describe(body.translation);
                    let [latitude, longitude] = place.at;
                    let mut line = format!(
                        "on = \"{}\", at = [{latitude:.0}, {longitude:.0}]",
                        place.on
                    );
                    if place.height > 0.2 {
                        line += &format!(", height = {:.1}", place.height);
                    }
                    ui.label("You're here, as map.toml puts it:");
                    ui.monospace(line);
                }
                for (name, fighter) in &bots {
                    ui.label(format!("{name}: {}", fighter.why));
                }
                if mode.decides() && !trouble.0.is_empty() {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        format!("Can't use map.toml:\n{}", trouble.0),
                    );
                }
                if !mode.decides() {
                    ui.label("The host decides these.");
                    ui.disable();
                }
                let mut settings = edited.settings().into_iter().peekable();
                while let Some(section) = settings.peek().map(|setting| setting.section) {
                    egui::CollapsingHeader::new(section)
                        .default_open(true)
                        .show(ui, |ui| {
                            while let Some(setting) =
                                settings.next_if(|next| next.section == section)
                            {
                                ui.add(
                                    Slider::new(setting.value, setting.range)
                                        .text(setting.name)
                                        .clamping(SliderClamping::Never),
                                )
                                .on_hover_text(setting.help);
                            }
                        });
                    // A folded section doesn't go through its settings. Skip past them.
                    while settings.next_if(|next| next.section == section).is_some() {}
                }
                show_looks(ui, &mut new_trails, &mut new_streaks);
                ui.horizontal(|ui| {
                    if ui.button("Defaults").clicked() {
                        edited = Tuning::default();
                        (new_trails, new_streaks) = default();
                        *message = "Back to the defaults".into();
                    }
                    #[cfg(not(target_family = "wasm"))]
                    if ui.button("Save").clicked() {
                        *message = match config::save(&edited) {
                            Ok(()) => format!("Saved to {}", config::FILE),
                            Err(error) => {
                                error!("Can't save {}: {error}", config::FILE);
                                format!("Couldn't save: {error}")
                            }
                        };
                    }
                    ui.label(message.as_str());
                });
            });
        });
    // Sliders stop at 0, but typed numbers might not.
    for setting in edited.settings() {
        *setting.value = setting.value.max(0.0);
    }
    tuning.set_if_neq(edited);
    trails.set_if_neq(new_trails);
    streaks.set_if_neq(new_streaks);
    Ok(())
}

/// To find the numbers that look right. Only whoever hosts can, as long trails would help to find
/// people.
fn show_looks(ui: &mut egui::Ui, trails: &mut Trails, streaks: &mut Streaks) {
    let heading = egui::CollapsingHeader::new("Trails and stars").default_open(true);
    heading.show(ui, |ui| {
        ui.label("Only on this computer, and not saved.");
        for (value, range, name, help) in [
            (
                &mut trails.seconds,
                0.0..=3.0,
                "trail_seconds",
                "How long each point of a trail stays. 0 means no trails.",
            ),
            (
                &mut trails.from_speed,
                0.0..=60.0,
                "trail_from_speed",
                "Slower than this, in m/s, leaves no trail. Twice as fast is as bright as it gets.",
            ),
            (
                &mut streaks.from_speed,
                0.0..=100.0,
                "star_from_speed",
                "How fast you have to be, in m/s, for the stars to stretch.",
            ),
            (
                &mut streaks.full_speed,
                0.0..=200.0,
                "star_full_speed",
                "How fast you have to be, in m/s, for the longest streaks.",
            ),
            (
                &mut streaks.longest,
                0.0..=30.0,
                "star_longest",
                "How long the streaks get, in degrees. 0 means that stars stay points.",
            ),
        ] {
            ui.add(Slider::new(value, range).text(name))
                .on_hover_text(help);
        }
    });
}
