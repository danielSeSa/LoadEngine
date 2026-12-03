//! Mixer tab: channel strips with volume, pan, mute and solo.

use egui::{RichText, Ui, DragValue};
use crate::audio_studio::logic::state::AudioState;

pub fn mixer_ui(ui: &mut Ui, state: &mut AudioState) {
    ui.horizontal(|ui| {
        ui.heading("Mixer Racks");
        ui.separator();
        ui.label(format!("BPM: {:.1}", state.bpm));
    });
    ui.separator();

    egui::ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            for (_i, ch) in state.channels.iter_mut().enumerate() {
                ui.group(|ui| {
                    ui.set_min_width(70.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(&ch.name).strong());
                        ui.separator();
                        
                        ui.add(egui::Slider::new(&mut ch.volume, 0.0..=1.0).vertical().text("Vol"));
                        
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.toggle_value(&mut ch.mute, "M");
                            ui.toggle_value(&mut ch.solo, "S");
                        });
                        
                        ui.add_space(4.0);
                        ui.label("Pan");
                        ui.add(DragValue::new(&mut ch.pan).speed(0.01).clamp_range(-1.0..=1.0));
                    });
                });
            }
        });
    });
}