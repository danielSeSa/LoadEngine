//! Audio Workstation workspace (FL Studio inspired).

use crate::audio_studio::logic::state;
pub mod mixer;
pub mod playlist;
pub mod sequencer;

pub fn audio_workspace(ctx: &egui::Context, active_workspace: &mut crate::app::state::Workspace, state: &mut state::AudioState) {
    egui::TopBottomPanel::top("audio_header").exact_height(36.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if ui.button("◀ Game Engine").clicked() {
                *active_workspace = crate::app::state::Workspace::GameEngine;
            }
            ui.separator();
            
            ui.selectable_value(&mut state.active_tab, state::AudioTab::Mixer, "Mixer");
            ui.selectable_value(&mut state.active_tab, state::AudioTab::Playlist, "Playlist");
            ui.selectable_value(&mut state.active_tab, state::AudioTab::Sequencer, "Sequencer");

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("LoadEngine Audio Studio").strong().color(egui::Color32::from_rgb(100, 200, 255)));
            });
        });
    });

    egui::CentralPanel::default().show(ctx, |ui| {
        match state.active_tab {
            state::AudioTab::Mixer => mixer::mixer_ui(ui, state),
            state::AudioTab::Playlist => playlist::playlist_ui(ui, state),
            state::AudioTab::Sequencer => sequencer::sequencer_ui(ui, state),
        }
    });
}