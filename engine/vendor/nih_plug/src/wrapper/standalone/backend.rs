use anyhow::Result;

use super::control::AudioMidiSettings;
use crate::prelude::{AuxiliaryBuffers, PluginNoteEvent, Transport};

#[cfg(target_os = "macos")]
mod coreaudio;
mod cpal;
mod dummy;
mod jack;

pub use self::cpal::{list_choices, CpalMidir};
pub use self::dummy::Dummy;
pub use self::jack::Jack;
pub use crate::buffer::Buffer;
pub use crate::plugin::Plugin;

/// Lets the wrapper follow and interrupt [`Backend::run()`].
pub struct RunHooks<'a> {
    /// Called once the streams are open and playing.
    pub started: &'a dyn Fn(),
    /// Polled while running. `run()` returns soon after this returns `true`, even if the device no
    /// longer asks for audio.
    pub should_stop: &'a dyn Fn() -> bool,
}

/// An audio+MIDI backend for the standalone wrapper.
pub trait Backend<P: Plugin>: 'static + Send + Sync {
    /// Start processing audio and MIDI on this thread. The process callback will be called whenever
    /// there's a new block of audio to be processed. The process callback receives the audio
    /// buffers for the wrapped plugin's outputs. Any inputs will have already been copied to this
    /// buffer. This will block until the process callback returns `false`. Returns an error if the
    /// streams could not be opened or if the device went away.
    ///
    /// The hooks are optional to support, they only matter to backends that implement
    /// [`configure()`][Self::configure()].
    fn run(
        &mut self,
        hooks: RunHooks,
        cb: impl FnMut(
                &mut Buffer,
                &mut AuxiliaryBuffers,
                Transport,
                &[PluginNoteEvent<P>],
                &mut Vec<PluginNoteEvent<P>>,
            ) -> bool
            + 'static
            + Send,
    ) -> Result<()>;

    /// Get ready to [`run()`][Self::run()] with other devices. Returns the settings that will be
    /// used, which differ from the requested ones if a device is missing or doesn't support them,
    /// and a remark for every difference. The old devices remain in place if this fails.
    fn configure(
        &mut self,
        _settings: &AudioMidiSettings,
    ) -> Result<(AudioMidiSettings, Vec<String>)> {
        anyhow::bail!("This audio backend cannot switch devices")
    }
}
