//! Audio and MIDI settings of the standalone app: the handle to switch devices while it runs (nih_plug's
//! `StandaloneControl`) and audio.json, which keeps the choices next to battery.bin.

use nih_plug::wrapper::standalone::control::{AudioMidiSettings, StandaloneControl};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

static CONTROL: OnceLock<Arc<StandaloneControl>> = OnceLock::new();

/// The running standalone's devices; `None` in a plugin and with the JACK and dummy backends.
pub fn control() -> Option<&'static Arc<StandaloneControl>> { CONTROL.get().filter(|c| c.is_available()) }

/// audio.json. A field is there once the user has changed it in the panel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_device: Option<String>,
    /// first channel of the pair, from 1
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_channel: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffer_size: Option<u32>,
    /// "" = none
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_input: Option<String>,
}

impl Saved {
    /// An unreadable file counts as empty.
    pub fn load(path: &Path) -> Self {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() { std::fs::create_dir_all(d)?; }
        std::fs::write(path, serde_json::to_string_pretty(self)? + "\n")
    }

    /// Start-up settings. Without a saved choice: the default device at its own rate, 256 samples, the first MIDI
    /// input port (e.g. a USB keyboard).
    pub fn settings(&self, first_midi_input: Option<String>) -> AudioMidiSettings {
        AudioMidiSettings {
            output_device: self.output_device.clone(),
            first_channel: self.output_channel.unwrap_or(1).max(1) - 1,
            sample_rate: self.sample_rate,
            period_size: self.buffer_size.unwrap_or(256).max(1),
            midi_input: match self.midi_input.as_deref() {
                Some("") => None,
                Some(name) => Some(name.into()),
                None => first_midi_input,
            },
        }
    }

    /// Take over what differs between two settings. The rest stays as saved: it may be a choice that a missing
    /// device or a command-line option overrides for now.
    pub fn merge(&mut self, old: &AudioMidiSettings, new: &AudioMidiSettings) {
        if new.output_device != old.output_device { self.output_device = new.output_device.clone(); }
        if new.first_channel != old.first_channel || new.output_device != old.output_device {
            self.output_channel = Some(new.first_channel + 1);
        }
        if new.sample_rate != old.sample_rate { self.sample_rate = new.sample_rate; }
        if new.period_size != old.period_size { self.buffer_size = Some(new.period_size); }
        if new.midi_input != old.midi_input { self.midi_input = Some(new.midi_input.clone().unwrap_or_default()); }
    }
}

fn file() -> Option<PathBuf> { Some(crate::data_dir()?.join("audio.json")) }

/// Create the control with the saved settings. Changes made through it are saved.
pub fn init(first_midi_input: Option<String>) -> Arc<StandaloneControl> {
    let saved = file().map(|p| Saved::load(&p)).unwrap_or_default();
    let control = StandaloneControl::new(saved.settings(first_midi_input), |old, new| {
        let Some(p) = file() else { return };
        let mut saved = Saved::load(&p);
        saved.merge(old, new);
        if let Err(e) = saved.save(&p) { eprintln!("NeoV8: cannot write {}: {e}", p.display()); }
    });
    CONTROL.get_or_init(|| control).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_saved_gives_the_defaults() {
        let s = Saved::default().settings(Some("Keyboard".into()));
        assert_eq!(s, AudioMidiSettings { midi_input: Some("Keyboard".into()), ..Default::default() });
    }

    #[test]
    fn only_what_changed_is_saved() {
        // the saved keyboard is not connected, so it runs without one
        let mut saved = Saved { midi_input: Some("Keyboard".into()), ..Default::default() };
        let old = AudioMidiSettings { sample_rate: Some(48000), ..Default::default() };
        let new = AudioMidiSettings { period_size: 128, ..old.clone() };
        saved.merge(&old, &new);
        assert_eq!(saved, Saved { buffer_size: Some(128), midi_input: Some("Keyboard".into()), ..Default::default() });
    }

    #[test]
    fn no_midi_input_is_a_choice_of_its_own() {
        let old = AudioMidiSettings { midi_input: Some("Keyboard".into()), ..Default::default() };
        let mut saved = Saved::default();
        saved.merge(&old, &AudioMidiSettings::default());
        assert_eq!(saved.settings(Some("Keyboard".into())).midi_input, None);
    }

    #[test]
    fn file_round_trip_and_broken_file() {
        let p = std::env::temp_dir().join(format!("neov8-audio-{}/audio.json", std::process::id()));
        let saved = Saved { output_device: Some("Interface".into()), output_channel: Some(9), sample_rate: Some(96000), buffer_size: Some(64), midi_input: Some(String::new()) };
        saved.save(&p).unwrap();
        assert_eq!(Saved::load(&p), saved);
        let s = saved.settings(None);
        assert_eq!((s.first_channel, s.midi_input), (8, None));
        std::fs::write(&p, "{ nope").unwrap();
        assert_eq!(Saved::load(&p), Saved::default());
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
