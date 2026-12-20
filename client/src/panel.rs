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
use orbifrag_core::{rules::Phase, tuning::Tuning};

use crate::{input::is_captured, play::Mode};

/// About how much room it takes.
pub const WIDTH: f32 = 350.0;

pub fn plugin(app: &mut App) {
    app.add_plugins(EguiPlugin::default())
        .add_systems(EguiPrimaryContextPass, show);
}

/// As big as what's in it, unless the window is too small for that.
pub fn scroll_if_needed(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let room = ui.ctx().content_rect().height() - 80.0;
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
    mut message: Local<String>,
) -> Result {
    if is_captured(&cursor) || playing.is_none() {
        message.clear();
        return Ok(());
    }
    // Only a real change should mark the settings as changed.
    let mut edited = tuning.clone();
    egui::Window::new("Tuning")
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 12.0])
        .auto_sized()
        .show(contexts.ctx_mut()?, |ui| {
            scroll_if_needed(ui, |ui| {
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
                ui.horizontal(|ui| {
                    if ui.button("Defaults").clicked() {
                        edited = Tuning::default();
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
    Ok(())
}
