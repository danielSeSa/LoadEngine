//! Playlist & Timeline workspace (FL Studio style).

use egui::Ui;
use crate::audio_studio::logic::state::AudioState;

pub fn playlist_ui(ui: &mut Ui, _state: &mut AudioState) {
    ui.heading("Playlist / Timeline");
    ui.weak("Arrange clips and patterns over time.");
}