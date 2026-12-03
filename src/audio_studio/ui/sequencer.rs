//! Step Sequencer workspace.

use egui::Ui;
use crate::audio_studio::logic::state::AudioState;

pub fn sequencer_ui(ui: &mut Ui, state: &mut AudioState) {
    ui.heading("Step Sequencer");
    ui.separator();
    
    for (row_idx, row) in state.steps.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("Channel {}", row_idx + 1));
            for (step_idx, active) in row.iter_mut().enumerate() {
                if ui.toggle_value(active, format!("{}", step_idx + 1)).clicked() {
                }
            }
        });
    }
}