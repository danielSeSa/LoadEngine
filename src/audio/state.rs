//! State and data models for the Audio workspace.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AudioTab {
    Mixer,
    Playlist,
    Sequencer,
}

pub struct MixerChannel {
    pub name: String,
    pub volume: f32, // 0.0 to 1.0 (dB scale or linear)
    pub pan: f32,    // -1.0 (left) to 1.0 (right)
    pub mute: bool,
    pub solo: bool,
}

pub struct AudioState {
    pub active_tab: AudioTab,
    pub bpm: f32,
    pub is_playing: bool,
    pub current_step: usize,
    pub channels: Vec<MixerChannel>,
    pub selected_channel: usize,
    pub steps: [[bool; 16]; 4],
    pub show_browser: bool,
    pub browser_filter: String,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            active_tab: AudioTab::Mixer,
            bpm: 120.0,
            is_playing: false,
            current_step: 0,
            channels: vec![
                MixerChannel { name: "Master".into(), volume: 0.8, pan: 0.0, mute: false, solo: false },
                MixerChannel { name: "SFX Master".into(), volume: 0.7, pan: 0.0, mute: false, solo: false },
                MixerChannel { name: "BGM Music".into(), volume: 0.75, pan: 0.0, mute: false, solo: false },
                MixerChannel { name: "UI Sounds".into(), volume: 0.6, pan: 0.0, mute: false, solo: false },
            ],
            selected_channel: 0,
            steps: [[false; 16]; 4],
            show_browser: true,
            browser_filter: String::new(),
        }
    }
}